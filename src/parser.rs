use crate::error::{Result, SqliteError};
use crate::row::{ColumnDef, ColumnType, Value};

/// Parsed SQL statements.
#[derive(Debug)]
pub enum Statement {
    CreateTable {
        table_name: String,
        columns: Vec<ColumnDef>,
    },
    Insert {
        table_name: String,
        values: Vec<Value>,
    },
    Select {
        table_name: String,
        where_clause: Option<WhereClause>,
    },
    Delete {
        table_name: String,
        where_clause: Option<WhereClause>,
    },
}

#[derive(Debug)]
pub struct WhereClause {
    pub column: String,
    pub value: Value,
}

// ─── Tokenizer ───────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Keyword(String),  // uppercased
    Ident(String),    // original case
    Star,
    Number(i32),
    StringLit(String),
    LParen,
    RParen,
    Comma,
    Equals,
    Semi,
}

fn tokenize(input: &str) -> Result<Vec<Token>> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        match chars[i] {
            ' ' | '\t' | '\n' | '\r' => i += 1,
            '(' => { tokens.push(Token::LParen); i += 1; }
            ')' => { tokens.push(Token::RParen); i += 1; }
            ',' => { tokens.push(Token::Comma); i += 1; }
            '=' => { tokens.push(Token::Equals); i += 1; }
            ';' => { tokens.push(Token::Semi); i += 1; }
            '*' => { tokens.push(Token::Star); i += 1; }
            '\'' => {
                i += 1;
                let start = i;
                while i < chars.len() && chars[i] != '\'' {
                    i += 1;
                }
                let s: String = chars[start..i].iter().collect();
                tokens.push(Token::StringLit(s));
                if i < chars.len() { i += 1; } // skip closing quote
            }
            c if c.is_ascii_digit() || (c == '-' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit()) => {
                let start = i;
                if c == '-' { i += 1; }
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                let s: String = chars[start..i].iter().collect();
                let n: i32 = s.parse().map_err(|_| SqliteError::Parse(format!("Invalid number: {}", s)))?;
                tokens.push(Token::Number(n));
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let s: String = chars[start..i].iter().collect();
                let upper = s.to_uppercase();
                match upper.as_str() {
                    "CREATE" | "TABLE" | "INSERT" | "INTO" | "VALUES" | "SELECT"
                    | "FROM" | "WHERE" | "DELETE" | "INTEGER" | "TEXT" | "INT" => {
                        tokens.push(Token::Keyword(upper));
                    }
                    _ => tokens.push(Token::Ident(s)),
                }
            }
            c => return Err(SqliteError::Parse(format!("Unexpected character: '{}'", c))),
        }
    }

    Ok(tokens)
}

