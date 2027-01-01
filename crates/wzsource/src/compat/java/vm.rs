use super::{class_descriptor, normalize_class_name, JavaClass, JavaMethodRef, ValueConstant};
use crate::compat::host::{Host, HostCall};
use crate::compat::package::Package;
use crate::compat::value::{Object, Value};
use crate::compat::vm::VmLimits;
use anyhow::{bail, Context, Result};
use std::cell::RefCell;
use std::collections::HashMap;

pub struct JavaEngine<'a> {
    classes: Vec<JavaClass>,
    host: &'a dyn Host,
    limits: VmLimits,
}

pub struct JavaVm<'a> {
    classes: &'a [JavaClass],
    host: &'a dyn Host,
    limits: VmLimits,
    static_fields: RefCell<HashMap<String, Value>>,
}

impl<'a> JavaEngine<'a> {
    pub fn new(classes: Vec<JavaClass>, host: &'a dyn Host) -> Self {
        Self {
            classes,
            host,
            limits: VmLimits::default(),
        }
    }

    pub fn from_class_bytes(class_bytes: Vec<Vec<u8>>, host: &'a dyn Host) -> Result<Self> {
        let classes = class_bytes
            .iter()
            .map(|bytes| JavaClass::parse(bytes))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self::new(classes, host))
    }

    pub fn from_package(package: &Package, host: &'a dyn Host) -> Result<Self> {
        if package.class_files.is_empty() {
            bail!("package does not contain Java class files");
        }
        let classes = package
            .class_files
            .iter()
            .map(|bytes| JavaClass::parse(bytes))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self::new(classes, host))
    }

    pub fn with_limits(mut self, limits: VmLimits) -> Self {
        self.limits = limits;
        self
    }

    pub fn classes(&self) -> &[JavaClass] {
        &self.classes
    }

    pub fn execute(
        &self,
        class_name: &str,
        name: &str,
        descriptor: Option<&str>,
        receiver: Option<Value>,
        args: Vec<Value>,
    ) -> Result<Value> {
        let vm = JavaVm::with_limits(&self.classes, self.host, self.limits);
        vm.execute_named(class_name, name, descriptor, receiver, args)
    }
}

impl<'a> JavaVm<'a> {
    pub fn new(classes: &'a [JavaClass], host: &'a dyn Host) -> Self {
        Self::with_limits(classes, host, VmLimits::default())
    }

    pub fn with_limits(classes: &'a [JavaClass], host: &'a dyn Host, limits: VmLimits) -> Self {
        Self {
            classes,
            host,
            limits,
            static_fields: RefCell::new(HashMap::new()),
        }
    }

    pub fn execute_named(
        &self,
        class_name: &str,
        name: &str,
        descriptor: Option<&str>,
        receiver: Option<Value>,
        args: Vec<Value>,
    ) -> Result<Value> {
        let normalized = normalize_class_name(class_name);
        let class_index = self
            .classes
            .iter()
            .position(|class| normalize_class_name(&class.name) == normalized)
            .ok_or_else(|| anyhow::anyhow!("Java class {} was not found", class_name))?;
        let class = &self.classes[class_index];
        let method_index = class
            .method(name, descriptor)
            .ok_or_else(|| anyhow::anyhow!("Java method {}.{} was not found", class_name, name))?;
        let mut steps = 0;
        self.execute_at(class_index, method_index, receiver, args, 0, &mut steps)
    }

    fn execute_at(
        &self,
        class_index: usize,
        method_index: usize,
        receiver: Option<Value>,
        args: Vec<Value>,
        depth: usize,
        steps: &mut usize,
    ) -> Result<Value> {
        if depth > self.limits.max_depth {
            bail!("Java call depth exceeds {}", self.limits.max_depth);
        }
        let class = &self.classes[class_index];
        let method = class.methods.get(method_index).cloned().ok_or_else(|| {
            anyhow::anyhow!("Java method index {} is out of bounds", method_index)
        })?;
        let reference = JavaMethodRef {
            class_name: class.name.clone(),
            name: method.name.clone(),
            descriptor: method.descriptor.clone(),
        };
        if method.code.is_none() || is_host_class(&class.name) {
            return self.invoke_host(&reference, receiver, args, method.is_static());
        }
        self.run_code(class_index, method_index, receiver, args, depth, steps)
    }

    fn invoke_host(
        &self,
        reference: &JavaMethodRef,
        receiver: Option<Value>,
        args: Vec<Value>,
        is_static: bool,
    ) -> Result<Value> {
        self.host
            .invoke(HostCall {
                class_name: class_descriptor(&reference.class_name),
                name: reference.name.clone(),
                descriptor: reference.descriptor.clone(),
                receiver: if is_static { None } else { receiver },
                args,
            })
            .with_context(|| {
                format!(
                    "Java host invocation failed for {}.{}",
                    reference.class_name, reference.name
                )
            })
    }

