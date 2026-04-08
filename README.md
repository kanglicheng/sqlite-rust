# sqlite-rs

A SQLite-like relational database built from scratch in Rust. No external database libraries — just raw file I/O, hand-rolled B-tree indexing, a SQL parser, and a REPL.

This project is a deep-dive into how databases actually work under the hood: how data is laid out on disk as fixed-size pages, how B-trees maintain sorted order with logarithmic lookups, and how a SQL string becomes a query plan that runs against a storage engine.

```
$ cargo run
sqlite-rs v0.1.0
sqlite-rs> CREATE TABLE users (id INTEGER, name TEXT(50), age INTEGER)
Table 'users' created.
sqlite-rs> INSERT INTO users VALUES (1, 'Alice', 30)
Inserted 1 row.
sqlite-rs> INSERT INTO users VALUES (2, 'Bob', 25)
Inserted 1 row.
sqlite-rs> SELECT * FROM users WHERE age = 25
id | name | age
---------------
2 | Bob | 25
(1 row)
sqlite-rs> .btree users
leaf (size 2):
  - 1
  - 2
```

## Architecture

The system is organized into layers, each with a single responsibility. Data flows down through these layers on writes and back up on reads:

```
                    ┌───────────────┐
         SQL text   │     REPL      │   repl.rs
                    │  (front-end)  │
                    └──────┬────────┘
                           │
                    ┌──────▼────────┐
       Token stream │    Parser     │   parser.rs
                    │  (tokenizer + │
                    │   recursive   │
                    │   descent)    │
                    └──────┬────────┘
                           │
                    ┌──────▼────────┐
   Statement AST    │   Executor    │   executor.rs
                    │ (query exec)  │
                    └──────┬────────┘
                           │
                    ┌──────▼────────┐
    Row operations  │    Table      │   table.rs
                    │  (schema +    │
                    │   catalog)    │
                    └──────┬────────┘
                           │
                    ┌──────▼────────┐
    Key/value ops   │    B-Tree     │   btree.rs
                    │ (search,      │
                    │  insert,      │
                    │  split)       │
                    └──────┬────────┘
                           │
                    ┌──────▼────────┐
    Page read/write │    Pager      │   pager.rs
                    │ (disk I/O +   │
                    │  page cache)  │
                    └──────┬────────┘
                           │
                       ┌───▼───┐
                       │ .db   │
                       │ file  │
                       └───────┘
```

## How It Works

### 1. Pager — The Disk I/O Layer (`pager.rs`)

Every database is a single file divided into **4096-byte pages** — the same page size used by most operating systems and real SQLite. The pager provides two operations: read a page by number, and flush all pages to disk.

Pages are loaded lazily into an in-memory cache (up to 1024 pages). When a page is requested for the first time, the pager seeks to `page_num * 4096` in the file and reads exactly 4096 bytes. New pages beyond the end of the file are zero-initialized in memory and extend the file on flush.

```rust
// The core abstraction: the database is an array of fixed-size byte arrays
pub type Page = [u8; 4096];

pub fn get_page(&mut self, page_num: u32) -> Result<&mut Page>
pub fn flush(&mut self) -> Result<()>
```

**Why fixed-size pages?** They align with OS virtual memory pages and disk sectors, making I/O predictable. They also simplify free-space management — every allocation and deallocation is the same size.

### 2. B-Tree — The Indexing Engine (`btree.rs`)

Each table is stored as a **B-tree** where every node occupies exactly one page. There are two node types, each with a precise byte layout:

#### Leaf Node (stores actual row data)

```
Offset  Size   Field
─────────────────────────────────
0       1      node_type (0x01)
1       1      is_root flag
2       4      parent page pointer
6       4      num_cells
10      4      next_leaf (sibling pointer for sequential scans)
14      ...    cells: [key (4 bytes) | row data (row_size bytes)] ...
```

#### Interior Node (stores keys and child pointers)

