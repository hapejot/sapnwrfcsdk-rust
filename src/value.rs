use std::fmt::Display;

use serde::ser::Serialize;

use crate::{string::SapString, structure::SapStructure, table::SapTable};

/// Represents a value in the SAP RFC protocol, which can be of various types.
/// This enum can hold an empty value, a string, an integer, a float, a table, or a structure.
/// It implements serialization for use with Serde, allowing it to be easily
/// converted to formats like JSON.
#[derive(Debug)]
pub enum Value {
    Empty,
    String(SapString),
    Int(i64),
    Float(f64),
    Table(SapTable),
    Structure(SapStructure),
}

impl Value {
    /// Kurzbezeichnung der Variante, für Fehlermeldungen (ohne Nutzdaten).
    pub fn kind(&self) -> &'static str {
        match self {
            Value::Empty => "empty",
            Value::String(_) => "string",
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Table(_) => "table",
            Value::Structure(_) => "structure",
        }
    }
}

impl Serialize for Value {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            Value::Empty => serializer.serialize_unit(),
            Value::String(s) => serializer.serialize_str(&String::from(s)),
            Value::Int(i) => serializer.serialize_i64(*i),
            Value::Float(f) => serializer.serialize_f64(*f),
            Value::Table(t) => t.serialize(serializer),
            Value::Structure(s) => s.serialize(serializer),
        }
    }
}

impl Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::String(s) => write!(f, "{}", String::from(s)),
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(x) => write!(f, "{x}"),
            Value::Table(_) => write!(f, "<table>"),
            Value::Structure(_) => write!(f, "<structure>"),
            Value::Empty => Ok(()),
        }
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Value::String(SapString::from(value))
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Value::String(SapString::from(value))
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Value::Int(value)
    }
}

impl From<i32> for Value {
    fn from(value: i32) -> Self {
        Value::Int(value as i64)
    }
}

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Value::Float(value)
    }
}