    fn resolve_method(&self, reference: &JavaMethodRef) -> Option<(usize, usize)> {
        let mut class_index = self.classes.iter().position(|class| {
            normalize_class_name(&class.name) == normalize_class_name(&reference.class_name)
        })?;
        let mut remaining = self.classes.len().saturating_add(1);
        while remaining > 0 {
            remaining -= 1;
            let class = &self.classes[class_index];
            if let Some(method_index) = class.method(&reference.name, Some(&reference.descriptor)) {
                return Some((class_index, method_index));
            }
            let Some(super_name) = class.super_name.as_deref() else {
                break;
            };
            class_index = self.classes.iter().position(|class| {
                normalize_class_name(&class.name) == normalize_class_name(super_name)
            })?;
        }
        None
    }

    fn run_code(
        &self,
        class_index: usize,
        method_index: usize,
        receiver: Option<Value>,
        args: Vec<Value>,
        depth: usize,
        steps: &mut usize,
    ) -> Result<Value> {
        let method = &self.classes[class_index].methods[method_index];
        let code = method
            .code
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Java method has no code"))?;
        let mut locals = vec![Value::Null; code.max_locals as usize];
        let mut local_index = 0usize;
        if !method.is_static() {
            if let Some(receiver) = receiver {
                set_local(&mut locals, local_index, receiver)?;
            }
            local_index += 1;
        }
        for arg in args {
            let width = arg.word_width();
            set_local(&mut locals, local_index, arg)?;
            local_index += width;
        }
        let mut stack = Vec::<Value>::with_capacity(code.max_stack as usize);
        let mut pc = 0usize;
        loop {
            *steps += 1;
            if *steps > self.limits.max_steps {
                bail!(
                    "Java instruction limit of {} was exceeded",
                    self.limits.max_steps
                );
            }
            let instruction_pc = pc;
            let opcode = next_u8(&code.insns, &mut pc)?;
            match opcode {
                0x00 => {}
                0x01 => stack.push(Value::Null),
                0x02..=0x08 => stack.push(Value::Int(i32::from(opcode) - 3)),
                0x09 | 0x0a => stack.push(Value::Long(i64::from(opcode - 0x09))),
                0x0b..=0x0d => stack.push(Value::Float((opcode - 0x0b) as f32)),
                0x0e | 0x0f => stack.push(Value::Double(f64::from(opcode - 0x0e))),
                0x10 => {
                    let value = next_u8(&code.insns, &mut pc)? as i8;
                    stack.push(Value::Int(i32::from(value)));
                }
                0x11 => {
                    let value = next_i16(&code.insns, &mut pc)?;
                    stack.push(Value::Int(i32::from(value)));
                }
                0x12 => {
                    let index = next_u8(&code.insns, &mut pc)?;
                    stack.push(load_constant(&self.classes[class_index], index as u16)?);
                }
                0x13 | 0x14 => {
                    let index = next_u16(&code.insns, &mut pc)?;
                    stack.push(load_constant(&self.classes[class_index], index)?);
                }
                0x15..=0x19 => {
                    let index = next_u8(&code.insns, &mut pc)? as usize;
                    stack.push(get_local(&locals, index)?.clone());
                }
                0x1a..=0x2d => {
                    let index = (opcode - 0x1a) % 4;
                    stack.push(get_local(&locals, usize::from(index))?.clone());
                }
                0x2e..=0x35 => {
                    let index = pop(&mut stack)?.as_i64().unwrap_or(-1);
                    let array = pop(&mut stack)?;
                    stack.push(array_get(&array, index)?);
                }
                0x36..=0x3a => {
                    let index = next_u8(&code.insns, &mut pc)? as usize;
                    let value = pop(&mut stack)?;
                    set_local(&mut locals, index, value)?;
                }
                0x3b..=0x4e => {
                    let index = (opcode - 0x3b) % 4;
                    let value = pop(&mut stack)?;
                    set_local(&mut locals, usize::from(index), value)?;
                }
                0x4f..=0x56 => {
                    let value = pop(&mut stack)?;
                    let index = pop(&mut stack)?.as_i64().unwrap_or(-1);
                    let mut array = pop(&mut stack)?;
                    let original = array.clone();
                    array_set(&mut array, index, value)?;
                    replace_array_reference(&mut stack, &mut locals, &original, &array);
                }
                0x57 => {
                    pop(&mut stack)?;
                }
                0x58 => {
                    let value = pop(&mut stack)?;
                    if !value.is_wide() {
                        pop(&mut stack)?;
                    }
                }
                0x59 => {
                    let value = pop(&mut stack)?;
                    stack.push(value.clone());
                    stack.push(value);
                }
                0x5a => {
                    let first = pop(&mut stack)?;
                    let second = pop(&mut stack)?;
                    stack.push(first.clone());
                    stack.push(second);
                    stack.push(first);
                }
                0x5c => {
                    let first = pop(&mut stack)?;
                    if first.is_wide() {
                        stack.push(first.clone());
                        stack.push(first);
                    } else {
                        let second = pop(&mut stack)?;
                        stack.push(second.clone());
                        stack.push(first.clone());
                        stack.push(second);
                        stack.push(first);
                    }
                }
                0x5f => {
                    let first = pop(&mut stack)?;
                    let second = pop(&mut stack)?;
                    stack.push(first);
                    stack.push(second);
                }
                0x60..=0x73 | 0x78..=0x83 => {
                    let right = pop(&mut stack)?;
                    let left = pop(&mut stack)?;
                    stack.push(java_arithmetic(opcode, &left, &right)?);
                }
                0x74..=0x77 => {
                    let value = pop(&mut stack)?;
                    stack.push(java_negate(opcode, &value)?);
                }
                0x84 => {
                    let index = next_u8(&code.insns, &mut pc)? as usize;
                    let amount = next_u8(&code.insns, &mut pc)? as i8;
                    let value =
                        get_local(&locals, index)?.as_i32().unwrap_or(0) + i32::from(amount);
                    set_local(&mut locals, index, Value::Int(value))?;
                }
                0x85..=0x93 => {
                    let value = pop(&mut stack)?;
                    stack.push(java_convert(opcode, &value)?);
                }
                0x94..=0x98 => {
                    let right = pop(&mut stack)?;
                    let left = pop(&mut stack)?;
                    stack.push(Value::Int(java_compare(opcode, &left, &right)?));
                }
                0x99..=0x9e => {
                    let offset = next_i16(&code.insns, &mut pc)?;
                    let value = pop(&mut stack)?;
                    if java_branch_zero(opcode, &value)? {
                        pc = branch_target(instruction_pc, i32::from(offset))?;
                    }
                }
                0x9f..=0xa4 => {
                    let offset = next_i16(&code.insns, &mut pc)?;
                    let right = pop(&mut stack)?;
                    let left = pop(&mut stack)?;
                    if java_branch(opcode, &left, &right)? {
                        pc = branch_target(instruction_pc, i32::from(offset))?;
                    }
                }
                0xa5 | 0xa6 => {
                    let offset = next_i16(&code.insns, &mut pc)?;
                    let right = pop(&mut stack)?;
                    let left = pop(&mut stack)?;
                    let equal = left == right;
                    if (opcode == 0xa5 && equal) || (opcode == 0xa6 && !equal) {
                        pc = branch_target(instruction_pc, i32::from(offset))?;
                    }
                }
                0xa7 => {
                    let offset = next_i16(&code.insns, &mut pc)?;
                    pc = branch_target(instruction_pc, i32::from(offset))?;
                }
                0xa8 | 0xa9 => bail!("Java jsr/ret is not supported"),
                0xaa => {
                    while pc % 4 != 0 {
                        pc += 1;
                    }
                    let default = next_i32(&code.insns, &mut pc)?;
                    let low = next_i32(&code.insns, &mut pc)?;
                    let high = next_i32(&code.insns, &mut pc)?;
                    if high < low
                        || (high as i64 - low as i64 + 1) > self.limits.max_array_elements as i64
                    {
                        bail!("invalid tableswitch payload");
                    }
                    let count = (high - low + 1) as usize;
                    let mut offsets = Vec::with_capacity(count);
                    for _ in 0..count {
                        offsets.push(next_i32(&code.insns, &mut pc)?);
                    }
                    let index = pop(&mut stack)?.as_i32().unwrap_or(low);
                    let target = if index < low || index > high {
                        default
                    } else {
                        offsets[(index - low) as usize]
                    };
                    pc = branch_target(instruction_pc, target)?;
                }
                0xab => {
                    while pc % 4 != 0 {
                        pc += 1;
                    }
                    let default = next_i32(&code.insns, &mut pc)?;
                    let count = next_i32(&code.insns, &mut pc)?;
                    if count < 0 || count as usize > self.limits.max_array_elements {
                        bail!("invalid lookupswitch payload");
                    }
                    let mut pairs = Vec::with_capacity(count as usize);
                    for _ in 0..count {
                        pairs.push((
                            next_i32(&code.insns, &mut pc)?,
                            next_i32(&code.insns, &mut pc)?,
                        ));
                    }
                    let key = pop(&mut stack)?.as_i32().unwrap_or(0);
                    let target = pairs
                        .into_iter()
                        .find(|(candidate, _)| *candidate == key)
                        .map(|(_, offset)| offset)
                        .unwrap_or(default);
                    pc = branch_target(instruction_pc, target)?;
                }
                0xac..=0xb1 => {
                    if opcode == 0xb1 {
                        return Ok(Value::Null);
                    }
                    return pop(&mut stack);
                }
                0xb2..=0xb5 => {
                    let index = next_u16(&code.insns, &mut pc)?;
                    let field = self.classes[class_index].field_ref(index)?;
                    match opcode {
                        0xb2 => {
                            let value = self
                                .static_fields
                                .borrow()
                                .get(&static_key(&field.class_name, &field.name))
                                .cloned()
                                .unwrap_or(Value::Null);
                            stack.push(value);
                        }
                        0xb3 => {
                            let value = pop(&mut stack)?;
                            self.static_fields
                                .borrow_mut()
                                .insert(static_key(&field.class_name, &field.name), value);
                        }
                        0xb4 => {
                            let object = pop(&mut stack)?;
                            stack.push(object.field(&field.name).unwrap_or(Value::Null));
                        }
                        0xb5 => {
                            let value = pop(&mut stack)?;
                            let mut object = pop(&mut stack)?;
                            let original = object.clone();
                            if !object.set_field(&field.name, value) {
                                bail!("putfield target is not an object");
                            }
                            replace_object_reference(&mut stack, &mut locals, &original, &object);
                        }
                        _ => unreachable!(),
                    }
                }
                0xb6..=0xb9 => {
                    let index = next_u16(&code.insns, &mut pc)?;
                    if opcode == 0xb9 {
                        let _count = next_u8(&code.insns, &mut pc)?;
                        let _zero = next_u8(&code.insns, &mut pc)?;
                    }
                    let method_ref = self.classes[class_index].method_ref(index)?;
                    let parameter_count =
                        super::parse_parameter_types(&method_ref.descriptor).len();
                    let mut call_args = Vec::with_capacity(parameter_count);
                    for _ in 0..parameter_count {
                        call_args.push(pop(&mut stack)?);
                    }
                    call_args.reverse();
                    let is_static = opcode == 0xb8;
                    let call_receiver = if is_static {
                        None
                    } else {
                        Some(pop(&mut stack)?)
                    };
                    let return_void = method_ref.descriptor.ends_with(")V");
                    let resolved = self.resolve_method(&method_ref);
                    let mut result = if let Some((target_class, target_method)) = resolved {
                        self.execute_at(
                            target_class,
                            target_method,
                            call_receiver.clone(),
                            call_args,
                            depth + 1,
                            steps,
                        )?
                    } else {
                        self.invoke_host(&method_ref, call_receiver.clone(), call_args, is_static)?
                    };
                    if method_ref.name == "<init>" {
                        replace_constructor_receiver(
                            &mut stack,
                            &mut locals,
                            call_receiver.as_ref(),
                            &mut result,
                        );
                    }
                    if !return_void {
                        stack.push(result);
                    }
                }
                0xba => bail!("Java invokedynamic is not supported"),
                0xbb => {
                    let index = next_u16(&code.insns, &mut pc)?;
                    let ValueConstant::Class(name) = self.classes[class_index].constant(index)?
                    else {
                        bail!("Java new target is not a class");
                    };
                    stack.push(Value::Object(Object::new(class_descriptor(&name))));
                }
                0xbc | 0xbd => {
                    if opcode == 0xbd {
                        let _index = next_u16(&code.insns, &mut pc)?;
                    } else {
                        let _atype = next_u8(&code.insns, &mut pc)?;
                    }
                    let length = pop(&mut stack)?.as_i64().unwrap_or(-1);
                    if length < 0 || length as usize > self.limits.max_array_elements {
                        bail!("invalid Java array length");
                    }
                    stack.push(Value::List(vec![Value::Null; length as usize]));
                }
                0xbe => {
                    let value = pop(&mut stack)?;
                    stack.push(Value::Int(array_length(&value)?));
                }
                0xbf => {
                    let value = pop(&mut stack)?;
                    bail!("Java throw: {}", value.display_string());
                }
                0xc0 => {
                    let index = next_u16(&code.insns, &mut pc)?;
                    let ValueConstant::Class(name) = self.classes[class_index].constant(index)?
                    else {
                        bail!("checkcast target is not a class");
                    };
                    let value = pop(&mut stack)?;
                    if !value.is_null() && !java_instance_of(self.classes, &value, &name) {
                        bail!("Java checkcast failed for {}", name);
                    }
                    stack.push(value);
                }
                0xc1 => {
                    let index = next_u16(&code.insns, &mut pc)?;
                    let ValueConstant::Class(name) = self.classes[class_index].constant(index)?
                    else {
                        bail!("instanceof target is not a class");
                    };
                    let value = pop(&mut stack)?;
                    stack.push(bool_value(java_instance_of(self.classes, &value, &name)));
                }
                0xc2 | 0xc3 => {
                    pop(&mut stack)?;
                }
                0xc4 => {
                    let nested = next_u8(&code.insns, &mut pc)?;
                    match nested {
                        0x15..=0x19 => {
                            let index = next_u16(&code.insns, &mut pc)? as usize;
                            stack.push(get_local(&locals, index)?.clone());
                        }
                        0x36..=0x3a => {
                            let index = next_u16(&code.insns, &mut pc)? as usize;
                            let value = pop(&mut stack)?;
                            set_local(&mut locals, index, value)?;
                        }
                        0x84 => {
                            let index = next_u16(&code.insns, &mut pc)? as usize;
                            let amount = next_i16(&code.insns, &mut pc)?;
                            let value = get_local(&locals, index)?.as_i32().unwrap_or(0)
                                + i32::from(amount);
                            set_local(&mut locals, index, Value::Int(value))?;
                        }
                        _ => bail!("unsupported wide Java instruction"),
                    }
                }
                0xc5 => bail!("Java multianewarray is not supported"),
                0xc6 | 0xc7 => {
                    let offset = next_i16(&code.insns, &mut pc)?;
                    let value = pop(&mut stack)?;
                    if (opcode == 0xc6 && value.is_null()) || (opcode == 0xc7 && !value.is_null()) {
                        pc = branch_target(instruction_pc, i32::from(offset))?;
                    }
                }
                0xc8 => {
                    let offset = next_i32(&code.insns, &mut pc)?;
                    pc = branch_target(instruction_pc, offset)?;
                }
                0xc9 => bail!("Java jsr_w is not supported"),
                _ => bail!(
                    "unsupported Java opcode 0x{:02x} at {}",
                    opcode,
                    instruction_pc
                ),
            }
        }
    }
}

