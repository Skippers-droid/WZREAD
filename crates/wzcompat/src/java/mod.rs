use anyhow::{bail, Context, Result};

pub mod vm;

pub use vm::{JavaEngine, JavaVm};

const MAX_CODE_BYTES: usize = 4 * 1024 * 1024;
const MAX_CONSTANT_POOL: usize = 1_000_000;

#[derive(Clone, Debug)]
pub struct JavaClass {
    pub name: String,
    pub super_name: Option<String>,
    pub access_flags: u16,
    pub fields: Vec<JavaField>,
    pub methods: Vec<JavaMethod>,
    constant_pool: Vec<CpEntry>,
}

#[derive(Clone, Debug)]
pub struct JavaField {
    pub access_flags: u16,
    pub name: String,
    pub descriptor: String,
}

#[derive(Clone, Debug)]
pub struct JavaMethod {
    pub access_flags: u16,
    pub name: String,
    pub descriptor: String,
    pub code: Option<JavaCode>,
}

impl JavaMethod {
    pub fn is_static(&self) -> bool {
        self.access_flags & 0x0008 != 0
    }

    pub fn parameter_types(&self) -> Vec<String> {
        parse_parameter_types(&self.descriptor)
    }

    pub fn return_type(&self) -> String {
        self.descriptor
            .find(')')
            .map(|index| self.descriptor[index + 1..].to_string())
            .unwrap_or_else(|| "V".to_string())
    }
}

#[derive(Clone, Debug)]
pub struct JavaCode {
    pub max_stack: u16,
    pub max_locals: u16,
    pub insns: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct JavaMethodRef {
    pub class_name: String,
    pub name: String,
    pub descriptor: String,
}

#[derive(Clone, Debug)]
pub struct JavaFieldRef {
    pub class_name: String,
    pub name: String,
    pub descriptor: String,
}

#[derive(Clone, Debug)]
enum CpEntry {
    Empty,
    Utf8(String),
    Integer(i32),
    Float(f32),
    Long(i64),
    Double(f64),
    Class(u16),
    String(u16),
    FieldRef(u16, u16),
    MethodRef(u16, u16),
    InterfaceMethodRef(u16, u16),
    NameAndType(u16, u16),
    MethodHandle,
    MethodType,
    Dynamic,
    InvokeDynamic,
    Module,
    Package,
}

impl JavaClass {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(bytes);
        if reader.u4()? != 0xcafe_babe {
            bail!("invalid Java class magic");
        }
        let _minor = reader.u2()?;
        let _major = reader.u2()?;
        let constant_count = reader.u2()? as usize;
        if constant_count == 0 || constant_count > MAX_CONSTANT_POOL {
            bail!("invalid Java constant pool size");
        }
        let mut constant_pool = Vec::with_capacity(constant_count);
        constant_pool.push(CpEntry::Empty);
        while constant_pool.len() < constant_count {
            let tag = reader.u1()?;
            let entry = match tag {
                1 => {
                    let length = reader.u2()? as usize;
                    let bytes = reader.take(length)?;
                    CpEntry::Utf8(String::from_utf8_lossy(bytes).to_string())
                }
                3 => CpEntry::Integer(reader.u4()? as i32),
                4 => CpEntry::Float(f32::from_bits(reader.u4()?)),
                5 => CpEntry::Long(reader.u8()? as i64),
                6 => CpEntry::Double(f64::from_bits(reader.u8()?)),
                7 => CpEntry::Class(reader.u2()?),
                8 => CpEntry::String(reader.u2()?),
                9 => CpEntry::FieldRef(reader.u2()?, reader.u2()?),
                10 => CpEntry::MethodRef(reader.u2()?, reader.u2()?),
                11 => CpEntry::InterfaceMethodRef(reader.u2()?, reader.u2()?),
                12 => CpEntry::NameAndType(reader.u2()?, reader.u2()?),
                15 => {
                    let _kind = reader.u1()?;
                    let _reference = reader.u2()?;
                    CpEntry::MethodHandle
                }
                16 => {
                    let _descriptor = reader.u2()?;
                    CpEntry::MethodType
                }
                17 => {
                    let _bootstrap = reader.u2()?;
                    let _name_and_type = reader.u2()?;
                    CpEntry::Dynamic
                }
                18 => {
                    let _bootstrap = reader.u2()?;
                    let _name_and_type = reader.u2()?;
                    CpEntry::InvokeDynamic
                }
                19 => {
                    let _name = reader.u2()?;
                    CpEntry::Module
                }
                20 => {
                    let _name = reader.u2()?;
                    CpEntry::Package
                }
                _ => bail!("unsupported Java constant pool tag {}", tag),
            };
            constant_pool.push(entry);
            if tag == 5 || tag == 6 {
                if constant_pool.len() >= constant_count {
                    bail!("truncated Java long/double constant");
                }
                constant_pool.push(CpEntry::Empty);
            }
        }