// ─── Parser ──────────────────────────────────────────────────────────

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Parser { tokens, pos: 0 }
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn advance(&mut self) -> Option<Token> {
        let tok = self.tokens.get(self.pos).cloned();
        self.pos += 1;
        tok
    }

    fn expect_keyword(&mut self, kw: &str) -> Result<()> {
        match self.advance() {
            Some(Token::Keyword(k)) if k == kw => Ok(()),
            other => Err(SqliteError::Parse(format!("Expected '{}', got {:?}", kw, other))),
        }
    }

    fn expect_ident(&mut self) -> Result<String> {
        match self.advance() {
            Some(Token::Ident(s)) => Ok(s),
            // Allow keywords used as identifiers (e.g. table named "table")
            Some(Token::Keyword(s)) => Ok(s.to_lowercase()),
            other => Err(SqliteError::Parse(format!("Expected identifier, got {:?}", other))),
        }
    }

    fn expect(&mut self, expected: Token) -> Result<()> {
        let tok = self.advance();
        if tok.as_ref() == Some(&expected) {
            Ok(())
        } else {
            Err(SqliteError::Parse(format!(
                "Expected {:?}, got {:?}",
                expected, tok
            )))
        }
    }

    fn parse_statement(&mut self) -> Result<Statement> {
        match self.peek() {
            Some(Token::Keyword(k)) => match k.as_str() {
                "CREATE" => self.parse_create_table(),
                "INSERT" => self.parse_insert(),
                "SELECT" => self.parse_select(),
                "DELETE" => self.parse_delete(),
                _ => Err(SqliteError::Parse(format!("Unexpected keyword: {}", k))),
            },
            other => Err(SqliteError::Parse(format!(
                "Expected statement, got {:?}",
                other
            ))),
        }
    }

    fn parse_create_table(&mut self) -> Result<Statement> {
        self.expect_keyword("CREATE")?;
        self.expect_keyword("TABLE")?;
        let table_name = self.expect_ident()?;
        self.expect(Token::LParen)?;

        let mut columns = Vec::new();
        loop {
            let col_name = self.expect_ident()?;
            let col_type = self.parse_column_type()?;
            columns.push(ColumnDef {
                name: col_name,
                col_type,
            });
            if self.peek() == Some(&Token::Comma) {
                self.advance();
            } else {
                break;
            }
        }

        self.expect(Token::RParen)?;
        Ok(Statement::CreateTable {
            table_name,
            columns,
        })
    }

    fn parse_column_type(&mut self) -> Result<ColumnType> {
        match self.advance() {
            Some(Token::Keyword(k)) => match k.as_str() {
                "INTEGER" | "INT" => Ok(ColumnType::Integer),
                "TEXT" => {
                    // Optional max length: TEXT(255)
                    if self.peek() == Some(&Token::LParen) {
                        self.advance(); // (
                        match self.advance() {
                            Some(Token::Number(n)) => {
                                self.expect(Token::RParen)?;
                                Ok(ColumnType::Text(n as usize))
                            }
                            other => Err(SqliteError::Parse(format!(
                                "Expected number for TEXT length, got {:?}",
                                other
                            ))),
                        }
                    } else {
                        Ok(ColumnType::Text(255)) // default max length
                    }
                }
                _ => Err(SqliteError::Parse(format!("Unknown type: {}", k))),
            },
            other => Err(SqliteError::Parse(format!(
                "Expected type, got {:?}",
                other
            ))),
        }
    }

    fn parse_insert(&mut self) -> Result<Statement> {
        self.expect_keyword("INSERT")?;
        self.expect_keyword("INTO")?;
        let table_name = self.expect_ident()?;
        self.expect_keyword("VALUES")?;
        self.expect(Token::LParen)?;

        let mut values = Vec::new();
        loop {
            match self.advance() {
                Some(Token::Number(n)) => values.push(Value::Integer(n)),
                Some(Token::StringLit(s)) => values.push(Value::Text(s)),
                other => {
                    return Err(SqliteError::Parse(format!(
                        "Expected value, got {:?}",
                        other
                    )))
                }
            }
            if self.peek() == Some(&Token::Comma) {
                self.advance();
            } else {
                break;
            }
        }

        self.expect(Token::RParen)?;
        Ok(Statement::Insert { table_name, values })
    }

    fn parse_select(&mut self) -> Result<Statement> {
        self.expect_keyword("SELECT")?;
        // Skip column list — we always select *
        // Accept * or column names until FROM
        loop {
            match self.peek() {
                Some(Token::Keyword(k)) if k == "FROM" => break,
                None => return Err(SqliteError::Parse("Expected FROM".into())),
                _ => { self.advance(); }
            }
        }
        self.expect_keyword("FROM")?;
        let table_name = self.expect_ident()?;

        let where_clause = if self.peek() == Some(&Token::Keyword("WHERE".into())) {
            self.advance();
            Some(self.parse_where()?)
        } else {
            None
        };

        Ok(Statement::Select {
            table_name,
            where_clause,
        })
    }

    fn parse_delete(&mut self) -> Result<Statement> {
        self.expect_keyword("DELETE")?;
        self.expect_keyword("FROM")?;
        let table_name = self.expect_ident()?;

        let where_clause = if self.peek() == Some(&Token::Keyword("WHERE".into())) {
            self.advance();
            Some(self.parse_where()?)
        } else {
            None
        };

        Ok(Statement::Delete {
            table_name,
            where_clause,
        })
    }

    fn parse_where(&mut self) -> Result<WhereClause> {
        let column = self.expect_ident()?;
        self.expect(Token::Equals)?;
        let value = match self.advance() {
            Some(Token::Number(n)) => Value::Integer(n),
            Some(Token::StringLit(s)) => Value::Text(s),
            other => {
                return Err(SqliteError::Parse(format!(
                    "Expected value in WHERE, got {:?}",
                    other
                )))
            }
        };
        Ok(WhereClause { column, value })
    }
}

/// Parse a SQL string into a Statement.
pub fn parse(input: &str) -> Result<Statement> {
    let tokens = tokenize(input)?;
    if tokens.is_empty() {
        return Err(SqliteError::Parse("Empty input".into()));
    }
    let mut parser = Parser::new(tokens);
    parser.parse_statement()
}