```
Offset  Size   Field
─────────────────────────────────
0       1      node_type (0x02)
1       1      is_root flag
2       4      parent page pointer
6       4      num_keys
10      4      right_child page pointer
14      ...    cells: [child_page (4 bytes) | key (4 bytes)] ...
```

#### Key operations

**Search** — Binary search within each node. At an interior node, binary search finds which child pointer to follow. At a leaf, binary search finds the exact cell or insertion point. Time complexity: O(log n) page accesses, O(log m) comparisons per page.

**Insert** — Find the target leaf via search, then:
- If the leaf has room: shift cells right and insert in sorted position
- If the leaf is full: **split** — allocate a new sibling page, divide cells at the midpoint, push the median key up to the parent interior node
- If the parent interior node is also full: recursively split the interior node
- If we split the root: create a new root with the two halves as children (this is the only way the tree grows taller)

**Scan** — Leaf nodes are linked via `next_leaf` pointers, forming a chain. A full table scan descends to the leftmost leaf, then follows the chain — no need to revisit interior nodes. This is the same optimization real databases use for range queries.

```
                    ┌─────────────────────┐
                    │  Interior (root)    │
                    │  keys: [10, 20, 30] │
                    └──┬──────┬─────┬──┬──┘
                       │      │     │  │
          ┌────────────┘      │     │  └──────────────┐
          ▼                   ▼     ▼                  ▼
   ┌──────────┐      ┌──────────┐ ┌──────────┐ ┌──────────┐
   │ Leaf     │─────>│ Leaf     │>│ Leaf     │>│ Leaf     │
   │ 1..10    │ next │ 11..20   │ │ 21..30   │ │ 31..49   │
   └──────────┘      └──────────┘ └──────────┘ └──────────┘
```

### 3. Row Serialization (`row.rs`)

Rows are serialized into flat byte buffers using a fixed-width format determined by the schema:

| Column Type | On-disk Format                            |
|-------------|-------------------------------------------|
| `INTEGER`   | 4 bytes, little-endian `i32`              |
| `TEXT(n)`   | 4-byte length prefix + `n` bytes (zero-padded) |

Fixed-width rows mean we can calculate exact cell offsets with arithmetic — no scanning required. The tradeoff is wasted space for short strings, which real SQLite solves with variable-length records and overflow pages.

### 4. SQL Parser (`parser.rs`)

A two-stage pipeline:

**Tokenizer** — Scans the input character by character, producing tokens: keywords (`SELECT`, `CREATE`, ...), identifiers, numbers, string literals, and punctuation. Keywords are case-insensitive (uppercased during tokenization).

**Recursive descent parser** — Consumes the token stream and builds a `Statement` AST. Each SQL form has its own parse function:

```rust
pub enum Statement {
    CreateTable { table_name: String, columns: Vec<ColumnDef> },
    Insert      { table_name: String, values: Vec<Value> },
    Select      { table_name: String, where_clause: Option<WhereClause> },
    Delete      { table_name: String, where_clause: Option<WhereClause> },
}
```

The parser handles column type declarations with optional length parameters (`TEXT(50)` vs plain `TEXT`), and WHERE clauses with equality predicates.

### 5. Executor (`executor.rs`)

Maps each `Statement` variant to operations on the table/B-tree layer:

- `CreateTable` — Validates no duplicate name, allocates a root page, initializes an empty leaf node
- `Insert` — Validates column count, serializes the row, calls `btree_insert`
- `Select` — Calls `btree_scan` (full table) or `select_where` (filters post-scan), formats results with column headers

### 6. REPL (`repl.rs`)

A read-eval-print loop with two input modes:

- **SQL statements** — Parsed and executed through the pipeline above
- **Meta-commands** (prefixed with `.`) — Direct introspection of database internals:
  - `.btree <table>` — Print the B-tree structure showing interior/leaf nodes and keys
  - `.tables` — List all tables
  - `.schema` — Show CREATE TABLE statements for all tables
  - `.flush` — Force write all cached pages to disk

## What I Learned