        let access_flags = reader.u2()?;
        let this_class = reader.u2()?;
        let super_class = reader.u2()?;
        let name = class_name(&constant_pool, this_class)?;
        let super_name = if super_class == 0 {
            None
        } else {
            Some(class_name(&constant_pool, super_class)?)
        };
        let interface_count = reader.u2()? as usize;
        reader.skip(
            interface_count
                .checked_mul(2)
                .context("interface table overflow")?,
        )?;
        let fields = read_fields(&mut reader, &constant_pool)?;
        let methods = read_methods(&mut reader, &constant_pool)?;
        skip_attributes(&mut reader, &constant_pool)?;
        Ok(Self {
            name,
            super_name,
            access_flags,
            fields,
            methods,
            constant_pool,
        })
    }

    pub fn method(&self, name: &str, descriptor: Option<&str>) -> Option<usize> {
        self.methods.iter().position(|method| {
            method.name == name
                && descriptor
                    .map(|value| value == method.descriptor)
                    .unwrap_or(true)
        })
    }

    pub fn method_ref(&self, index: u16) -> Result<JavaMethodRef> {
        let (class_index, name_and_type) = match self.constant_pool.get(index as usize) {
            Some(CpEntry::MethodRef(class_index, name_and_type))
            | Some(CpEntry::InterfaceMethodRef(class_index, name_and_type)) => {
                (*class_index, *name_and_type)
            }
            _ => bail!("Java constant #{} is not a method reference", index),
        };
        let class_name = class_name(&self.constant_pool, class_index)?;
        let (name, descriptor) = parse_name_and_type(&self.constant_pool, name_and_type)?;
        Ok(JavaMethodRef {
            class_name,
            name,
            descriptor,
        })
    }

    pub fn field_ref(&self, index: u16) -> Result<JavaFieldRef> {
        let (class_index, name_and_type) = match self.constant_pool.get(index as usize) {
            Some(CpEntry::FieldRef(class_index, name_and_type)) => (*class_index, *name_and_type),
            _ => bail!("Java constant #{} is not a field reference", index),
        };
        let class_name = class_name(&self.constant_pool, class_index)?;
        let (name, descriptor) = parse_name_and_type(&self.constant_pool, name_and_type)?;
        Ok(JavaFieldRef {
            class_name,
            name,
            descriptor,
        })
    }

    pub fn constant(&self, index: u16) -> Result<ValueConstant> {
        match self.constant_pool.get(index as usize) {
            Some(CpEntry::Integer(value)) => Ok(ValueConstant::Int(*value)),
            Some(CpEntry::Float(value)) => Ok(ValueConstant::Float(*value)),
            Some(CpEntry::Long(value)) => Ok(ValueConstant::Long(*value)),
            Some(CpEntry::Double(value)) => Ok(ValueConstant::Double(*value)),
            Some(CpEntry::String(value)) => Ok(ValueConstant::String(self.utf8(*value)?)),
            Some(CpEntry::Class(value)) => Ok(ValueConstant::Class(class_name(
                &self.constant_pool,
                *value,
            )?)),
            _ => bail!("Java constant #{} is not loadable", index),
        }
    }

