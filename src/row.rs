use crate::error::{Result, SqliteError};
use std::fmt;

/// Column types supported by our database.
#[derive(Debug, Clone, PartialEq)]
pub enum ColumnType {
    Integer,
    Text(usize), // max length
}

/// A column definition: name + type.
#[derive(Debug, Clone)]
pub struct ColumnDef {
    pub name: String,
    pub col_type: ColumnType,
}

/// Schema for a table: its name and columns.
#[derive(Debug, Clone)]
pub struct Schema {
    pub table_name: String,
    pub columns: Vec<ColumnDef>,
}

impl Schema {
    /// Calculate the byte size of a serialized row for this schema.
    /// Layout: [4 bytes key (u32)] + [column data...]
    /// Integer columns: 4 bytes each
    /// Text columns: 4 bytes length prefix + max_len bytes
    pub fn row_size(&self) -> usize {
        let mut size = 0;
        for col in &self.columns {
            match col.col_type {
                ColumnType::Integer => size += 4,
                ColumnType::Text(max_len) => size += 4 + max_len,
            }
        }
        size
    }

    pub fn key_column_index(&self) -> usize {
        // First integer column is the key (like rowid), or column 0
        for (i, col) in self.columns.iter().enumerate() {
            if col.col_type == ColumnType::Integer {
                return i;
            }
        }
        0
    }
}

/// A single value in a row.
#[derive(Debug, Clone)]
pub enum Value {
    Integer(i32),
    Text(String),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Integer(n) => write!(f, "{}", n),
            Value::Text(s) => write!(f, "{}", s),
        }
    }
}

/// A row is a vector of values.
#[derive(Debug, Clone)]
pub struct Row {
    pub values: Vec<Value>,
}

impl Row {
    /// Get the key (first integer column) from this row.
    pub fn key(&self, schema: &Schema) -> u32 {
        let idx = schema.key_column_index();
        match &self.values[idx] {
            Value::Integer(n) => *n as u32,
            _ => 0,
        }
    }

    /// Serialize this row into a byte buffer according to the schema.
    pub fn serialize(&self, schema: &Schema, buf: &mut [u8]) -> Result<()> {
        let mut offset = 0;
        for (i, col) in schema.columns.iter().enumerate() {
            match col.col_type {
                ColumnType::Integer => {
                    let val = match &self.values[i] {
                        Value::Integer(n) => *n,
                        _ => {
                            return Err(SqliteError::Type(format!(
                                "Expected integer for column '{}'",
                                col.name
                            )))
                        }
                    };
                    buf[offset..offset + 4].copy_from_slice(&val.to_le_bytes());
                    offset += 4;
                }
                ColumnType::Text(max_len) => {
                    let val = match &self.values[i] {
                        Value::Text(s) => s.clone(),
                        _ => {
                            return Err(SqliteError::Type(format!(
                                "Expected text for column '{}'",
                                col.name
                            )))
                        }
                    };
                    let bytes = val.as_bytes();
                    let len = bytes.len().min(max_len);
                    buf[offset..offset + 4].copy_from_slice(&(len as u32).to_le_bytes());
                    offset += 4;
                    buf[offset..offset + len].copy_from_slice(&bytes[..len]);
                    // Zero-pad remaining
                    for b in &mut buf[offset + len..offset + max_len] {
                        *b = 0;
                    }
                    offset += max_len;
                }
            }
        }
        Ok(())
    }

    /// Deserialize a row from a byte buffer according to the schema.
    pub fn deserialize(schema: &Schema, buf: &[u8]) -> Result<Row> {
        let mut values = Vec::new();
        let mut offset = 0;
        for col in &schema.columns {
            match col.col_type {
                ColumnType::Integer => {
                    let val =
                        i32::from_le_bytes(buf[offset..offset + 4].try_into().unwrap());
                    values.push(Value::Integer(val));
                    offset += 4;
                }
                ColumnType::Text(max_len) => {
                    let len =
                        u32::from_le_bytes(buf[offset..offset + 4].try_into().unwrap())
                            as usize;
                    offset += 4;
                    let s = String::from_utf8_lossy(&buf[offset..offset + len]).to_string();
                    values.push(Value::Text(s));
                    offset += max_len;
                }
            }
        }
        Ok(Row { values })
    }
}

impl fmt::Display for Row {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parts: Vec<String> = self.values.iter().map(|v| v.to_string()).collect();
        write!(f, "({})", parts.join(", "))
    }
}
