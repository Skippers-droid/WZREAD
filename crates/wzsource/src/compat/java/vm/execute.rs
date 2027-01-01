use super::helpers::*;
use super::*;
use crate::compat::java::parse_parameter_types;

impl<'a> JavaVm<'a> {
    pub(super) fn run_code(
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
                        parse_parameter_types(&method_ref.descriptor).len();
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