fn load_constant(class: &JavaClass, index: u16) -> Result<Value> {
    Ok(match class.constant(index)? {
        ValueConstant::Int(value) => Value::Int(value),
        ValueConstant::Float(value) => Value::Float(value),
        ValueConstant::Long(value) => Value::Long(value),
        ValueConstant::Double(value) => Value::Double(value),
        ValueConstant::String(value) => Value::String(value),
        ValueConstant::Class(value) => Value::Class(class_descriptor(&value)),
    })
}

fn get_local(locals: &[Value], index: usize) -> Result<&Value> {
    locals
        .get(index)
        .ok_or_else(|| anyhow::anyhow!("Java local {} is out of bounds", index))
}

fn set_local(locals: &mut [Value], index: usize, value: Value) -> Result<()> {
    let width = value.word_width();
    if index + width > locals.len() {
        bail!("Java local {} is out of bounds", index);
    }
    locals[index] = value;
    if width == 2 {
        locals[index + 1] = Value::Null;
    }
    Ok(())
}

fn pop(stack: &mut Vec<Value>) -> Result<Value> {
    stack
        .pop()
        .ok_or_else(|| anyhow::anyhow!("Java operand stack underflow"))
}

fn next_u8(code: &[u8], pc: &mut usize) -> Result<u8> {
    let value = *code
        .get(*pc)
        .ok_or_else(|| anyhow::anyhow!("truncated Java instruction"))?;
    *pc += 1;
    Ok(value)
}

