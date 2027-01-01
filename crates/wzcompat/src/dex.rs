use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::sync::Arc;

const HEADER_SIZE: usize = 0x70;
const MAX_TABLE_ENTRIES: usize = 1_000_000;
const MAX_CODE_UNITS: usize = 4_000_000;

#[derive(Clone, Debug)]
pub struct ProtoId {
    pub shorty_idx: u32,
    pub return_type: String,
    pub parameters: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct FieldRef {
    pub class_idx: u16,
    pub type_idx: u16,
    pub name_idx: u32,
    pub class_name: String,
    pub name: String,
    pub type_name: String,
}

#[derive(Clone, Debug)]
pub struct MethodRef {
    pub class_idx: u16,
    pub proto_idx: u16,
    pub name_idx: u32,
    pub class_name: String,
    pub name: String,
    pub descriptor: String,
    pub return_type: String,
    pub parameter_types: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ClassDef {
    pub class_idx: u32,
    pub access_flags: u32,
    pub superclass_idx: u32,
    pub class_name: String,
    pub superclass_name: Option<String>,
    pub class_data_off: u32,
}

#[derive(Clone, Debug)]
pub struct Code {
    pub registers_size: u16,
    pub ins_size: u16,
    pub outs_size: u16,
    pub tries_size: u16,
    pub debug_info_off: u32,
    pub insns: Vec<u16>,
}

#[derive(Clone, Debug)]
pub struct EncodedMethod {
    pub access_flags: u32,
    pub code: Option<Arc<Code>>,
}

impl EncodedMethod {
    pub fn is_static(&self) -> bool {
        self.access_flags & 0x0008 != 0
    }
}

#[derive(Clone, Debug)]
pub struct EncodedField {
    pub access_flags: u32,
}

#[derive(Clone, Debug)]
pub struct DexFile {
    strings: Vec<String>,
    types: Vec<String>,
    protos: Vec<ProtoId>,
    fields: Vec<FieldRef>,
    methods: Vec<MethodRef>,
    classes: Vec<ClassDef>,
    encoded_fields: HashMap<u32, EncodedField>,
    encoded_methods: HashMap<u32, EncodedMethod>,
}

impl DexFile {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < HEADER_SIZE {
            bail!("DEX file is shorter than its header");
        }
        if !bytes.starts_with(b"dex\n") || bytes.get(7) != Some(&0) {
            bail!("invalid DEX magic");
        }
        if !bytes[4..7].iter().all(u8::is_ascii_digit) {
            bail!("unsupported DEX version");
        }
        let declared_size = u32_at(bytes, 32)? as usize;
        if declared_size < HEADER_SIZE || declared_size > bytes.len() {
            bail!("invalid DEX file size");
        }
        let bytes = &bytes[..declared_size];
        if u32_at(bytes, 36)? as usize != HEADER_SIZE {
            bail!("invalid DEX header size");
        }
        if u32_at(bytes, 40)? != 0x1234_5678 {
            bail!("reverse-endian DEX files are not supported");
        }

        let string_count = table_count(bytes, 56, 60, 4, "string")?;
        let type_count = table_count(bytes, 64, 68, 4, "type")?;
        let proto_count = table_count(bytes, 72, 76, 12, "proto")?;
        let field_count = table_count(bytes, 80, 84, 8, "field")?;
        let method_count = table_count(bytes, 88, 92, 8, "method")?;
        let class_count = table_count(bytes, 96, 100, 32, "class definition")?;
        let string_ids_off = u32_at(bytes, 60)? as usize;
        let type_ids_off = u32_at(bytes, 68)? as usize;
        let proto_ids_off = u32_at(bytes, 76)? as usize;
        let field_ids_off = u32_at(bytes, 84)? as usize;
        let method_ids_off = u32_at(bytes, 92)? as usize;
        let class_defs_off = u32_at(bytes, 100)? as usize;

