use crate::error::{Result, SqliteError};
use crate::parser::{Statement, WhereClause};
use crate::row::{Row, Schema};
use crate::table::Database;

/// Execute a parsed SQL statement against the database.
pub fn execute(db: &mut Database, stmt: Statement) -> Result<String> {
    match stmt {
        Statement::CreateTable {
            table_name,
            columns,
        } => {
            let schema = Schema {
                table_name: table_name.clone(),
                columns,
            };
            db.create_table(schema)?;
            Ok(format!("Table '{}' created.", table_name))
        }

        Statement::Insert { table_name, values } => {
            let table_idx = db.find_table(&table_name)?;
            let expected = db.tables[table_idx].schema.columns.len();
            if values.len() != expected {
                return Err(SqliteError::ColumnCountMismatch {
                    expected,
                    got: values.len(),
                });
            }
            let row = Row { values };
            db.insert(table_idx, row)?;
            Ok("Inserted 1 row.".to_string())
        }

        Statement::Select {
            table_name,
            where_clause,
        } => {
            let table_idx = db.find_table(&table_name)?;
            let rows = match where_clause {
                Some(WhereClause { column, value }) => {
                    db.select_where(table_idx, &column, &value)?
                }
                None => db.select_all(table_idx)?,
            };

            if rows.is_empty() {
                return Ok("(0 rows)".to_string());
            }

            let schema = &db.tables[table_idx].schema;
            let mut output = String::new();

            // Header
            let headers: Vec<&str> = schema.columns.iter().map(|c| c.name.as_str()).collect();
            output.push_str(&headers.join(" | "));
            output.push('\n');
            output.push_str(&"-".repeat(output.len() - 1));
            output.push('\n');

            // Rows
            for row in &rows {
                let vals: Vec<String> = row.values.iter().map(|v| v.to_string()).collect();
                output.push_str(&vals.join(" | "));
                output.push('\n');
            }

            output.push_str(&format!("({} row{})", rows.len(), if rows.len() == 1 { "" } else { "s" }));
            Ok(output)
        }

        Statement::Delete {
            table_name,
            where_clause: _,
        } => {
            // For now, DELETE is not fully implemented (would need B-tree delete)
            Err(SqliteError::Execute(format!(
                "DELETE from '{}' not yet implemented",
                table_name
            )))
        }
    }
}