fn next_u16(code: &[u8], pc: &mut usize) -> Result<u16> {
    let bytes = next_bytes(code, pc, 2)?;
    Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn next_i16(code: &[u8], pc: &mut usize) -> Result<i16> {
    Ok(next_u16(code, pc)? as i16)
}

fn next_i32(code: &[u8], pc: &mut usize) -> Result<i32> {
    let bytes = next_bytes(code, pc, 4)?;
    Ok(i32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn next_bytes<'a>(code: &'a [u8], pc: &mut usize, length: usize) -> Result<&'a [u8]> {
    let end = pc
        .checked_add(length)
        .ok_or_else(|| anyhow::anyhow!("Java instruction offset overflow"))?;
    if end > code.len() {
        bail!("truncated Java instruction");
    }
    let result = &code[*pc..end];
    *pc = end;
    Ok(result)
}

fn branch_target(pc: usize, offset: i32) -> Result<usize> {
    let target = pc as i64 + i64::from(offset);
    if target < 0 {
        bail!("Java branch target is negative");
    }
    Ok(target as usize)
}

fn static_key(class_name: &str, name: &str) -> String {
    format!("{}::{}", normalize_class_name(class_name), name)
}

fn bool_value(value: bool) -> Value {
    Value::Int(i32::from(value))
}

fn array_length(value: &Value) -> Result<i32> {
    match value {
        Value::List(values) => Ok(values.len() as i32),
        Value::Bytes(values) => Ok(values.len() as i32),
        Value::String(value) => Ok(value.encode_utf16().count() as i32),
        _ => bail!("arraylength target is not an array"),
    }
}

fn array_get(value: &Value, index: i64) -> Result<Value> {
    if index < 0 {
        bail!("negative Java array index");
    }
    match value {
        Value::List(values) => values
            .get(index as usize)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("Java array index is out of bounds")),
        Value::Bytes(values) => values
            .get(index as usize)
            .copied()
            .map(|value| Value::Int(i32::from(value)))
            .ok_or_else(|| anyhow::anyhow!("Java array index is out of bounds")),
        _ => bail!("Java array load target is not an array"),
    }
}

