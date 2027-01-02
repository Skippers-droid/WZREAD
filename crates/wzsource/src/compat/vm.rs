use crate::compat::dex::{Code, DexFile, MethodRef};
use crate::compat::host::{Host, HostCall};
use crate::compat::value::Value;
use anyhow::{bail, Context, Result};
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub struct VmLimits {
    pub max_steps: usize,
    pub max_depth: usize,
    pub max_array_elements: usize,
}

impl VmLimits {
    pub fn mobile() -> Self {
        Self {
            max_steps: 250_000,
            max_depth: 32,
            max_array_elements: 262_144,
        }
    }
}

impl Default for VmLimits {
    fn default() -> Self {
        Self::mobile()
    }
}

struct DalvikCall<'a, 'b> {
    receiver: Option<Value>,
    args: Vec<Value>,
    depth: usize,
    steps: &'a mut usize,
    is_static_hint: bool,
    receiver_out: &'b mut Option<Value>,
}

pub struct Vm<'a> {
    dex: &'a DexFile,
    host: &'a dyn Host,
    limits: VmLimits,
    static_fields: RefCell<HashMap<String, Value>>,
}

pub struct DexEngine<'a> {
    dex: &'a DexFile,
    host: &'a dyn Host,
    limits: VmLimits,
}

impl<'a> DexEngine<'a> {
    pub fn new(dex: &'a DexFile, host: &'a dyn Host) -> Self {
        Self {
            dex,
            host,
            limits: VmLimits::default(),
        }
    }

    pub fn with_limits(mut self, limits: VmLimits) -> Self {
        self.limits = limits;
        self
    }

    pub fn execute(
        &self,
        class_name: &str,
        name: &str,
        descriptor: Option<&str>,
        receiver: Option<Value>,
        args: Vec<Value>,
    ) -> Result<Value> {
        let method_index = self
            .dex
            .find_method(class_name, name, descriptor)
            .ok_or_else(|| anyhow::anyhow!("method {}.{} was not found", class_name, name))?;
        let method_ref = self
            .dex
            .method(method_index as u16)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("method index {} out of bounds", method_index))?;
        let vm = Vm::with_limits(self.dex, self.host, self.limits);
        // Detect Kotlin suspend functions (last parameter is Continuation)
        let is_suspend = method_ref
            .parameter_types
            .last()
            .map(|p| p.contains("Continuation"))
            .unwrap_or(false);
        if is_suspend {
            crate::compat::host::clear_continuation_result();
            let mut suspend_args = args;
            suspend_args.push(Value::object("kotlin.coroutines.Continuation"));
            if let Err(error) = vm.execute_method(method_index, receiver, suspend_args) {
                tracing::debug!(
                    "suspend method {}.{} execution failed: {}",
                    method_ref.class_name,
                    method_ref.name,
                    error
                );
            }
            if let Some(result) = crate::compat::host::take_continuation_result() {
                return Ok(result);
            }
            return Ok(Value::Null);
        }
        vm.execute_method(method_index, receiver, args)
    }
}

impl<'a> Vm<'a> {
    pub fn new(dex: &'a DexFile, host: &'a dyn Host) -> Self {
        Self::with_limits(dex, host, VmLimits::default())
    }

    pub fn with_limits(dex: &'a DexFile, host: &'a dyn Host, limits: VmLimits) -> Self {
        Self {
            dex,
            host,
            limits,
            static_fields: RefCell::new(HashMap::new()),
        }
    }

    pub fn execute_method(
        &self,
        method_index: u32,
        receiver: Option<Value>,
        args: Vec<Value>,
    ) -> Result<Value> {
        let mut steps = 0;
        let mut receiver_out = None;
        self.execute_at(
            method_index,
            DalvikCall {
                receiver,
                args,
                depth: 0,
                steps: &mut steps,
                is_static_hint: false,
                receiver_out: &mut receiver_out,
            },
        )
    }

    pub fn execute_named(
        &self,
        class_name: &str,
        name: &str,
        descriptor: Option<&str>,
        receiver: Option<Value>,
        args: Vec<Value>,
    ) -> Result<Value> {
        let method = self
            .dex
            .find_method(class_name, name, descriptor)
            .ok_or_else(|| anyhow::anyhow!("method {}.{} was not found", class_name, name))?;
        self.execute_method(method, receiver, args)
    }

