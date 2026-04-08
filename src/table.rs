use crate::btree;
use crate::error::{Result, SqliteError};
use crate::pager::Pager;
use crate::row::{Row, Schema};

/// A table tracks its schema and the root page of its B-tree.
pub struct Table {
    pub schema: Schema,
    pub root_page: u32,
}

/// The database holds the pager and all tables.
pub struct Database {
    pub pager: Pager,
    pub tables: Vec<Table>,
}

impl Database {
    pub fn open(path: &str) -> Result<Self> {
        let pager = Pager::open(path)?;
        Ok(Database {
            pager,
            tables: Vec::new(),
        })
    }

    pub fn create_table(&mut self, schema: Schema) -> Result<()> {
        // Check for duplicate
        for t in &self.tables {
            if t.schema.table_name == schema.table_name {
                return Err(SqliteError::TableAlreadyExists(schema.table_name.clone()));
            }
        }

        // Allocate a root page for this table
        let root_page = self.pager.num_pages;
        let page = self.pager.get_page(root_page)?;
        btree::initialize_leaf_node(page);
        btree::set_is_root(page, true);

        self.tables.push(Table { schema, root_page });
        Ok(())
    }

    pub fn find_table(&self, name: &str) -> Result<usize> {
        for (i, t) in self.tables.iter().enumerate() {
            if t.schema.table_name == name {
                return Ok(i);
            }
        }
        Err(SqliteError::UnknownTable(name.to_string()))
    }

    pub fn insert(&mut self, table_idx: usize, row: Row) -> Result<()> {
        let schema = self.tables[table_idx].schema.clone();
        let key = row.key(&schema);
        let root = self.tables[table_idx].root_page;
        let new_root = btree::btree_insert(&mut self.pager, root, key, &row, &schema)?;
        self.tables[table_idx].root_page = new_root;
        Ok(())
    }

    pub fn select_all(&mut self, table_idx: usize) -> Result<Vec<Row>> {
        let schema = self.tables[table_idx].schema.clone();
        let root = self.tables[table_idx].root_page;
        btree::btree_scan(&mut self.pager, root, &schema)
    }

    pub fn select_where(
        &mut self,
        table_idx: usize,
        col_name: &str,
        value: &crate::row::Value,
    ) -> Result<Vec<Row>> {
        let schema = self.tables[table_idx].schema.clone();
        let col_idx = schema
            .columns
            .iter()
            .position(|c| c.name == col_name)
            .ok_or_else(|| SqliteError::Execute(format!("Unknown column '{}'", col_name)))?;

        let all_rows = self.select_all(table_idx)?;
        let mut result = Vec::new();
        for row in all_rows {
            let matches = match (&row.values[col_idx], value) {
                (crate::row::Value::Integer(a), crate::row::Value::Integer(b)) => a == b,
                (crate::row::Value::Text(a), crate::row::Value::Text(b)) => a == b,
                _ => false,
            };
            if matches {
                result.push(row);
            }
        }
        Ok(result)
    }

    pub fn flush(&mut self) -> Result<()> {
        self.pager.flush()
    }
}