fn array_set(value: &mut Value, index: i64, new_value: Value) -> Result<()> {
    if index < 0 {
        bail!("negative Java array index");
    }
    match value {
        Value::List(values) => {
            let slot = values
                .get_mut(index as usize)
                .ok_or_else(|| anyhow::anyhow!("Java array index is out of bounds"))?;
            *slot = new_value;
            Ok(())
        }
        Value::Bytes(values) => {
            let slot = values
                .get_mut(index as usize)
                .ok_or_else(|| anyhow::anyhow!("Java array index is out of bounds"))?;
            *slot = new_value.as_i32().unwrap_or(0) as u8;
            Ok(())
        }
        _ => bail!("Java array store target is not an array"),
    }
}

fn java_arithmetic(opcode: u8, left: &Value, right: &Value) -> Result<Value> {
    match opcode {
        0x60..=0x63 => {
            let kind = (opcode - 0x60) % 4;
            if kind == 0 {
                Ok(Value::Int(
                    left.as_i32()
                        .unwrap_or(0)
                        .wrapping_add(right.as_i32().unwrap_or(0)),
                ))
            } else if kind == 1 {
                Ok(Value::Long(
                    left.as_i64()
                        .unwrap_or(0)
                        .wrapping_add(right.as_i64().unwrap_or(0)),
                ))
            } else if kind == 2 {
                Ok(Value::Float(
                    left.as_f64().unwrap_or(0.0) as f32 + right.as_f64().unwrap_or(0.0) as f32,
                ))
            } else {
                Ok(Value::Double(
                    left.as_f64().unwrap_or(0.0) + right.as_f64().unwrap_or(0.0),
                ))
            }
        }
        0x64..=0x67 => {
            let kind = (opcode - 0x64) % 4;
            if kind == 0 {
                Ok(Value::Int(
                    left.as_i32()
                        .unwrap_or(0)
                        .wrapping_sub(right.as_i32().unwrap_or(0)),
                ))
            } else if kind == 1 {
                Ok(Value::Long(
                    left.as_i64()
                        .unwrap_or(0)
                        .wrapping_sub(right.as_i64().unwrap_or(0)),
                ))
            } else if kind == 2 {
                Ok(Value::Float(
                    left.as_f64().unwrap_or(0.0) as f32 - right.as_f64().unwrap_or(0.0) as f32,
                ))
            } else {
                Ok(Value::Double(
                    left.as_f64().unwrap_or(0.0) - right.as_f64().unwrap_or(0.0),
                ))
            }
        }
        0x68..=0x6b => {
            let kind = (opcode - 0x68) % 4;
            if kind == 0 {
                Ok(Value::Int(
                    left.as_i32()
                        .unwrap_or(0)
                        .wrapping_mul(right.as_i32().unwrap_or(0)),
                ))
            } else if kind == 1 {
                Ok(Value::Long(
                    left.as_i64()
                        .unwrap_or(0)
                        .wrapping_mul(right.as_i64().unwrap_or(0)),
                ))
            } else if kind == 2 {
                Ok(Value::Float(
                    left.as_f64().unwrap_or(0.0) as f32 * right.as_f64().unwrap_or(0.0) as f32,
                ))
            } else {
                Ok(Value::Double(
                    left.as_f64().unwrap_or(0.0) * right.as_f64().unwrap_or(0.0),
                ))
            }
        }
        0x6c..=0x6f => {
            let kind = (opcode - 0x6c) % 4;
            if kind == 0 {
                let right = right.as_i32().unwrap_or(0);
                if right == 0 {
                    bail!("Java integer division by zero");
                }
                Ok(Value::Int(left.as_i32().unwrap_or(0).wrapping_div(right)))
            } else if kind == 1 {
                let right = right.as_i64().unwrap_or(0);
                if right == 0 {
                    bail!("Java long division by zero");
                }
                Ok(Value::Long(left.as_i64().unwrap_or(0).wrapping_div(right)))
            } else if kind == 2 {
                Ok(Value::Float(
                    left.as_f64().unwrap_or(0.0) as f32 / right.as_f64().unwrap_or(0.0) as f32,
                ))
            } else {
                Ok(Value::Double(
                    left.as_f64().unwrap_or(0.0) / right.as_f64().unwrap_or(0.0),
                ))
            }
        }
        0x70..=0x73 => {
            let kind = (opcode - 0x70) % 4;
            if kind == 0 {
                let right = right.as_i32().unwrap_or(0);
                if right == 0 {
                    bail!("Java integer remainder by zero");
                }
                Ok(Value::Int(left.as_i32().unwrap_or(0).wrapping_rem(right)))
            } else if kind == 1 {
                let right = right.as_i64().unwrap_or(0);
                if right == 0 {
                    bail!("Java long remainder by zero");
                }
                Ok(Value::Long(left.as_i64().unwrap_or(0).wrapping_rem(right)))
            } else if kind == 2 {
                Ok(Value::Float(
                    left.as_f64().unwrap_or(0.0) as f32 % right.as_f64().unwrap_or(0.0) as f32,
                ))
            } else {
                Ok(Value::Double(
                    left.as_f64().unwrap_or(0.0) % right.as_f64().unwrap_or(0.0),
                ))
            }
        }
        0x78 | 0x79 => {
            let shift = right.as_i32().unwrap_or(0) & if opcode == 0x78 { 0x1f } else { 0x3f };
            if opcode == 0x78 {
                Ok(Value::Int(
                    left.as_i32().unwrap_or(0).wrapping_shl(shift as u32),
                ))
            } else {
                Ok(Value::Long(
                    left.as_i64().unwrap_or(0).wrapping_shl(shift as u32),
                ))
            }
        }
        0x7a | 0x7b => {
            let shift = right.as_i32().unwrap_or(0) & if opcode == 0x7a { 0x1f } else { 0x3f };
            if opcode == 0x7a {
                Ok(Value::Int(
                    left.as_i32().unwrap_or(0).wrapping_shr(shift as u32),
                ))
            } else {
                Ok(Value::Long(
                    left.as_i64().unwrap_or(0).wrapping_shr(shift as u32),
                ))
            }
        }
        0x7c | 0x7d => {
            let shift = right.as_i32().unwrap_or(0) & if opcode == 0x7c { 0x1f } else { 0x3f };
            if opcode == 0x7c {
                Ok(Value::Int(
                    ((left.as_i32().unwrap_or(0) as u32).wrapping_shr(shift as u32)) as i32,
                ))
            } else {
                Ok(Value::Long(
                    ((left.as_i64().unwrap_or(0) as u64).wrapping_shr(shift as u32)) as i64,
                ))
            }
        }
        0x7e..=0x83 => {
            let left = left.as_i64().unwrap_or(0);
            let right = right.as_i64().unwrap_or(0);
            match opcode {
                0x7e => Ok(Value::Int((left & right) as i32)),
                0x7f => Ok(Value::Long(left & right)),
                0x80 => Ok(Value::Int((left | right) as i32)),
                0x81 => Ok(Value::Long(left | right)),
                0x82 => Ok(Value::Int((left ^ right) as i32)),
                0x83 => Ok(Value::Long(left ^ right)),
                _ => unreachable!(),
            }
        }
        _ => bail!("invalid Java arithmetic opcode"),
    }
}

