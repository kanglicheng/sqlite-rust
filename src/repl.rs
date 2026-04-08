use crate::btree;
use crate::executor;
use crate::parser;
use crate::table::Database;
use std::io::{self, Write};

pub fn run(db_path: &str) {
    let mut db = match Database::open(db_path) {
        Ok(db) => db,
        Err(e) => {
            eprintln!("Error opening database: {}", e);
            return;
        }
    };

    println!("sqlite-rs v0.1.0");
    println!("Enter SQL statements or meta-commands (.help, .exit, .tables, .btree <table>)");

    let stdin = io::stdin();
    let mut input = String::new();

    loop {
        print!("sqlite-rs> ");
        io::stdout().flush().unwrap();

        input.clear();
        match stdin.read_line(&mut input) {
            Ok(0) => break, // EOF
            Ok(_) => {}
            Err(e) => {
                eprintln!("Error reading input: {}", e);
                break;
            }
        }

        let trimmed = input.trim();
        if trimmed.is_empty() {
            continue;
        }

        // Meta-commands
        if trimmed.starts_with('.') {
            handle_meta_command(trimmed, &mut db);
            continue;
        }

        // SQL statement
        match parser::parse(trimmed) {
            Ok(stmt) => match executor::execute(&mut db, stmt) {
                Ok(output) => println!("{}", output),
                Err(e) => eprintln!("Error: {}", e),
            },
            Err(e) => eprintln!("Parse error: {}", e),
        }
    }
}

fn handle_meta_command(cmd: &str, db: &mut Database) {
    let parts: Vec<&str> = cmd.split_whitespace().collect();
    match parts[0] {
        ".exit" => {
            if let Err(e) = db.flush() {
                eprintln!("Error flushing: {}", e);
            }
            println!("Bye!");
            std::process::exit(0);
        }
        ".help" => {
            println!("Meta-commands:");
            println!("  .exit          Exit the REPL");
            println!("  .tables        List all tables");
            println!("  .btree <name>  Print B-tree structure for a table");
            println!("  .schema        Show schemas for all tables");
            println!("  .flush         Flush database to disk");
            println!("  .help          Show this help");
            println!();
            println!("SQL:");
            println!("  CREATE TABLE <name> (col1 INTEGER, col2 TEXT(255), ...)");
            println!("  INSERT INTO <name> VALUES (1, 'hello', ...)");
            println!("  SELECT * FROM <name> [WHERE col = value]");
        }
        ".tables" => {
            if db.tables.is_empty() {
                println!("(no tables)");
            } else {
                for t in &db.tables {
                    println!("  {}", t.schema.table_name);
                }
            }
        }
        ".btree" => {
            if parts.len() < 2 {
                eprintln!("Usage: .btree <table_name>");
                return;
            }
            let table_name = parts[1];
            match db.find_table(table_name) {
                Ok(idx) => {
                    let root = db.tables[idx].root_page;
                    let row_size = db.tables[idx].schema.row_size();
                    match btree::btree_print(&mut db.pager, root, row_size, 0) {
                        Ok(s) => print!("{}", s),
                        Err(e) => eprintln!("Error: {}", e),
                    }
                }
                Err(e) => eprintln!("Error: {}", e),
            }
        }
        ".schema" => {
            for t in &db.tables {
                print!("CREATE TABLE {} (", t.schema.table_name);
                for (i, col) in t.schema.columns.iter().enumerate() {
                    if i > 0 {
                        print!(", ");
                    }
                    match col.col_type {
                        crate::row::ColumnType::Integer => print!("{} INTEGER", col.name),
                        crate::row::ColumnType::Text(n) => print!("{} TEXT({})", col.name, n),
                    }
                }
                println!(")");
            }
        }
        ".flush" => match db.flush() {
            Ok(()) => println!("Flushed."),
            Err(e) => eprintln!("Error: {}", e),
        },
        _ => eprintln!("Unknown command: {}", parts[0]),
    }
}