    fn execute_at(&self, method_index: u32, call: DalvikCall<'_, '_>) -> Result<Value> {
        let DalvikCall {
            receiver,
            args,
            depth,
            steps,
            is_static_hint,
            receiver_out,
        } = call;
        if depth > self.limits.max_depth {
            bail!("Dalvik call depth exceeds {}", self.limits.max_depth);
        }
        let method_index16 = u16::try_from(method_index)
            .map_err(|_| anyhow::anyhow!("method index exceeds the DEX limit"))?;
        let method = self
            .dex
            .method(method_index16)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("method index {} is out of bounds", method_index))?;
        let encoded = self.dex.encoded_method(method_index).cloned();
        let is_static = encoded
            .as_ref()
            .map(|method| method.is_static())
            .unwrap_or(is_static_hint);
        let is_host_class = is_host_class(&method.class_name);
        let Some(encoded) = encoded else {
            return self.invoke_host(&method, receiver, args, is_static, receiver_out);
        };
        let Some(code) = encoded.code.clone() else {
            return self.invoke_host(&method, receiver, args, is_static, receiver_out);
        };
        if is_host_class {
            return self.invoke_host(&method, receiver, args, is_static, receiver_out);
        }
        self.run_code(
            &encoded,
            &code,
            DalvikCall {
                receiver,
                args,
                depth,
                steps,
                is_static_hint: false,
                receiver_out,
            },
        )
    }

    fn invoke_host(
        &self,
        method: &MethodRef,
        receiver: Option<Value>,
        args: Vec<Value>,
        is_static: bool,
        receiver_out: &mut Option<Value>,
    ) -> Result<Value> {
        let original_receiver = receiver.clone();
        let call = HostCall {
            class_name: method.class_name.clone(),
            name: method.name.clone(),
            descriptor: method.descriptor.clone(),
            receiver: if is_static { None } else { receiver },
            args,
        };
        let result = self.host.invoke(call).with_context(|| {
            format!(
                "host invocation failed for {}.{}",
                method.class_name, method.name
            )
        })?;
        *receiver_out = if is_static {
            None
        } else if method.name == "<init>" && matches!(&result, Value::Object(_)) {
            Some(result.clone())
        } else {
            original_receiver
        };
        Ok(result)
    }

    fn run_code(
        &self,
        encoded: &crate::compat::dex::EncodedMethod,
        code: &Code,
        call: DalvikCall<'_, '_>,
    ) -> Result<Value> {
        let DalvikCall {
            receiver,
            args,
            depth,
            steps,
            receiver_out,
            ..
        } = call;
        let mut registers = vec![Value::Null; code.registers_size as usize];
        let mut input_words = 0usize;
        if !encoded.is_static() && receiver.is_some() {
            input_words += 1;
        }
        input_words += args.iter().map(Value::word_width).sum::<usize>();
        if usize::from(code.ins_size) > input_words {
            input_words = usize::from(code.ins_size);
        }
        let mut input_register = registers.len().saturating_sub(input_words);
        let receiver_register = if !encoded.is_static() && receiver.is_some() {
            Some(input_register)
        } else {
            None
        };
        if let Some(receiver) = receiver {
            set_register(&mut registers, input_register, receiver)?;
            input_register += 1;
        }
        for arg in args {
            let width = arg.word_width();
            set_register(&mut registers, input_register, arg)?;
            input_register += width;
        }

        let mut pc = 0usize;
        let mut pending_result = Some(Value::Null);
        let mut pending_exception = None;
        loop {
            *steps += 1;
            if *steps > self.limits.max_steps {
                bail!(
                    "Dalvik instruction limit of {} was exceeded",
                    self.limits.max_steps
                );
            }
            let first = code_unit(code, pc)?;
            let opcode = (first & 0xff) as u8;
            let high = (first >> 8) as u8;
            let next_pc = pc + instruction_width(code, pc, opcode)?;
            match opcode {
                0x00 => pc = next_pc,
                0x01 | 0x04 | 0x07 => {
                    let (destination, source) = registers12(first);
                    let value = get_register(&registers, source)?.clone();
                    set_register(&mut registers, destination, value)?;
                    pc = next_pc;
                }
                0x02 | 0x05 | 0x08 => {
                    let destination = usize::from(high);
                    let source = usize::from(code_unit(code, pc + 1)?);
                    let value = get_register(&registers, source)?.clone();
                    set_register(&mut registers, destination, value)?;
                    pc = next_pc;
                }
                0x03 | 0x06 | 0x09 => {
                    let destination = usize::from(code_unit(code, pc + 1)?);
                    let source = usize::from(code_unit(code, pc + 2)?);
                    let value = get_register(&registers, source)?.clone();
                    set_register(&mut registers, destination, value)?;
                    pc = next_pc;
                }
                0x0a..=0x0c => {
                    let value = pending_result.take().unwrap_or(Value::Null);
                    set_register(&mut registers, usize::from(high), value)?;
                    pc = next_pc;
                }
                0x0d => {
                    let value = pending_exception
                        .take()
                        .ok_or_else(|| anyhow::anyhow!("move-exception without an exception"))?;
                    set_register(&mut registers, usize::from(high), value)?;
                    pc = next_pc;
                }
                0x0e => {
                    *receiver_out = receiver_register.map(|index| registers[index].clone());
                    return Ok(Value::Null);
                }
                0x0f..=0x11 => {
                    let value = get_register(&registers, usize::from(high))?.clone();
                    *receiver_out = receiver_register.map(|index| registers[index].clone());
                    return Ok(value);
                }
                0x12 => {
                    let destination = ((first >> 8) & 0x0f) as usize;
                    let literal = ((first >> 12) & 0x0f) as u8;
                    let literal = ((literal as i8) << 4 >> 4) as i32;
                    set_register(&mut registers, destination, Value::Int(literal))?;
                    pc = next_pc;
                }
                0x13 => {
                    let literal = i16::from_le_bytes(code_unit(code, pc + 1)?.to_le_bytes()) as i32;
                    set_register(&mut registers, usize::from(high), Value::Int(literal))?;
                    pc = next_pc;
                }
                0x14 => {
                    let literal =
                        i32_from_units(code_unit(code, pc + 1)?, code_unit(code, pc + 2)?);
                    set_register(&mut registers, usize::from(high), Value::Int(literal))?;
                    pc = next_pc;
                }
                0x15 => {
                    let literal = i32::from(code_unit(code, pc + 1)? as i16).wrapping_shl(16);
                    set_register(&mut registers, usize::from(high), Value::Int(literal))?;
                    pc = next_pc;
                }
                0x16 => {
                    let literal = i64::from(code_unit(code, pc + 1)? as i16);
                    set_register(&mut registers, usize::from(high), Value::Long(literal))?;
                    pc = next_pc;
                }
                0x17 => {
                    let literal = i64::from(i32_from_units(
                        code_unit(code, pc + 1)?,
                        code_unit(code, pc + 2)?,
                    ));
                    set_register(&mut registers, usize::from(high), Value::Long(literal))?;
                    pc = next_pc;
                }
                0x18 => {
                    let bits = u64_from_units(
                        code_unit(code, pc + 1)?,
                        code_unit(code, pc + 2)?,
                        code_unit(code, pc + 3)?,
                        code_unit(code, pc + 4)?,
                    );
                    set_register(&mut registers, usize::from(high), Value::Long(bits as i64))?;
                    pc = next_pc;
                }
                0x19 => {
                    let literal = i64::from(code_unit(code, pc + 1)? as i16).wrapping_shl(48);
                    set_register(&mut registers, usize::from(high), Value::Long(literal))?;
                    pc = next_pc;
                }
                0x1a => {
                    let index = u32::from(code_unit(code, pc + 1)?);
                    let value = self.dex.string(index)?.to_string();
                    set_register(&mut registers, usize::from(high), Value::String(value))?;
                    pc = next_pc;
                }
                0x1b => {
                    let index = u32_from_units(code_unit(code, pc + 1)?, code_unit(code, pc + 2)?);
                    let value = self.dex.string(index)?.to_string();
                    set_register(&mut registers, usize::from(high), Value::String(value))?;
                    pc = next_pc;
                }
                0x1c => {
                    let type_index = u32::from(code_unit(code, pc + 1)?);
                    let value = Value::Class(self.dex.type_name(type_index)?.to_string());
                    set_register(&mut registers, usize::from(high), value)?;
                    pc = next_pc;
                }
                0x1d | 0x1e => pc = next_pc,
                0x1f => {
                    let type_index = u32::from(code_unit(code, pc + 1)?);
                    let target = self.dex.type_name(type_index)?;
                    let value = get_register(&registers, usize::from(high))?.clone();
                    check_cast(self.dex, &value, target)?;
                    pc = next_pc;
                }
                0x20 => {
                    let (destination, source) = registers12(first);
                    let type_index = u32::from(code_unit(code, pc + 1)?);
                    let target = self.dex.type_name(type_index)?;
                    let value = get_register(&registers, source)?;
                    let result = instance_of(self.dex, value, target);
                    set_register(&mut registers, destination, bool_value(result))?;
                    pc = next_pc;
                }
                0x21 => {
                    let (destination, source) = registers12(first);
                    let length = array_length(get_register(&registers, source)?)?;
                    set_register(&mut registers, destination, Value::Int(length))?;
                    pc = next_pc;
                }
                0x22 => {
                    let type_index = u32::from(code_unit(code, pc + 1)?);
                    let class_name = self.dex.type_name(type_index)?.to_string();
                    set_register(&mut registers, usize::from(high), Value::object(class_name))?;
                    pc = next_pc;
                }
                0x23 => {
                    let (destination, length_register) = registers12(first);
                    let type_index = u32::from(code_unit(code, pc + 1)?);
                    let _ = self.dex.type_name(type_index)?;
                    let length = get_register(&registers, length_register)?
                        .as_i64()
                        .unwrap_or(0);
                    if length < 0 || length as usize > self.limits.max_array_elements {
                        bail!("invalid or excessive Dalvik array length");
                    }
                    set_register(
                        &mut registers,
                        destination,
                        Value::List(vec![Value::Null; length as usize]),
                    )?;
                    pc = next_pc;
                }
                0x24..=0x26 => {
                    bail!("Dalvik opcode 0x{:02x} is not implemented", opcode);
                }
                0x27 => {
                    let value = get_register(&registers, usize::from(high))?;
                    bail!("Dalvik throw: {}", value.display_string());
                }
                0x28 => {
                    let offset = (high as i8) as i32;
                    pc = branch_target(pc, offset)?;
                }
                0x29 => {
                    let offset = code_unit(code, pc + 1)? as i16 as i32;
                    pc = branch_target(pc, offset)?;
                }
                0x2a => {
                    let offset = i32_from_units(code_unit(code, pc + 1)?, code_unit(code, pc + 2)?);
                    pc = branch_target(pc, offset)?;
                }
                0x2b | 0x2c => bail!("Dalvik switch payloads are not implemented"),
                0x2d..=0x31 => {
                    let (destination, left, right) = registers23(first, code_unit(code, pc + 1)?);
                    let left_value = get_register(&registers, left)?;
                    let right_value = get_register(&registers, right)?;
                    let result = compare_values(opcode, left_value, right_value)?;
                    set_register(&mut registers, destination, Value::Int(result))?;
                    pc = next_pc;
                }
                0x32..=0x37 => {
                    let (left, right) = registers12(first);
                    let offset = code_unit(code, pc + 1)? as i16 as i32;
                    let yes = compare_branch(
                        opcode,
                        get_register(&registers, left)?,
                        get_register(&registers, right)?,
                    )?;
                    pc = if yes {
                        branch_target(pc, offset)?
                    } else {
                        pc + 2
                    };
                }
                0x38..=0x3d => {
                    let offset = code_unit(code, pc + 1)? as i16 as i32;
                    let yes =
                        compare_branch_zero(opcode, get_register(&registers, usize::from(high))?)?;
                    pc = if yes {
                        branch_target(pc, offset)?
                    } else {
                        pc + 2
                    };
                }
                0x44..=0x4a => {
                    let (destination, array_register, index_register) =
                        registers23(first, code_unit(code, pc + 1)?);
                    let array = get_register(&registers, array_register)?;
                    let index = get_register(&registers, index_register)?
                        .as_i64()
                        .unwrap_or(-1);
                    let value = array_get(array, index)?;
                    set_register(&mut registers, destination, value)?;
                    pc = next_pc;
                }
                0x4b..=0x51 => {
                    let (value_register, array_register, index_register) =
                        registers23(first, code_unit(code, pc + 1)?);
                    let value = get_register(&registers, value_register)?.clone();
                    let index = get_register(&registers, index_register)?
                        .as_i64()
                        .unwrap_or(-1);
                    let mut array = get_register(&registers, array_register)?.clone();
                    array_set(&mut array, index, value)?;
                    set_register(&mut registers, array_register, array)?;
                    pc = next_pc;
                }
                0x52..=0x58 => {
                    let (destination, object_register) = registers12(first);
                    let field_index = code_unit(code, pc + 1)?;
                    let field = self
                        .dex
                        .field(field_index)
                        .ok_or_else(|| anyhow::anyhow!("field index is out of bounds"))?;
                    let object = get_register(&registers, object_register)?;
                    let value = object.field(&field.name).unwrap_or(Value::Null);
                    set_register(&mut registers, destination, value)?;
                    pc = next_pc;
                }
                0x59..=0x5f => {
                    let (value_register, object_register) = registers12(first);
                    let field_index = code_unit(code, pc + 1)?;
                    let field = self
                        .dex
                        .field(field_index)
                        .ok_or_else(|| anyhow::anyhow!("field index is out of bounds"))?;
                    let value = get_register(&registers, value_register)?.clone();
                    let mut object = get_register(&registers, object_register)?.clone();
                    if !object.set_field(&field.name, value) {
                        bail!("iput target is not an object");
                    }
                    set_register(&mut registers, object_register, object)?;
                    pc = next_pc;
                }
                0x60..=0x66 => {
                    let field_index = code_unit(code, pc + 1)?;
                    let field = self
                        .dex
                        .field(field_index)
                        .ok_or_else(|| anyhow::anyhow!("field index is out of bounds"))?;
                    let key = static_key(&field.class_name, &field.name);
                    let value = self
                        .static_fields
                        .borrow()
                        .get(&key)
                        .cloned()
                        .unwrap_or(Value::Null);
                    set_register(&mut registers, usize::from(high), value)?;
                    pc = next_pc;
                }
                0x67..=0x6d => {
                    let field_index = code_unit(code, pc + 1)?;
                    let field = self
                        .dex
                        .field(field_index)
                        .ok_or_else(|| anyhow::anyhow!("field index is out of bounds"))?;
                    let value = get_register(&registers, usize::from(high))?.clone();
                    self.static_fields
                        .borrow_mut()
                        .insert(static_key(&field.class_name, &field.name), value);
                    pc = next_pc;
                }
                0x6e..=0x72 | 0x74..=0x78 => {
                    let is_static = matches!(opcode, 0x71 | 0x77);
                    let range = opcode >= 0x74;
                    let (method_index, call_receiver, call_args) = if range {
                        decode_invoke_range(
                            code,
                            pc,
                            first,
                            self.dex.method(code_unit(code, pc + 1)?),
                            is_static,
                            &registers,
                        )?
                    } else {
                        decode_invoke(
                            code,
                            pc,
                            first,
                            self.dex.method(code_unit(code, pc + 1)?),
                            is_static,
                            &registers,
                        )?
                    };
                    let method_index = method_index
                        .ok_or_else(|| anyhow::anyhow!("invoke method index is out of bounds"))?;
                    let receiver_register = if is_static {
                        None
                    } else if range {
                        Some(usize::from(code_unit(code, pc + 2)?))
                    } else {
                        Some(usize::from(code_unit(code, pc + 2)? & 0x0f))
                    };
                    let mut call_receiver_out = None;
                    let result = self.execute_at(
                        method_index,
                        DalvikCall {
                            receiver: call_receiver,
                            args: call_args,
                            depth: depth + 1,
                            steps: &mut *steps,
                            is_static_hint: is_static,
                            receiver_out: &mut call_receiver_out,
                        },
                    )?;
                    if let (Some(register), Some(updated)) = (receiver_register, call_receiver_out)
                    {
                        set_register(&mut registers, register, updated)?;
                    }
                    pending_result = Some(result);
                    pc = next_pc;
                }
                0x7b..=0x8f => {
                    let (destination, source) = registers12(first);
                    let value = convert_value(opcode, get_register(&registers, source)?)?;
                    set_register(&mut registers, destination, value)?;
                    pc = next_pc;
                }
                0x90..=0xaf => {
                    let (destination, left, right) = registers23(first, code_unit(code, pc + 1)?);
                    let value = arithmetic_value(
                        opcode,
                        get_register(&registers, left)?,
                        get_register(&registers, right)?,
                    )?;
                    set_register(&mut registers, destination, value)?;
                    pc = next_pc;
                }
                0xb0..=0xcf => {
                    let (destination, source) = registers12(first);
                    let value = arithmetic_value(
                        opcode - 0x20,
                        get_register(&registers, destination)?,
                        get_register(&registers, source)?,
                    )?;
                    set_register(&mut registers, destination, value)?;
                    pc = next_pc;
                }
                0xd0..=0xd7 => {
                    let (destination, source) = registers12(first);
                    let literal = code_unit(code, pc + 1)? as i16 as i32;
                    let value =
                        literal_arithmetic(opcode, get_register(&registers, source)?, literal)?;
                    set_register(&mut registers, destination, value)?;
                    pc = next_pc;
                }
                0xd8..=0xe2 => {
                    let second = code_unit(code, pc + 1)?;
                    let destination = usize::from(high);
                    let source = usize::from(second & 0xff);
                    let literal = ((second >> 8) as u8 as i8) as i32;
                    let value =
                        literal_arithmetic(opcode, get_register(&registers, source)?, literal)?;
                    set_register(&mut registers, destination, value)?;
                    pc = next_pc;
                }
                _ => bail!(
                    "unsupported Dalvik opcode 0x{:02x} at code unit {}",
                    opcode,
                    pc
                ),
            }
        }
    }
}