        ensure_table(bytes, string_ids_off, string_count, 4, "string IDs")?;
        ensure_table(bytes, type_ids_off, type_count, 4, "type IDs")?;
        ensure_table(bytes, proto_ids_off, proto_count, 12, "proto IDs")?;
        ensure_table(bytes, field_ids_off, field_count, 8, "field IDs")?;
        ensure_table(bytes, method_ids_off, method_count, 8, "method IDs")?;
        ensure_table(bytes, class_defs_off, class_count, 32, "class definitions")?;

        let mut strings = Vec::with_capacity(string_count);
        for index in 0..string_count {
            let offset = u32_at(bytes, string_ids_off + index * 4)? as usize;
            strings.push(read_string_data(bytes, offset)?);
        }

        let mut types = Vec::with_capacity(type_count);
        for index in 0..type_count {
            let descriptor_idx = u32_at(bytes, type_ids_off + index * 4)? as usize;
            let descriptor = strings
                .get(descriptor_idx)
                .ok_or_else(|| anyhow::anyhow!("type descriptor index is out of bounds"))?
                .clone();
            types.push(descriptor);
        }

        let mut protos = Vec::with_capacity(proto_count);
        for index in 0..proto_count {
            let offset = proto_ids_off + index * 12;
            let shorty_idx = u32_at(bytes, offset)?;
            let return_type_idx = u32_at(bytes, offset + 4)? as usize;
            let parameters_off = u32_at(bytes, offset + 8)? as usize;
            let return_type = types
                .get(return_type_idx)
                .ok_or_else(|| anyhow::anyhow!("proto return type index is out of bounds"))?
                .clone();
            let parameters = if parameters_off == 0 {
                Vec::new()
            } else {
                read_type_list(bytes, parameters_off, &types)?
            };
            protos.push(ProtoId {
                shorty_idx,
                return_type,
                parameters,
            });
        }

        let mut fields = Vec::with_capacity(field_count);
        for index in 0..field_count {
            let offset = field_ids_off + index * 8;
            let class_idx = u16_at(bytes, offset)?;
            let type_idx = u16_at(bytes, offset + 2)?;
            let name_idx = u32_at(bytes, offset + 4)?;
            let class_name = type_name(&types, class_idx as usize)?;
            let type_name_value = type_name(&types, type_idx as usize)?;
            let name = string_name(&strings, name_idx)?;
            fields.push(FieldRef {
                class_idx,
                type_idx,
                name_idx,
                class_name,
                name,
                type_name: type_name_value,
            });
        }

        let mut methods = Vec::with_capacity(method_count);
        for index in 0..method_count {
            let offset = method_ids_off + index * 8;
            let class_idx = u16_at(bytes, offset)?;
            let proto_idx = u16_at(bytes, offset + 2)?;
            let name_idx = u32_at(bytes, offset + 4)?;
            let class_name = type_name(&types, class_idx as usize)?;
            let name = string_name(&strings, name_idx)?;
            let proto = protos
                .get(proto_idx as usize)
                .ok_or_else(|| anyhow::anyhow!("method proto index is out of bounds"))?;
            let mut descriptor = String::from("(");
            descriptor.push_str(&proto.parameters.join(""));
            descriptor.push(')');
            descriptor.push_str(&proto.return_type);
            methods.push(MethodRef {
                class_idx,
                proto_idx,
                name_idx,
                class_name,
                name,
                descriptor,
                return_type: proto.return_type.clone(),
                parameter_types: proto.parameters.clone(),
            });
        }

        let mut classes = Vec::with_capacity(class_count);
        for index in 0..class_count {
            let offset = class_defs_off + index * 32;
            let class_idx = u32_at(bytes, offset)?;
            let access_flags = u32_at(bytes, offset + 4)?;
            let superclass_idx = u32_at(bytes, offset + 8)?;
            let class_data_off = u32_at(bytes, offset + 24)?;
            let class_name = type_name(&types, class_idx as usize)?;
            let superclass_name = if superclass_idx == u32::MAX {
                None
            } else {
                Some(type_name(&types, superclass_idx as usize)?)
            };
            classes.push(ClassDef {
                class_idx,
                access_flags,
                superclass_idx,
                class_name,
                superclass_name,
                class_data_off,
            });
        }