fn java_negate(opcode: u8, value: &Value) -> Result<Value> {
    Ok(match opcode {
        0x74 => Value::Int(value.as_i32().unwrap_or(0).wrapping_neg()),
        0x75 => Value::Long(value.as_i64().unwrap_or(0).wrapping_neg()),
        0x76 => Value::Float(-(value.as_f64().unwrap_or(0.0) as f32)),
        0x77 => Value::Double(-value.as_f64().unwrap_or(0.0)),
        _ => bail!("invalid Java negation opcode"),
    })
}

fn java_convert(opcode: u8, value: &Value) -> Result<Value> {
    Ok(match opcode {
        0x85 => Value::Long(i64::from(value.as_i32().unwrap_or(0))),
        0x86 => Value::Float(value.as_i32().unwrap_or(0) as f32),
        0x87 => Value::Double(f64::from(value.as_i32().unwrap_or(0))),
        0x88 => Value::Int(value.as_i64().unwrap_or(0) as i32),
        0x89 => Value::Float(value.as_i64().unwrap_or(0) as f32),
        0x8a => Value::Double(value.as_i64().unwrap_or(0) as f64),
        0x8b => Value::Int(value.as_f64().unwrap_or(0.0) as i32),
        0x8c => Value::Long(value.as_f64().unwrap_or(0.0) as i64),
        0x8d => Value::Double(f64::from(value.as_f64().unwrap_or(0.0) as f32)),
        0x8e => Value::Int(value.as_f64().unwrap_or(0.0) as i32),
        0x8f => Value::Long(value.as_f64().unwrap_or(0.0) as i64),
        0x90 => Value::Float(value.as_f64().unwrap_or(0.0) as f32),
        0x91 => Value::Int((value.as_i32().unwrap_or(0) as i8) as i32),
        0x92 => Value::Int((value.as_i32().unwrap_or(0) as u16) as i32),
        0x93 => Value::Int((value.as_i32().unwrap_or(0) as i16) as i32),
        _ => bail!("invalid Java conversion opcode"),
    })
}