fn is_host_class(class_name: &str) -> bool {
    let class = class_name
        .strip_prefix('L')
        .and_then(|value| value.strip_suffix(';'))
        .unwrap_or(class_name)
        .replace('/', ".");
    class.starts_with("java.")
        || class.starts_with("javax.")
        || class.starts_with("android.")
        || class.starts_with("okhttp3.")
        || class.starts_with("okio.")
        || class.starts_with("wzread.host.")
        || class.starts_with("eu.kanade.tachiyomi.")
        || class.starts_with("eu.kanade.mihon.")
        || class.starts_with("kotlin.")
}

fn bool_value(value: bool) -> Value {
    Value::Int(i32::from(value))
}

fn code_unit(code: &Code, index: usize) -> Result<u16> {
    code.insns
        .get(index)
        .copied()
        .ok_or_else(|| anyhow::anyhow!("instruction points outside the code item"))
}

fn instruction_width(code: &Code, pc: usize, opcode: u8) -> Result<usize> {
    let width = match opcode {
        0x00
        | 0x01
        | 0x04
        | 0x07
        | 0x0a..=0x0d
        | 0x0e
        | 0x0f..=0x11
        | 0x12
        | 0x1d
        | 0x1e
        | 0x21
        | 0x27
        | 0x28
        | 0x7b..=0x8f
        | 0xb0..=0xcf => 1,
        0x02
        | 0x05
        | 0x08
        | 0x13
        | 0x15
        | 0x16
        | 0x19
        | 0x1a
        | 0x1c
        | 0x1f
        | 0x20
        | 0x22
        | 0x23
        | 0x29
        | 0x2d
        | 0x2e
        | 0x2f
        | 0x30
        | 0x31
        | 0x32..=0x51
        | 0x52..=0x6d
        | 0x90..=0xaf
        | 0xd0..=0xe2 => 2,
        0x03
        | 0x06
        | 0x09
        | 0x14
        | 0x17
        | 0x1b
        | 0x24
        | 0x25
        | 0x26
        | 0x2a
        | 0x2b
        | 0x2c
        | 0x6e..=0x78 => 3,
        0x18 => 5,
        _ => bail!("unknown Dalvik opcode 0x{:02x}", opcode),
    };
    if pc + width > code.insns.len() {
        bail!("truncated Dalvik instruction at code unit {}", pc);
    }
    Ok(width)
}