        let mut encoded_fields = HashMap::new();
        let mut encoded_methods = HashMap::new();
        for class in &classes {
            if class.class_data_off != 0 {
                parse_class_data(
                    bytes,
                    class.class_data_off as usize,
                    &mut encoded_fields,
                    &mut encoded_methods,
                )?;
            }
        }

        Ok(Self {
            strings,
            types,
            protos,
            fields,
            methods,
            classes,
            encoded_fields,
            encoded_methods,
        })
    }

    pub fn string(&self, index: u32) -> Result<&str> {
        self.strings
            .get(index as usize)
            .map(String::as_str)
            .ok_or_else(|| anyhow::anyhow!("string index {} is out of bounds", index))
    }

    pub fn type_name(&self, index: u32) -> Result<&str> {
        self.types
            .get(index as usize)
            .map(String::as_str)
            .ok_or_else(|| anyhow::anyhow!("type index {} is out of bounds", index))
    }

    pub fn proto(&self, index: u16) -> Option<&ProtoId> {
        self.protos.get(index as usize)
    }

    pub fn field(&self, index: u16) -> Option<&FieldRef> {
        self.fields.get(index as usize)
    }

    pub fn method(&self, index: u16) -> Option<&MethodRef> {
        self.methods.get(index as usize)
    }

    pub fn methods(&self) -> &[MethodRef] {
        &self.methods
    }

    pub fn classes(&self) -> &[ClassDef] {
        &self.classes
    }

    pub fn encoded_method(&self, index: u32) -> Option<&EncodedMethod> {
        self.encoded_methods.get(&index)
    }

    pub fn encoded_field(&self, index: u32) -> Option<&EncodedField> {
        self.encoded_fields.get(&index)
    }

    pub fn find_method(
        &self,
        class_name: &str,
        name: &str,
        descriptor: Option<&str>,
    ) -> Option<u32> {
        self.methods
            .iter()
            .position(|method| {
                method.class_name == class_name
                    && method.name == name
                    && descriptor
                        .map(|value| value == method.descriptor)
                        .unwrap_or(true)
            })
            .map(|index| index as u32)
    }

    pub fn find_class(&self, class_name: &str) -> Option<&ClassDef> {
        self.classes
            .iter()
            .find(|class| class.class_name == class_name)
    }

    pub fn is_subclass(&self, class_name: &str, target: &str) -> bool {
        if class_name == target {
            return true;
        }
        let mut current = self.find_class(class_name);
        let mut remaining = self.classes.len().saturating_add(1);
        while remaining > 0 {
            remaining -= 1;
            let Some(class) = current else {
                break;
            };
            let Some(superclass) = class.superclass_name.as_deref() else {
                break;
            };
            if superclass == target {
                return true;
            }
            current = self.find_class(superclass);
        }
        false
    }
}

fn table_count(
    bytes: &[u8],
    size_offset: usize,
    offset_offset: usize,
    entry_size: usize,
    label: &str,
) -> Result<usize> {
    let count = u32_at(bytes, size_offset)? as usize;
    if count > MAX_TABLE_ENTRIES {
        bail!("DEX {} table is too large", label);
    }
    let offset = u32_at(bytes, offset_offset)? as usize;
    if count > 0 {
        ensure_range(
            bytes,
            offset,
            count
                .checked_mul(entry_size)
                .context("table size overflow")?,
        )?;
    }
    Ok(count)
}

fn ensure_table(
    bytes: &[u8],
    offset: usize,
    count: usize,
    entry_size: usize,
    label: &str,
) -> Result<()> {
    if count == 0 {
        return Ok(());
    }
    let length = count
        .checked_mul(entry_size)
        .with_context(|| format!("{} table size overflow", label))?;
    ensure_range(bytes, offset, length)
}

fn ensure_range(bytes: &[u8], offset: usize, length: usize) -> Result<()> {
    let end = offset
        .checked_add(length)
        .ok_or_else(|| anyhow::anyhow!("DEX offset overflow"))?;
    if end > bytes.len() {
        bail!("DEX offset {}..{} is outside the file", offset, end);
    }
    Ok(())
}

fn u16_at(bytes: &[u8], offset: usize) -> Result<u16> {
    ensure_range(bytes, offset, 2)?;
    Ok(u16::from_le_bytes([bytes[offset], bytes[offset + 1]]))
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32> {
    ensure_range(bytes, offset, 4)?;
    Ok(u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ]))
}

