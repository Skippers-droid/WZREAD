use super::{class_descriptor, normalize_class_name, JavaClass, ValueConstant};
use crate::compat::value::Value;
use anyhow::{bail, Result};

pub(super) fn load_constant(class: &JavaClass, index: u16) -> Result<Value> {
    Ok(match class.constant(index)? {
        ValueConstant::Int(value) => Value::Int(value),
        ValueConstant::Float(value) => Value::Float(value),
        ValueConstant::Long(value) => Value::Long(value),
        ValueConstant::Double(value) => Value::Double(value),
        ValueConstant::String(value) => Value::String(value),
        ValueConstant::Class(value) => Value::Class(class_descriptor(&value)),
    })
}

pub(super) fn get_local(locals: &[Value], index: usize) -> Result<&Value> {
    locals
        .get(index)
        .ok_or_else(|| anyhow::anyhow!("Java local {} is out of bounds", index))
}

pub(super) fn set_local(locals: &mut [Value], index: usize, value: Value) -> Result<()> {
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

pub(super) fn pop(stack: &mut Vec<Value>) -> Result<Value> {
    stack
        .pop()
        .ok_or_else(|| anyhow::anyhow!("Java operand stack underflow"))
}

pub(super) fn next_u8(code: &[u8], pc: &mut usize) -> Result<u8> {
    let value = *code
        .get(*pc)
        .ok_or_else(|| anyhow::anyhow!("truncated Java instruction"))?;
    *pc += 1;
    Ok(value)
}

pub(super) fn next_u16(code: &[u8], pc: &mut usize) -> Result<u16> {
    let bytes = next_bytes(code, pc, 2)?;
    Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
}

pub(super) fn next_i16(code: &[u8], pc: &mut usize) -> Result<i16> {
    Ok(next_u16(code, pc)? as i16)
}

pub(super) fn next_i32(code: &[u8], pc: &mut usize) -> Result<i32> {
    let bytes = next_bytes(code, pc, 4)?;
    Ok(i32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

pub(super) fn next_bytes<'a>(code: &'a [u8], pc: &mut usize, length: usize) -> Result<&'a [u8]> {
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

pub(super) fn branch_target(pc: usize, offset: i32) -> Result<usize> {
    let target = pc as i64 + i64::from(offset);
    if target < 0 {
        bail!("Java branch target is negative");
    }
    Ok(target as usize)
}

pub(super) fn static_key(class_name: &str, name: &str) -> String {
    format!("{}::{}", normalize_class_name(class_name), name)
}

pub(super) fn bool_value(value: bool) -> Value {
    Value::Int(i32::from(value))
}

pub(super) fn array_length(value: &Value) -> Result<i32> {
    match value {
        Value::List(values) => Ok(values.len() as i32),
        Value::Bytes(values) => Ok(values.len() as i32),
        Value::String(value) => Ok(value.encode_utf16().count() as i32),
        _ => bail!("arraylength target is not an array"),
    }
}

pub(super) fn array_get(value: &Value, index: i64) -> Result<Value> {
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

pub(super) fn array_set(value: &mut Value, index: i64, new_value: Value) -> Result<()> {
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

pub(super) fn java_arithmetic(opcode: u8, left: &Value, right: &Value) -> Result<Value> {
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

pub(super) fn java_negate(opcode: u8, value: &Value) -> Result<Value> {
    Ok(match opcode {
        0x74 => Value::Int(value.as_i32().unwrap_or(0).wrapping_neg()),
        0x75 => Value::Long(value.as_i64().unwrap_or(0).wrapping_neg()),
        0x76 => Value::Float(-(value.as_f64().unwrap_or(0.0) as f32)),
        0x77 => Value::Double(-value.as_f64().unwrap_or(0.0)),
        _ => bail!("invalid Java negation opcode"),
    })
}

pub(super) fn java_convert(opcode: u8, value: &Value) -> Result<Value> {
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

pub(super) fn java_compare(opcode: u8, left: &Value, right: &Value) -> Result<i32> {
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

pub(super) fn java_branch_zero(opcode: u8, value: &Value) -> Result<bool> {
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

pub(super) fn java_branch(opcode: u8, left: &Value, right: &Value) -> Result<bool> {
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

pub(super) fn java_instance_of(classes: &[JavaClass], value: &Value, target: &str) -> bool {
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

pub(super) fn replace_array_reference(
    stack: &mut [Value],
    locals: &mut [Value],
    original: &Value,
    replacement: &Value,
) {
    replace_matching(stack, original, replacement);
    replace_matching(locals, original, replacement);
}

pub(super) fn replace_object_reference(
    stack: &mut [Value],
    locals: &mut [Value],
    original: &Value,
    replacement: &Value,
) {
    replace_matching(stack, original, replacement);
    replace_matching(locals, original, replacement);
}

pub(super) fn replace_matching(values: &mut [Value], original: &Value, replacement: &Value) {
    for value in values {
        if value == original {
            *value = replacement.clone();
        }
    }
}

pub(super) fn replace_constructor_receiver(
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

pub(super) fn is_host_class(class_name: &str) -> bool {
    let class = normalize_class_name(class_name).replace('/', ".");
    class.starts_with("java.")
        || class.starts_with("javax.")
        || class.starts_with("android.")
        || class.starts_with("okhttp3.")
        || class.starts_with("okio.")
        || class.starts_with("wzread.host.")
}