fn registers12(unit: u16) -> (usize, usize) {
    (
        ((unit >> 8) & 0x0f) as usize,
        ((unit >> 12) & 0x0f) as usize,
    )
}

fn registers23(first: u16, second: u16) -> (usize, usize, usize) {
    (
        ((first >> 8) & 0xff) as usize,
        (second & 0xff) as usize,
        ((second >> 8) & 0xff) as usize,
    )
}

fn get_register(registers: &[Value], index: usize) -> Result<&Value> {
    registers
        .get(index)
        .ok_or_else(|| anyhow::anyhow!("Dalvik register v{} is out of bounds", index))
}

fn set_register(registers: &mut [Value], index: usize, value: Value) -> Result<()> {
    let width = value.word_width();
    if index + width > registers.len() {
        bail!("Dalvik register v{} is out of bounds", index);
    }
    registers[index] = value;
    if width == 2 {
        registers[index + 1] = Value::Null;
    }
    Ok(())
}

fn i32_from_units(low: u16, high: u16) -> i32 {
    i32::from_le_bytes([low as u8, (low >> 8) as u8, high as u8, (high >> 8) as u8])
}

fn u32_from_units(low: u16, high: u16) -> u32 {
    u32::from_le_bytes([low as u8, (low >> 8) as u8, high as u8, (high >> 8) as u8])
}