    pub fn utf8(&self, index: u16) -> Result<String> {
        match self.constant_pool.get(index as usize) {
            Some(CpEntry::Utf8(value)) => Ok(value.clone()),
            _ => bail!("Java constant #{} is not UTF-8", index),
        }
    }

    pub fn is_subclass(&self, classes: &[JavaClass], class_name: &str, target: &str) -> bool {
        let target = normalize_class_name(target);
        let mut current = classes
            .iter()
            .find(|class| normalize_class_name(&class.name) == class_name);
        let mut remaining = classes.len().saturating_add(1);
        while remaining > 0 {
            remaining -= 1;
            let Some(class) = current else {
                break;
            };
            if normalize_class_name(&class.name) == target {
                return true;
            }
            let Some(super_name) = class.super_name.as_deref() else {
                break;
            };
            if normalize_class_name(super_name) == target {
                return true;
            }
            current = classes.iter().find(|candidate| {
                normalize_class_name(&candidate.name) == normalize_class_name(super_name)
            });
        }
        false
    }
}

#[derive(Clone, Debug)]
pub enum ValueConstant {
    Int(i32),
    Float(f32),
    Long(i64),
    Double(f64),
    String(String),
    Class(String),
}

pub fn normalize_class_name(value: &str) -> String {
    let value = value
        .strip_prefix('L')
        .and_then(|v| v.strip_suffix(';'))
        .unwrap_or(value);
    value.replace('.', "/")
}

pub fn class_descriptor(value: &str) -> String {
    let normalized = normalize_class_name(value);
    if normalized.len() == 1 && "VZCBSIFJD".contains(&normalized) {
        normalized
    } else {
        format!("L{};", normalized)
    }
}

pub fn parse_parameter_types(descriptor: &str) -> Vec<String> {
    let Some(close) = descriptor.find(')') else {
        return Vec::new();
    };
    if !descriptor.starts_with('(') || close < 1 {
        return Vec::new();
    }
    parse_types(&descriptor[1..close])
}

fn parse_types(mut value: &str) -> Vec<String> {
    let mut result = Vec::new();
    while !value.is_empty() {
        let length = if value.starts_with('L') {
            value
                .find(';')
                .map(|index| index + 1)
                .unwrap_or(value.len())
        } else if value.starts_with('[') {
            let mut length = 1;
            while value.as_bytes().get(length) == Some(&b'[') {
                length += 1;
            }
            if value.as_bytes().get(length) == Some(&b'L') {
                length += value[length..]
                    .find(';')
                    .map(|index| index + 1)
                    .unwrap_or(value.len() - length);
            } else {
                length += 1;
            }
            length.min(value.len())
        } else {
            1
        };
        result.push(value[..length].to_string());
        value = &value[length..];
    }
    result
}

fn class_name(constant_pool: &[CpEntry], index: u16) -> Result<String> {
    let Some(CpEntry::Class(name_index)) = constant_pool.get(index as usize) else {
        bail!("Java constant #{} is not a class", index);
    };
    let Some(CpEntry::Utf8(name)) = constant_pool.get(*name_index as usize) else {
        bail!("Java class name index is invalid");
    };
    Ok(name.clone())
}

fn parse_name_and_type(constant_pool: &[CpEntry], index: u16) -> Result<(String, String)> {
    let Some(CpEntry::NameAndType(name_index, descriptor_index)) =
        constant_pool.get(index as usize)
    else {
        bail!("Java constant #{} is not a name-and-type", index);
    };
    let Some(CpEntry::Utf8(name)) = constant_pool.get(*name_index as usize) else {
        bail!("Java member name index is invalid");
    };
    let Some(CpEntry::Utf8(descriptor)) = constant_pool.get(*descriptor_index as usize) else {
        bail!("Java member descriptor index is invalid");
    };
    Ok((name.clone(), descriptor.clone()))
}

fn read_fields(reader: &mut Reader<'_>, constant_pool: &[CpEntry]) -> Result<Vec<JavaField>> {
    let count = reader.u2()? as usize;
    let mut fields = Vec::with_capacity(count.min(MAX_CONSTANT_POOL));
    for _ in 0..count {
        let access_flags = reader.u2()?;
        let name = constant_pool_utf8(constant_pool, reader.u2()?)?;
        let descriptor = constant_pool_utf8(constant_pool, reader.u2()?)?;
        skip_attributes(reader, constant_pool)?;
        fields.push(JavaField {
            access_flags,
            name,
            descriptor,
        });
    }
    Ok(fields)
}