**Databases are just byte manipulation with discipline.** The entire storage engine is reading and writing `u32` values at calculated offsets within `[u8; 4096]` arrays. The complexity comes from maintaining invariants (sorted order, balanced tree, parent pointers) across these operations.

**B-tree splits are the critical operation.** Insert is simple when there's room. The hard part is the cascading split: a full leaf splits in two, which pushes a key up to the parent, which might itself be full and need to split, potentially all the way up to creating a new root. Getting the parent pointers, sibling pointers, and key redistribution right across multiple pages is where most of the subtlety lives.

**Rust's borrow checker shapes the design.** You can't hold a `&mut Page` reference and simultaneously call a function that needs `&mut Pager` (since the pager owns the page). This forced a pattern of reading all needed data from a page into local variables before making any recursive or mutating calls — which is actually a good discipline for page-oriented code, since pages can be evicted from cache in more sophisticated implementations.

**Fixed-size pages simplify everything.** With a fixed page size, allocation is just incrementing a counter. Free-space management is trivial. Offset calculations are pure arithmetic. The tradeoff is internal fragmentation (a half-full leaf wastes ~2KB), but the simplicity is worth it for understanding the fundamentals.

## Supported SQL

```sql
-- Create a table with typed columns
CREATE TABLE users (id INTEGER, name TEXT(50), email TEXT(100), age INTEGER)

-- Insert rows (values must match column count and types)
INSERT INTO users VALUES (1, 'Alice', 'alice@example.com', 30)

-- Select all rows
SELECT * FROM users

-- Select with equality filter
SELECT * FROM users WHERE name = 'Alice'
```

## Meta-Commands

| Command           | Description                              |
|-------------------|------------------------------------------|
| `.help`           | Show available commands                  |
| `.tables`         | List all tables                          |
| `.schema`         | Show table schemas                       |
| `.btree <table>`  | Visualize B-tree structure               |
| `.flush`          | Write cached pages to disk               |
| `.exit`           | Flush and exit                           |

## Project Structure

```
src/
  main.rs       Entry point — parses CLI args, launches REPL
  error.rs      Error types (I/O, parse, duplicate key, type mismatch, ...)
  pager.rs      Fixed-size page I/O with in-memory cache
  btree.rs      B-tree node layout, search, insert, split, scan
  row.rs        Column types, schema, row serialization/deserialization
  table.rs      Table catalog, maps high-level ops to B-tree calls
  parser.rs     SQL tokenizer + recursive descent parser
  executor.rs   Executes parsed statements against the storage engine
  repl.rs       Interactive CLI with meta-commands
```

## Building and Running

```bash
cargo build --release
./target/release/sqlite-rs mydb.db
```

Or directly:

```bash
cargo run -- mydb.db
```

If no path is given, it defaults to `test.db` in the current directory.

## Limitations and Future Work

This is a learning project — it implements the core mechanics but omits features a production database needs:

- **No persistence of schema** — Table definitions live in memory and are lost on restart. A real implementation would store schemas in a system table (like SQLite's `sqlite_master`).
- **No DELETE or UPDATE** — B-tree deletion (with node merging/rebalancing) is significantly more complex than insertion and is not yet implemented.
- **No transactions or crash recovery** — There's no write-ahead log (WAL). A crash during `flush()` could corrupt the file.
- **No query optimization** — WHERE clauses do a full scan and filter. A real database would use the B-tree index for key lookups.
- **No variable-length rows** — TEXT columns are padded to their declared max length, wasting space for short values.
- **Single-user only** — No concurrency control, locking, or MVCC.

Each of these would be a substantial extension that teaches another fundamental concept in database engineering.

## References

- [SQLite Database File Format](https://www.sqlite.org/fileformat2.html) — The real specification this project draws from
- [Let's Build a Simple Database](https://cstack.github.io/db_tutorial/) — Step-by-step C tutorial that inspired the page/B-tree architecture
- [Database Internals](https://www.databass.dev/) by Alex Petrov — Comprehensive reference on storage engines and B-tree variants
