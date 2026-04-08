use thiserror::Error;

#[derive(Error, Debug)]
pub enum SqliteError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Table '{0}' already exists")]
    TableAlreadyExists(String),

    #[error("Unknown table '{0}'")]
    UnknownTable(String),

    #[error("Duplicate key: {0}")]
    DuplicateKey(u32),

    #[error("B-tree is full")]
    BTreeFull,

    #[error("Parse error: {0}")]
    Parse(String),

    #[error("Execute error: {0}")]
    Execute(String),

    #[error("Type error: {0}")]
    Type(String),

    #[error("Column count mismatch: expected {expected}, got {got}")]
    ColumnCountMismatch { expected: usize, got: usize },
}

pub type Result<T> = std::result::Result<T, SqliteError>;