fn read_methods(reader: &mut Reader<'_>, constant_pool: &[CpEntry]) -> Result<Vec<JavaMethod>> {
    let count = reader.u2()? as usize;
    let mut methods = Vec::with_capacity(count.min(MAX_CONSTANT_POOL));
    for _ in 0..count {
        let access_flags = reader.u2()?;
        let name = constant_pool_utf8(constant_pool, reader.u2()?)?;
        let descriptor = constant_pool_utf8(constant_pool, reader.u2()?)?;
        let attribute_count = reader.u2()? as usize;
        let mut code = None;
        for _ in 0..attribute_count {
            let attribute_name = constant_pool_utf8(constant_pool, reader.u2()?)?;
            let length = reader.u4()? as usize;
            let end = reader
                .position
                .checked_add(length)
                .context("attribute overflow")?;
            if end > reader.bytes.len() {
                bail!("Java attribute is outside the class file");
            }
            if attribute_name == "Code" {
                code = Some(read_code(reader)?);
            }
            reader.skip_to(end)?;
        }
        methods.push(JavaMethod {
            access_flags,
            name,
            descriptor,
            code,
        });
    }
    Ok(methods)
}

fn read_code(reader: &mut Reader<'_>) -> Result<JavaCode> {
    let max_stack = reader.u2()?;
    let max_locals = reader.u2()?;
    let code_length = reader.u4()? as usize;
    if code_length > MAX_CODE_BYTES {
        bail!("Java code attribute is too large");
    }
    let insns = reader.take(code_length)?.to_vec();
    let exception_count = reader.u2()? as usize;
    reader.skip(
        exception_count
            .checked_mul(8)
            .context("exception table overflow")?,
    )?;
    let attribute_count = reader.u2()? as usize;
    for _ in 0..attribute_count {
        let _name = reader.u2()?;
        let length = reader.u4()? as usize;
        reader.skip(length)?;
    }
    Ok(JavaCode {
        max_stack,
        max_locals,
        insns,
    })
}

fn skip_attributes(reader: &mut Reader<'_>, constant_pool: &[CpEntry]) -> Result<()> {
    let count = reader.u2()? as usize;
    for _ in 0..count {
        let _name = constant_pool_utf8(constant_pool, reader.u2()?)?;
        let length = reader.u4()? as usize;
        reader.skip(length)?;
    }
    Ok(())
}

fn constant_pool_utf8(constant_pool: &[CpEntry], index: u16) -> Result<String> {
    let Some(CpEntry::Utf8(value)) = constant_pool.get(index as usize) else {
        bail!("Java constant #{} is not UTF-8", index);
    };
    Ok(value.clone())
}

struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    fn u1(&mut self) -> Result<u8> {
        let value = *self
            .bytes
            .get(self.position)
            .ok_or_else(|| anyhow::anyhow!("truncated Java class file"))?;
        self.position += 1;
        Ok(value)
    }

    fn u2(&mut self) -> Result<u16> {
        let bytes = self.take(2)?;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn u4(&mut self) -> Result<u32> {
        let bytes = self.take(4)?;
        Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn u8(&mut self) -> Result<u64> {
        let bytes = self.take(8)?;
        Ok(u64::from_be_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let end = self
            .position
            .checked_add(length)
            .ok_or_else(|| anyhow::anyhow!("Java class offset overflow"))?;
        if end > self.bytes.len() {
            bail!("truncated Java class file");
        }
        let result = &self.bytes[self.position..end];
        self.position = end;
        Ok(result)
    }

    fn skip(&mut self, length: usize) -> Result<()> {
        self.take(length).map(|_| ())
    }

    fn skip_to(&mut self, position: usize) -> Result<()> {
        if position < self.position {
            bail!("Java attribute parser moved backwards");
        }
        self.skip(position - self.position)
    }
}