fn u64_from_units(a: u16, b: u16, c: u16, d: u16) -> u64 {
    u64::from_le_bytes([
        a as u8,
        (a >> 8) as u8,
        b as u8,
        (b >> 8) as u8,
        c as u8,
        (c >> 8) as u8,
        d as u8,
        (d >> 8) as u8,
    ])
}

fn branch_target(pc: usize, offset: i32) -> Result<usize> {
    let target = (pc as i64) + i64::from(offset);
    if target < 0 {
        bail!("Dalvik branch target is negative");
    }
    Ok(target as usize)
}

fn static_key(class_name: &str, name: &str) -> String {
    format!("{}::{}", class_name, name)
}

fn array_length(value: &Value) -> Result<i32> {
    match value {
        Value::List(values) => Ok(values.len() as i32),
        Value::Bytes(values) => Ok(values.len() as i32),
        Value::String(value) => Ok(value.encode_utf16().count() as i32),
        _ => bail!("array-length target is not an array"),
    }
}

fn array_get(value: &Value, index: i64) -> Result<Value> {
    if index < 0 {
        bail!("negative Dalvik array index");
    }
    match value {
        Value::List(values) => values
            .get(index as usize)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("Dalvik array index is out of bounds")),
        Value::Bytes(values) => values
            .get(index as usize)
            .copied()
            .map(|value| Value::Int(i32::from(value)))
            .ok_or_else(|| anyhow::anyhow!("Dalvik array index is out of bounds")),
        _ => bail!("aget target is not an array"),
    }
}

