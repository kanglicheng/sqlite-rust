mod btree;
mod error;
mod executor;
mod pager;
mod parser;
mod repl;
mod row;
mod table;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let db_path = args.get(1).map(|s| s.as_str()).unwrap_or("test.db");
    repl::run(db_path);
}