fn java_compare(opcode: u8, left: &Value, right: &Value) -> Result<i32> {
    if opcode == 0x94 {
        return Ok(
            match left.as_i64().unwrap_or(0).cmp(&right.as_i64().unwrap_or(0)) {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
            },
        );
    }
    let left = left.as_f64().unwrap_or(f64::NAN);
    let right = right.as_f64().unwrap_or(f64::NAN);
    if left.is_nan() || right.is_nan() {
        return Ok(if matches!(opcode, 0x95 | 0x97) { -1 } else { 1 });
    }
    Ok(match left.partial_cmp(&right).unwrap() {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    })
}

fn java_branch_zero(opcode: u8, value: &Value) -> Result<bool> {
    let value = value.as_i64().unwrap_or(0);
    Ok(match opcode {
        0x99 => value == 0,
        0x9a => value != 0,
        0x9b => value < 0,
        0x9c => value >= 0,
        0x9d => value > 0,
        0x9e => value <= 0,
        _ => bail!("invalid Java zero branch"),
    })
}

fn java_branch(opcode: u8, left: &Value, right: &Value) -> Result<bool> {
    let ordering = left
        .as_f64()
        .and_then(|left| right.as_f64().and_then(|right| left.partial_cmp(&right)))
        .unwrap_or(std::cmp::Ordering::Equal);
    Ok(match opcode {
        0x9f => left == right,
        0xa0 => left != right,
        0xa1 => ordering == std::cmp::Ordering::Less,
        0xa2 => ordering != std::cmp::Ordering::Less,
        0xa3 => ordering == std::cmp::Ordering::Greater,
        0xa4 => ordering != std::cmp::Ordering::Greater,
        _ => bail!("invalid Java branch"),
    })
}