fn array_set(value: &mut Value, index: i64, new_value: Value) -> Result<()> {
    if index < 0 {
        bail!("negative Dalvik array index");
    }
    match value {
        Value::List(values) => {
            let slot = values
                .get_mut(index as usize)
                .ok_or_else(|| anyhow::anyhow!("Dalvik array index is out of bounds"))?;
            *slot = new_value;
            Ok(())
        }
        Value::Bytes(values) => {
            let slot = values
                .get_mut(index as usize)
                .ok_or_else(|| anyhow::anyhow!("Dalvik array index is out of bounds"))?;
            *slot = new_value.as_i32().unwrap_or(0) as u8;
            Ok(())
        }
        _ => bail!("aput target is not an array"),
    }
}

fn compare_values(opcode: u8, left: &Value, right: &Value) -> Result<i32> {
    let ordering = match opcode {
        0x31 => left.as_i64().unwrap_or(0).cmp(&right.as_i64().unwrap_or(0)),
        0x2d | 0x2e => compare_float(
            left.as_f64().unwrap_or(f64::NAN),
            right.as_f64().unwrap_or(f64::NAN),
            opcode == 0x2d,
        ),
        0x2f | 0x30 => compare_float(
            left.as_f64().unwrap_or(f64::NAN),
            right.as_f64().unwrap_or(f64::NAN),
            opcode == 0x2f,
        ),
        _ => bail!("invalid comparison opcode"),
    };
    Ok(match ordering {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    })
}

fn compare_float(left: f64, right: f64, nan_less: bool) -> std::cmp::Ordering {
    if left.is_nan() || right.is_nan() {
        if nan_less {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        }
    } else {
        left.partial_cmp(&right)
            .unwrap_or(std::cmp::Ordering::Equal)
    }
}

fn compare_branch(opcode: u8, left: &Value, right: &Value) -> Result<bool> {
    let ordering = if left.as_f64().is_some() && right.as_f64().is_some() {
        left.as_f64().unwrap().partial_cmp(&right.as_f64().unwrap())
    } else if let (Some(left), Some(right)) = (left.as_str(), right.as_str()) {
        Some(left.cmp(right))
    } else {
        Some(left.display_string().cmp(&right.display_string()))
    };
    let ordering = ordering.unwrap_or(std::cmp::Ordering::Equal);
    Ok(match opcode {
        0x32 => left == right,
        0x33 => left != right,
        0x34 => ordering == std::cmp::Ordering::Less,
        0x35 => ordering != std::cmp::Ordering::Less,
        0x36 => ordering == std::cmp::Ordering::Greater,
        0x37 => ordering != std::cmp::Ordering::Greater,
        _ => bail!("invalid branch opcode"),
    })
}

fn compare_branch_zero(opcode: u8, value: &Value) -> Result<bool> {
    let zero = Value::Int(0);
    let mapped = match opcode {
        0x38 => 0x32,
        0x39 => 0x33,
        0x3a => 0x34,
        0x3b => 0x35,
        0x3c => 0x36,
        0x3d => 0x37,
        _ => bail!("invalid zero branch opcode"),
    };
    compare_branch(mapped, value, &zero)
}

fn instance_of(dex: &DexFile, value: &Value, target: &str) -> bool {
    if value.is_null() {
        return false;
    }
    let target_name = target
        .strip_prefix('L')
        .and_then(|value| value.strip_suffix(';'))
        .unwrap_or(target)
        .replace('/', ".");
    match value {
        Value::String(_) => {
            target_name == "java.lang.String"
                || target_name == "java.lang.Object"
                || target_name == "java.lang.CharSequence"
        }
        Value::List(_) => matches!(
            target_name.as_str(),
            "java.util.List" | "java.util.Collection" | "java.lang.Object"
        ),
        Value::Map(_) => matches!(target_name.as_str(), "java.util.Map" | "java.lang.Object"),
        Value::Object(object) => {
            let class = object.class_name.replace('/', ".");
            let class = class
                .strip_prefix('L')
                .and_then(|value| value.strip_suffix(';'))
                .unwrap_or(&class);
            dex.is_subclass(object.class_name.as_str(), target)
                || class == target_name
                || target_name == "java.lang.Object"
        }
        Value::Class(_) => target_name == "java.lang.Class" || target_name == "java.lang.Object",
        _ => target_name == "java.lang.Object",
    }
}

fn check_cast(dex: &DexFile, value: &Value, target: &str) -> Result<()> {
    if value.is_null() || instance_of(dex, value, target) {
        Ok(())
    } else {
        bail!(" Dalvik check-cast failed for {}", target)
    }
}