fn read_uleb128(bytes: &[u8], offset: &mut usize) -> Result<u32> {
    let mut result = 0u32;
    for index in 0..5 {
        let byte = *bytes
            .get(*offset)
            .ok_or_else(|| anyhow::anyhow!("truncated ULEB128 value"))?;
        *offset += 1;
        if index == 4 && byte & 0xf0 != 0 {
            bail!("ULEB128 value exceeds 32 bits");
        }
        result |= u32::from(byte & 0x7f) << (index * 7);
        if byte & 0x80 == 0 {
            return Ok(result);
        }
    }
    bail!("unterminated ULEB128 value");
}

fn read_string_data(bytes: &[u8], offset: usize) -> Result<String> {
    let mut cursor = offset;
    let _utf16_length = read_uleb128(bytes, &mut cursor)?;
    let start = cursor;
    while cursor < bytes.len() && bytes[cursor] != 0 {
        cursor += 1;
    }
    if cursor == bytes.len() {
        bail!("unterminated DEX string");
    }
    decode_mutf8(&bytes[start..cursor])
}

fn decode_mutf8(bytes: &[u8]) -> Result<String> {
    let mut units = Vec::<u16>::new();
    let mut index = 0;
    while index < bytes.len() {
        let first = bytes[index];
        if first & 0x80 == 0 {
            if first == 0 {
                bail!("unexpected zero in MUTF-8 string");
            }
            units.push(u16::from(first));
            index += 1;
        } else if first & 0xe0 == 0xc0 {
            let second = *bytes
                .get(index + 1)
                .ok_or_else(|| anyhow::anyhow!("truncated MUTF-8 sequence"))?;
            if second & 0xc0 != 0x80 {
                bail!("invalid MUTF-8 continuation byte");
            }
            let value = (u16::from(first & 0x1f) << 6) | u16::from(second & 0x3f);
            units.push(value);
            index += 2;
        } else if first & 0xf0 == 0xe0 {
            let second = *bytes
                .get(index + 1)
                .ok_or_else(|| anyhow::anyhow!("truncated MUTF-8 sequence"))?;
            let third = *bytes
                .get(index + 2)
                .ok_or_else(|| anyhow::anyhow!("truncated MUTF-8 sequence"))?;
            if second & 0xc0 != 0x80 || third & 0xc0 != 0x80 {
                bail!("invalid MUTF-8 continuation byte");
            }
            let value = (u16::from(first & 0x0f) << 12)
                | (u16::from(second & 0x3f) << 6)
                | u16::from(third & 0x3f);
            units.push(value);
            index += 3;
        } else if first & 0xf8 == 0xf0 {
            let mut codepoint = u32::from(first & 0x07) << 18;
            for offset in 1..4 {
                let next = *bytes
                    .get(index + offset)
                    .ok_or_else(|| anyhow::anyhow!("truncated UTF-8 sequence"))?;
                if next & 0xc0 != 0x80 {
                    bail!("invalid UTF-8 continuation byte");
                }
                codepoint |= u32::from(next & 0x3f) << (18 - offset * 6);
            }
            if codepoint > 0x10ffff {
                bail!("UTF-8 codepoint is out of range");
            }
            let value = codepoint - 0x10000;
            units.push((0xd800 + (value >> 10)) as u16);
            units.push((0xdc00 + (value & 0x3ff)) as u16);
            index += 4;
        } else {
            bail!("invalid MUTF-8 leading byte");
        }
    }
    Ok(String::from_utf16_lossy(&units))
}