fn java_instance_of(classes: &[JavaClass], value: &Value, target: &str) -> bool {
    if value.is_null() {
        return false;
    }
    let target = normalize_class_name(target);
    match value {
        Value::Object(object) => {
            let class = normalize_class_name(&object.class_name);
            let subclass = classes
                .iter()
                .find(|candidate| normalize_class_name(&candidate.name) == class)
                .map(|candidate| candidate.is_subclass(classes, &class, &target))
                .unwrap_or(false);
            class == target || target == "java/lang/Object" || subclass
        }
        Value::String(_) => matches!(
            target.as_str(),
            "java/lang/String" | "java/lang/Object" | "java/lang/CharSequence"
        ),
        Value::List(_) => matches!(
            target.as_str(),
            "java/util/List" | "java/util/Collection" | "java/lang/Object"
        ),
        Value::Map(_) => matches!(target.as_str(), "java/util/Map" | "java/lang/Object"),
        Value::Class(_) => matches!(target.as_str(), "java/lang/Class" | "java/lang/Object"),
        _ => target == "java/lang/Object",
    }
}

fn replace_array_reference(
    stack: &mut [Value],
    locals: &mut [Value],
    original: &Value,
    replacement: &Value,
) {
    replace_matching(stack, original, replacement);
    replace_matching(locals, original, replacement);
}

fn replace_object_reference(
    stack: &mut [Value],
    locals: &mut [Value],
    original: &Value,
    replacement: &Value,
) {
    replace_matching(stack, original, replacement);
    replace_matching(locals, original, replacement);
}

fn replace_matching(values: &mut [Value], original: &Value, replacement: &Value) {
    for value in values {
        if value == original {
            *value = replacement.clone();
        }
    }
}

fn replace_constructor_receiver(
    stack: &mut [Value],
    locals: &mut [Value],
    receiver: Option<&Value>,
    result: &mut Value,
) {
    let Some(receiver) = receiver else {
        return;
    };
    if !matches!(result, Value::Object(_)) {
        return;
    }
    if stack.last() == Some(receiver) {
        if let Some(last) = stack.last_mut() {
            *last = result.clone();
        }
    } else if let Some(local) = locals.iter_mut().find(|local| *local == receiver) {
        *local = result.clone();
    }
}

fn is_host_class(class_name: &str) -> bool {
    let class = normalize_class_name(class_name).replace('/', ".");
    class.starts_with("java.")
        || class.starts_with("javax.")
        || class.starts_with("android.")
        || class.starts_with("okhttp3.")
        || class.starts_with("okio.")
        || class.starts_with("wzread.host.")
}
