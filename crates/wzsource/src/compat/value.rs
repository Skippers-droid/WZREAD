use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map as JsonMap, Number as JsonNumber, Value as JsonValue};
use std::collections::BTreeMap;

const MAX_JSON_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Object {
    pub class_name: String,
    pub fields: BTreeMap<String, Value>,
}

impl Object {
    pub fn new(class_name: impl Into<String>) -> Self {
        Self {
            class_name: class_name.into(),
            fields: BTreeMap::new(),
        }
    }

    pub fn with_field(mut self, name: impl Into<String>, value: Value) -> Self {
        self.fields.insert(name.into(), value);
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Value {
    #[default]
    Null,
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    String(String),
    Object(Object),
    List(Vec<Value>),
    Map(BTreeMap<String, Value>),
    Bytes(Vec<u8>),
    Class(String),
}

impl Value {
    pub fn object(class_name: impl Into<String>) -> Self {
        Self::Object(Object::new(class_name))
    }

    pub fn with_field(mut self, name: impl Into<String>, value: Value) -> Self {
        self.set_field(&name.into(), value);
        self
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    pub fn is_wide(&self) -> bool {
        matches!(self, Self::Long(_) | Self::Double(_))
    }

    pub fn word_width(&self) -> usize {
        if self.is_wide() {
            2
        } else {
            1
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(value) => Some(i64::from(*value)),
            Self::Long(value) => Some(*value),
            Self::Float(value) => Some(*value as i64),
            Self::Double(value) => Some(*value as i64),
            _ => None,
        }
    }

    pub fn as_i32(&self) -> Option<i32> {
        self.as_i64().map(|value| value as i32)
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Int(value) => Some(f64::from(*value)),
            Self::Long(value) => Some(*value as f64),
            Self::Float(value) => Some(f64::from(*value)),
            Self::Double(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&Object> {
        match self {
            Self::Object(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_object_mut(&mut self) -> Option<&mut Object> {
        match self {
            Self::Object(value) => Some(value),
            _ => None,
        }
    }

    pub fn truthy(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Int(value) => *value != 0,
            Self::Long(value) => *value != 0,
            Self::Float(value) => *value != 0.0,
            Self::Double(value) => *value != 0.0,
            Self::String(value) => !value.is_empty(),
            Self::Bytes(value) => !value.is_empty(),
            Self::List(value) => !value.is_empty(),
            Self::Map(value) => !value.is_empty(),
            _ => true,
        }
    }

    pub fn display_string(&self) -> String {
        match self {
            Self::Null => "null".to_string(),
            Self::Int(value) => value.to_string(),
            Self::Long(value) => value.to_string(),
            Self::Float(value) => value.to_string(),
            Self::Double(value) => value.to_string(),
            Self::String(value) => value.clone(),
            Self::Object(value) => value.class_name.clone(),
            Self::List(values) => format!(
                "[{}]",
                values
                    .iter()
                    .map(Self::display_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::Map(values) => format!("{:?}", values),
            Self::Bytes(values) => format!("{:?}", values),
            Self::Class(value) => value.clone(),
        }
    }

    pub fn field(&self, name: &str) -> Option<Value> {
        match self {
            Self::Object(object) => object.fields.get(name).cloned(),
            Self::Map(values) => values.get(name).cloned(),
            _ => None,
        }
    }

    pub fn set_field(&mut self, name: &str, value: Value) -> bool {
        match self {
            Self::Object(object) => {
                object.fields.insert(name.to_string(), value);
                true
            }
            Self::Map(values) => {
                values.insert(name.to_string(), value);
                true
            }
            _ => false,
        }
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::String(value.to_string())
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl From<i32> for Value {
    fn from(value: i32) -> Self {
        Self::Int(value)
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Self::Long(value)
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Int(i32::from(value))
    }
}

pub fn value_to_json(value: &Value) -> Result<JsonValue> {
    value_to_json_at(value, 0)
}

fn value_to_json_at(value: &Value, depth: usize) -> Result<JsonValue> {
    if depth > MAX_JSON_DEPTH {
        bail!("extension value exceeds the JSON nesting limit");
    }
    Ok(match value {
        Value::Null => JsonValue::Null,
        Value::Int(value) => JsonValue::from(*value),
        Value::Long(value) => JsonValue::from(*value),
        Value::Float(value) => float_json(f64::from(*value)),
        Value::Double(value) => float_json(*value),
        Value::String(value) | Value::Class(value) => JsonValue::String(value.clone()),
        Value::Object(object) => {
            let mut fields = JsonMap::new();
            for (name, value) in &object.fields {
                fields.insert(name.clone(), value_to_json_at(value, depth + 1)?);
            }
            JsonValue::Object(fields)
        }
        Value::List(values) => JsonValue::Array(
            values
                .iter()
                .map(|value| value_to_json_at(value, depth + 1))
                .collect::<Result<Vec<_>>>()?,
        ),
        Value::Map(values) => {
            let mut fields = JsonMap::new();
            for (name, value) in values {
                fields.insert(name.clone(), value_to_json_at(value, depth + 1)?);
            }
            JsonValue::Object(fields)
        }
        Value::Bytes(values) => {
            JsonValue::Array(values.iter().map(|value| JsonValue::from(*value)).collect())
        }
    })
}

fn float_json(value: f64) -> JsonValue {
    JsonNumber::from_f64(value)
        .map(JsonValue::Number)
        .unwrap_or(JsonValue::Null)
}

/// Convert a plain JSON value (e.g. returned by the JVM bridge) into the
/// compat `Value` model. This is the reverse of `value_to_json`:
/// booleans become `Int(0/1)`, integral numbers become `Int`/`Long`,
/// fractional numbers become `Double`, objects become `Map`.
pub fn json_to_value(json: &JsonValue) -> Result<Value> {
    json_to_value_at(json, 0)
}

fn json_to_value_at(json: &JsonValue, depth: usize) -> Result<Value> {
    if depth > MAX_JSON_DEPTH {
        bail!("JSON value exceeds the nesting limit");
    }
    Ok(match json {
        JsonValue::Null => Value::Null,
        JsonValue::Bool(b) => Value::Int(i32::from(*b)),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                if i >= i32::MIN as i64 && i <= i32::MAX as i64 {
                    Value::Int(i as i32)
                } else {
                    Value::Long(i)
                }
            } else if let Some(u) = n.as_u64() {
                if u <= i32::MAX as u64 {
                    Value::Int(u as i32)
                } else if u <= i64::MAX as u64 {
                    Value::Long(u as i64)
                } else {
                    Value::Double(u as f64)
                }
            } else {
                Value::Double(n.as_f64().unwrap_or(0.0))
            }
        }
        JsonValue::String(s) => Value::String(s.clone()),
        JsonValue::Array(items) => Value::List(
            items
                .iter()
                .map(|item| json_to_value_at(item, depth + 1))
                .collect::<Result<Vec<_>>>()?,
        ),
        JsonValue::Object(map) => Value::Map(
            map.iter()
                .map(|(k, v)| Ok((k.clone(), json_to_value_at(v, depth + 1)?)))
                .collect::<Result<BTreeMap<_, _>>>()?,
        ),
    })
}