fn decode_invoke(
    code: &Code,
    pc: usize,
    first: u16,
    method: Option<&MethodRef>,
    is_static: bool,
    registers: &[Value],
) -> Result<(Option<u32>, Option<Value>, Vec<Value>)> {
    let method = method.ok_or_else(|| anyhow::anyhow!("invoke method index is out of bounds"))?;
    let method_index = u32::from(code_unit(code, pc + 1)?);
    let count = ((first >> 12) & 0x0f) as usize;
    let fifth = ((first >> 8) & 0x0f) as usize;
    let list = code_unit(code, pc + 2)?;
    if count > 5 {
        bail!("too many Dalvik invoke registers");
    }
    let mut register_numbers = Vec::with_capacity(count);
    for index in 0..count {
        let value = if index < 4 {
            (list >> (index * 4)) & 0x0f
        } else {
            fifth as u16
        };
        register_numbers.push(value as usize);
    }
    let (receiver, args) = invoke_values(method, is_static, &register_numbers, registers)?;
    Ok((Some(method_index), receiver, args))
}

fn decode_invoke_range(
    code: &Code,
    pc: usize,
    first: u16,
    method: Option<&MethodRef>,
    is_static: bool,
    registers: &[Value],
) -> Result<(Option<u32>, Option<Value>, Vec<Value>)> {
    let method = method.ok_or_else(|| anyhow::anyhow!("invoke method index is out of bounds"))?;
    let method_index = u32::from(code_unit(code, pc + 1)?);
    let count = ((first >> 8) & 0xff) as usize;
    let start = usize::from(code_unit(code, pc + 2)?);
    let register_numbers = (start..start + count).collect::<Vec<_>>();
    let (receiver, args) = invoke_values(method, is_static, &register_numbers, registers)?;
    Ok((Some(method_index), receiver, args))
}

fn invoke_values(
    method: &MethodRef,
    is_static: bool,
    register_numbers: &[usize],
    registers: &[Value],
) -> Result<(Option<Value>, Vec<Value>)> {
    let mut cursor = 0;
    let receiver = if is_static {
        None
    } else {
        let value = get_register(
            registers,
            *register_numbers
                .get(cursor)
                .ok_or_else(|| anyhow::anyhow!("missing invoke receiver"))?,
        )?
        .clone();
        cursor += 1;
        Some(value)
    };
    let mut args = Vec::with_capacity(method.parameter_types.len());
    for parameter in &method.parameter_types {
        let wide = is_wide_descriptor(parameter);
        let register = *register_numbers
            .get(cursor)
            .ok_or_else(|| anyhow::anyhow!("missing Dalvik invoke argument"))?;
        args.push(get_register(registers, register)?.clone());
        cursor += if wide { 2 } else { 1 };
    }
    Ok((receiver, args))
}

fn is_wide_descriptor(descriptor: &str) -> bool {
    matches!(descriptor, "J" | "D")
}

fn int_arg(value: &Value) -> Result<i32> {
    value
        .as_i32()
        .ok_or_else(|| anyhow::anyhow!("expected a 32-bit integer"))
}

fn long_arg(value: &Value) -> Result<i64> {
    value
        .as_i64()
        .ok_or_else(|| anyhow::anyhow!("expected a 64-bit integer"))
}

fn float_arg(value: &Value) -> Result<f32> {
    match value {
        Value::Float(value) => Ok(*value),
        Value::Int(value) => Ok(f32::from_bits(*value as u32)),
        Value::Long(value) => Ok(f32::from_bits(*value as u32)),
        Value::Double(value) => Ok(*value as f32),
        _ => bail!("expected a float"),
    }
}

fn double_arg(value: &Value) -> Result<f64> {
    match value {
        Value::Double(value) => Ok(*value),
        Value::Long(value) => Ok(f64::from_bits(*value as u64)),
        Value::Float(value) => Ok(f64::from(*value)),
        Value::Int(value) => Ok(f64::from_bits(*value as u32 as u64)),
        _ => bail!("expected a double"),
    }
}

fn convert_value(opcode: u8, value: &Value) -> Result<Value> {
    Ok(match opcode {
        0x7b => Value::Int(int_arg(value)?.wrapping_neg()),
        0x7c => Value::Int(!int_arg(value)?),
        0x7d => Value::Long(long_arg(value)?.wrapping_neg()),
        0x7e => Value::Long(!long_arg(value)?),
        0x7f => Value::Float(-float_arg(value)?),
        0x80 => Value::Double(-double_arg(value)?),
        0x81 => Value::Long(i64::from(int_arg(value)?)),
        0x82 => Value::Float(int_arg(value)? as f32),
        0x83 => Value::Double(f64::from(int_arg(value)?)),
        0x84 => Value::Int(long_arg(value)? as i32),
        0x85 => Value::Float(long_arg(value)? as f32),
        0x86 => Value::Double(long_arg(value)? as f64),
        0x87 => Value::Int(float_arg(value)? as i32),
        0x88 => Value::Long(float_arg(value)? as i64),
        0x89 => Value::Double(f64::from(float_arg(value)?)),
        0x8a => Value::Int(double_arg(value)? as i32),
        0x8b => Value::Long(double_arg(value)? as i64),
        0x8c => Value::Float(double_arg(value)? as f32),
        0x8d => Value::Int(i32::from(int_arg(value)? as i8)),
        0x8e => Value::Int(i32::from(int_arg(value)? as u16)),
        0x8f => Value::Int(i32::from(int_arg(value)? as i16)),
        _ => bail!("invalid conversion opcode"),
    })
}