fn read_type_list(bytes: &[u8], offset: usize, types: &[String]) -> Result<Vec<String>> {
    let size = u32_at(bytes, offset)? as usize;
    if size > MAX_TABLE_ENTRIES {
        bail!("DEX type list is too large");
    }
    ensure_range(
        bytes,
        offset + 4,
        size.checked_mul(2).context("type list overflow")?,
    )?;
    let mut result = Vec::with_capacity(size);
    for index in 0..size {
        let type_idx = u16_at(bytes, offset + 4 + index * 2)? as usize;
        result.push(
            types
                .get(type_idx)
                .ok_or_else(|| anyhow::anyhow!("type list index is out of bounds"))?
                .clone(),
        );
    }
    Ok(result)
}

fn string_name(strings: &[String], index: u32) -> Result<String> {
    strings
        .get(index as usize)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("string index {} is out of bounds", index))
}

fn type_name(types: &[String], index: usize) -> Result<String> {
    types
        .get(index)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("type index {} is out of bounds", index))
}

fn parse_class_data(
    bytes: &[u8],
    offset: usize,
    fields: &mut HashMap<u32, EncodedField>,
    methods: &mut HashMap<u32, EncodedMethod>,
) -> Result<()> {
    let mut cursor = offset;
    let static_fields = read_uleb128(bytes, &mut cursor)? as usize;
    let instance_fields = read_uleb128(bytes, &mut cursor)? as usize;
    let direct_methods = read_uleb128(bytes, &mut cursor)? as usize;
    let virtual_methods = read_uleb128(bytes, &mut cursor)? as usize;
    if static_fields
        .checked_add(instance_fields)
        .and_then(|value| value.checked_add(direct_methods))
        .and_then(|value| value.checked_add(virtual_methods))
        .map(|value| value > MAX_TABLE_ENTRIES)
        .unwrap_or(true)
    {
        bail!("DEX class data contains too many entries");
    }

    for count in [static_fields, instance_fields] {
        let mut field_index = 0u32;
        for _ in 0..count {
            field_index = field_index
                .checked_add(read_uleb128(bytes, &mut cursor)?)
                .ok_or_else(|| anyhow::anyhow!("field index overflow"))?;
            let access_flags = read_uleb128(bytes, &mut cursor)?;
            fields.insert(field_index, EncodedField { access_flags });
        }
    }

    for count in [direct_methods, virtual_methods] {
        let mut method_index = 0u32;
        for _ in 0..count {
            method_index = method_index
                .checked_add(read_uleb128(bytes, &mut cursor)?)
                .ok_or_else(|| anyhow::anyhow!("method index overflow"))?;
            let access_flags = read_uleb128(bytes, &mut cursor)?;
            let code_off = read_uleb128(bytes, &mut cursor)?;
            let code = if code_off == 0 {
                None
            } else {
                Some(Arc::new(parse_code_item(bytes, code_off as usize)?))
            };
            methods.insert(method_index, EncodedMethod { access_flags, code });
        }
    }
    Ok(())
}

fn parse_code_item(bytes: &[u8], offset: usize) -> Result<Code> {
    ensure_range(bytes, offset, 16)?;
    let registers_size = u16_at(bytes, offset)?;
    let ins_size = u16_at(bytes, offset + 2)?;
    let outs_size = u16_at(bytes, offset + 4)?;
    let tries_size = u16_at(bytes, offset + 6)?;
    let debug_info_off = u32_at(bytes, offset + 8)?;
    let insns_size = u32_at(bytes, offset + 12)? as usize;
    if insns_size > MAX_CODE_UNITS {
        bail!("DEX code item is too large");
    }
    let byte_len = insns_size
        .checked_mul(2)
        .ok_or_else(|| anyhow::anyhow!("DEX code size overflow"))?;
    ensure_range(bytes, offset + 16, byte_len)?;
    let mut insns = Vec::with_capacity(insns_size);
    for index in 0..insns_size {
        insns.push(u16_at(bytes, offset + 16 + index * 2)?);
    }
    Ok(Code {
        registers_size,
        ins_size,
        outs_size,
        tries_size,
        debug_info_off,
        insns,
    })
}