fn arithmetic_value(opcode: u8, left: &Value, right: &Value) -> Result<Value> {
    match opcode {
        0x90..=0x9a => {
            let left = int_arg(left)?;
            let right = int_arg(right)?;
            Ok(Value::Int(match opcode {
                0x90 => left.wrapping_add(right),
                0x91 => left.wrapping_sub(right),
                0x92 => left.wrapping_mul(right),
                0x93 => {
                    if right == 0 {
                        bail!("Dalvik integer division by zero");
                    }
                    left.wrapping_div(right)
                }
                0x94 => {
                    if right == 0 {
                        bail!("Dalvik integer remainder by zero");
                    }
                    left.wrapping_rem(right)
                }
                0x95 => left & right,
                0x96 => left | right,
                0x97 => left ^ right,
                0x98 => left.wrapping_shl(right as u32 & 0x1f),
                0x99 => left.wrapping_shr(right as u32 & 0x1f),
                0x9a => (left as u32).wrapping_shr(right as u32 & 0x1f) as i32,
                _ => unreachable!(),
            }))
        }
        0x9b..=0xa5 => {
            let left = long_arg(left)?;
            let right = long_arg(right)?;
            Ok(Value::Long(match opcode {
                0x9b => left.wrapping_add(right),
                0x9c => left.wrapping_sub(right),
                0x9d => left.wrapping_mul(right),
                0x9e => {
                    if right == 0 {
                        bail!("Dalvik long division by zero");
                    }
                    left.wrapping_div(right)
                }
                0x9f => {
                    if right == 0 {
                        bail!("Dalvik long remainder by zero");
                    }
                    left.wrapping_rem(right)
                }
                0xa0 => left & right,
                0xa1 => left | right,
                0xa2 => left ^ right,
                0xa3 => left.wrapping_shl(right as u32 & 0x3f),
                0xa4 => left.wrapping_shr(right as u32 & 0x3f),
                0xa5 => ((left as u64).wrapping_shr(right as u32 & 0x3f)) as i64,
                _ => unreachable!(),
            }))
        }
        0xa6..=0xaa => {
            let left = float_arg(left)?;
            let right = float_arg(right)?;
            Ok(Value::Float(match opcode {
                0xa6 => left + right,
                0xa7 => left - right,
                0xa8 => left * right,
                0xa9 => left / right,
                0xaa => left % right,
                _ => unreachable!(),
            }))
        }
        0xab..=0xaf => {
            let left = double_arg(left)?;
            let right = double_arg(right)?;
            Ok(Value::Double(match opcode {
                0xab => left + right,
                0xac => left - right,
                0xad => left * right,
                0xae => left / right,
                0xaf => left % right,
                _ => unreachable!(),
            }))
        }
        _ => bail!("invalid arithmetic opcode 0x{:02x}", opcode),
    }
}

fn literal_arithmetic(opcode: u8, value: &Value, literal: i32) -> Result<Value> {
    let normalized = match opcode {
        0xd0 => 0x90,
        0xd1 => 0x91,
        0xd2 => 0x92,
        0xd3 => 0x93,
        0xd4 => 0x94,
        0xd5 => 0x95,
        0xd6 => 0x96,
        0xd7 => 0x97,
        0xd8 => 0x90,
        0xd9 => 0x91,
        0xda => 0x92,
        0xdb => 0x93,
        0xdc => 0x94,
        0xdd => 0x95,
        0xde => 0x96,
        0xdf => 0x97,
        0xe0 => 0x98,
        0xe1 => 0x99,
        0xe2 => 0x9a,
        _ => bail!("invalid literal arithmetic opcode"),
    };
    if matches!(opcode, 0xd1 | 0xd9) {
        return arithmetic_value(normalized, &Value::Int(literal), value);
    }
    arithmetic_value(normalized, value, &Value::Int(literal))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn method(descriptor: &str, parameters: Vec<&str>) -> MethodRef {
        MethodRef {
            class_idx: 0,
            proto_idx: 0,
            name_idx: 0,
            class_name: "LTest;".to_string(),
            name: "call".to_string(),
            descriptor: descriptor.to_string(),
            return_type: "V".to_string(),
            parameter_types: parameters.into_iter().map(str::to_string).collect(),
        }
    }

    fn code(first: u16, registers: u16) -> Code {
        Code {
            registers_size: registers,
            ins_size: 0,
            outs_size: 5,
            tries_size: 0,
            debug_info_off: 0,
            insns: vec![first, 0, 0x0343],
        }
    }

    #[test]
    fn decodes_35c_count_and_fifth_register() {
        let method = method("(B)V", vec!["B"]);
        let code = code(0x2070, 5);
        let mut registers = vec![Value::Null; 5];
        registers[3] = Value::object("LTest;");
        registers[4] = Value::Int(7);
        let (_, receiver, args) =
            decode_invoke(&code, 0, 0x2070, Some(&method), false, &registers).unwrap();
        assert_eq!(receiver, Some(Value::object("LTest;")));
        assert_eq!(args, vec![Value::Int(7)]);
    }

    #[test]
    fn decodes_static_35c_with_one_argument() {
        let method = method(
            "([Ljava/lang/Object;)Ljava/util/List;",
            vec!["[Ljava/lang/Object;"],
        );
        let mut code = code(0x1071, 3);
        code.insns[2] = 0x0002;
        let mut registers = vec![Value::Null; 3];
        registers[2] = Value::List(vec![Value::Int(1)]);
        let (_, receiver, args) =
            decode_invoke(&code, 0, 0x1071, Some(&method), true, &registers).unwrap();
        assert_eq!(receiver, None);
        assert_eq!(args, vec![Value::List(vec![Value::Int(1)])]);
    }
}
