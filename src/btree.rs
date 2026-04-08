use crate::error::{Result, SqliteError};
use crate::pager::{Pager, PAGE_SIZE};
use crate::row::{Row, Schema};

// ─── Node layout constants ───────────────────────────────────────────
//
// Every page starts with a 1-byte node type tag:
//   0x01 = leaf node
//   0x02 = interior node
//
// ── Leaf Node Layout ─────────────────────────────────────────────────
// Offset  Size   Field
// 0       1      node_type (0x01)
// 1       1      is_root (0/1)
// 2       4      parent_page
// 6       4      num_cells
// 10      4      next_leaf (page number of right sibling, 0 = none)
// 14      ...    cells: [key: u32 (4 bytes), value: row_size bytes] * num_cells
//
// ── Interior Node Layout ─────────────────────────────────────────────
// Offset  Size   Field
// 0       1      node_type (0x02)
// 1       1      is_root (0/1)
// 2       4      parent_page
// 6       4      num_keys
// 10      4      right_child (page number)
// 14      ...    cells: [child_page: u32 (4 bytes), key: u32 (4 bytes)] * num_keys

const NODE_TYPE_OFFSET: usize = 0;
const IS_ROOT_OFFSET: usize = 1;
const PARENT_OFFSET: usize = 2;

const LEAF_TYPE: u8 = 0x01;
const INTERIOR_TYPE: u8 = 0x02;

// Leaf header
const LEAF_NUM_CELLS_OFFSET: usize = 6;
const LEAF_NEXT_LEAF_OFFSET: usize = 10;
const LEAF_HEADER_SIZE: usize = 14;

// Interior header
const INTERIOR_NUM_KEYS_OFFSET: usize = 6;
const INTERIOR_RIGHT_CHILD_OFFSET: usize = 10;
const INTERIOR_HEADER_SIZE: usize = 14;
const INTERIOR_CELL_SIZE: usize = 8; // child_page(4) + key(4)

// ─── Helper read/write ───────────────────────────────────────────────

fn read_u32(page: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(page[offset..offset + 4].try_into().unwrap())
}

fn write_u32(page: &mut [u8], offset: usize, val: u32) {
    page[offset..offset + 4].copy_from_slice(&val.to_le_bytes());
}

// ─── Node accessors ──────────────────────────────────────────────────

pub fn get_node_type(page: &[u8]) -> u8 {
    page[NODE_TYPE_OFFSET]
}

pub fn set_node_type(page: &mut [u8], node_type: u8) {
    page[NODE_TYPE_OFFSET] = node_type;
}

pub fn is_root(page: &[u8]) -> bool {
    page[IS_ROOT_OFFSET] != 0
}

pub fn set_is_root(page: &mut [u8], val: bool) {
    page[IS_ROOT_OFFSET] = if val { 1 } else { 0 };
}

pub fn get_parent(page: &[u8]) -> u32 {
    read_u32(page, PARENT_OFFSET)
}

pub fn set_parent(page: &mut [u8], parent: u32) {
    write_u32(page, PARENT_OFFSET, parent);
}

// ── Leaf node accessors ──────────────────────────────────────────────

pub fn leaf_num_cells(page: &[u8]) -> u32 {
    read_u32(page, LEAF_NUM_CELLS_OFFSET)
}

pub fn set_leaf_num_cells(page: &mut [u8], n: u32) {
    write_u32(page, LEAF_NUM_CELLS_OFFSET, n);
}

pub fn leaf_next_leaf(page: &[u8]) -> u32 {
    read_u32(page, LEAF_NEXT_LEAF_OFFSET)
}

pub fn set_leaf_next_leaf(page: &mut [u8], page_num: u32) {
    write_u32(page, LEAF_NEXT_LEAF_OFFSET, page_num);
}

fn leaf_cell_size(row_size: usize) -> usize {
    4 + row_size // key(4) + row bytes
}

fn leaf_cell_offset(cell_num: u32, row_size: usize) -> usize {
    LEAF_HEADER_SIZE + cell_num as usize * leaf_cell_size(row_size)
}

pub fn leaf_max_cells(row_size: usize) -> u32 {
    ((PAGE_SIZE - LEAF_HEADER_SIZE) / leaf_cell_size(row_size)) as u32
}

pub fn leaf_cell_key(page: &[u8], cell_num: u32, row_size: usize) -> u32 {
    let offset = leaf_cell_offset(cell_num, row_size);
    read_u32(page, offset)
}

pub fn leaf_cell_value(page: &[u8], cell_num: u32, row_size: usize) -> &[u8] {
    let offset = leaf_cell_offset(cell_num, row_size) + 4;
    &page[offset..offset + row_size]
}

// ── Interior node accessors ──────────────────────────────────────────

pub fn interior_num_keys(page: &[u8]) -> u32 {
    read_u32(page, INTERIOR_NUM_KEYS_OFFSET)
}

pub fn set_interior_num_keys(page: &mut [u8], n: u32) {
    write_u32(page, INTERIOR_NUM_KEYS_OFFSET, n);
}

pub fn interior_right_child(page: &[u8]) -> u32 {
    read_u32(page, INTERIOR_RIGHT_CHILD_OFFSET)
}

pub fn set_interior_right_child(page: &mut [u8], child: u32) {
    write_u32(page, INTERIOR_RIGHT_CHILD_OFFSET, child);
}

fn interior_cell_offset(cell_num: u32) -> usize {
    INTERIOR_HEADER_SIZE + cell_num as usize * INTERIOR_CELL_SIZE
}

pub fn interior_child(page: &[u8], cell_num: u32) -> u32 {
    read_u32(page, interior_cell_offset(cell_num))
}

pub fn interior_key(page: &[u8], cell_num: u32) -> u32 {
    read_u32(page, interior_cell_offset(cell_num) + 4)
}

pub fn set_interior_cell(page: &mut [u8], cell_num: u32, child: u32, key: u32) {
    let offset = interior_cell_offset(cell_num);
    write_u32(page, offset, child);
    write_u32(page, offset + 4, key);
}

pub fn interior_max_keys() -> u32 {
    ((PAGE_SIZE - INTERIOR_HEADER_SIZE) / INTERIOR_CELL_SIZE) as u32
}

// ─── Initialize nodes ────────────────────────────────────────────────

pub fn initialize_leaf_node(page: &mut [u8]) {
    set_node_type(page, LEAF_TYPE);
    set_is_root(page, false);
    set_parent(page, 0);
    set_leaf_num_cells(page, 0);
    set_leaf_next_leaf(page, 0);
}

pub fn initialize_interior_node(page: &mut [u8]) {
    set_node_type(page, INTERIOR_TYPE);
    set_is_root(page, false);
    set_parent(page, 0);
    set_interior_num_keys(page, 0);
    set_interior_right_child(page, 0);
}

// ─── B-tree search ───────────────────────────────────────────────────

/// Find the leaf page and cell index where the given key belongs.
/// Returns (page_num, cell_index).
pub fn btree_find(pager: &mut Pager, root_page: u32, key: u32, row_size: usize) -> Result<(u32, u32)> {
    let page = pager.get_page(root_page)?;
    let node_type = get_node_type(page);

    if node_type == LEAF_TYPE {
        // Binary search within leaf
        let num_cells = leaf_num_cells(page);
        let mut lo: u32 = 0;
        let mut hi: u32 = num_cells;
        while lo < hi {
            let mid = (lo + hi) / 2;
            let mid_key = leaf_cell_key(page, mid, row_size);
            if key <= mid_key {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        Ok((root_page, lo))
    } else {
        // Interior node: find which child to descend into
        let num_keys = interior_num_keys(page);
        let mut lo: u32 = 0;
        let mut hi: u32 = num_keys;
        while lo < hi {
            let mid = (lo + hi) / 2;
            let mid_key = interior_key(page, mid);
            if key <= mid_key {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }

        let child_page = if lo >= num_keys {
            interior_right_child(page)
        } else {
            interior_child(page, lo)
        };

        btree_find(pager, child_page, key, row_size)
    }
}

// ─── B-tree insert ───────────────────────────────────────────────────

/// Insert a row into the B-tree rooted at `root_page`.
/// Returns the (possibly new) root page number.
pub fn btree_insert(
    pager: &mut Pager,
    root_page: u32,
    key: u32,
    row: &Row,
    schema: &Schema,
) -> Result<u32> {
    let row_size = schema.row_size();
    let (leaf_page_num, cell_num) = btree_find(pager, root_page, key, row_size)?;

    // Check for duplicate key
    let page = pager.get_page(leaf_page_num)?;
    let num_cells = leaf_num_cells(page);
    if cell_num < num_cells && leaf_cell_key(page, cell_num, row_size) == key {
        return Err(SqliteError::DuplicateKey(key));
    }

    let max_cells = leaf_max_cells(row_size);

    if num_cells < max_cells {
        // Room in this leaf: insert directly
        leaf_insert(pager, leaf_page_num, cell_num, key, row, schema)?;
        Ok(root_page)
    } else {
        // Leaf is full: split
        leaf_split_and_insert(pager, leaf_page_num, cell_num, key, row, schema, root_page)
    }
}

/// Insert into a leaf node that has space.
fn leaf_insert(
    pager: &mut Pager,
    page_num: u32,
    cell_num: u32,
    key: u32,
    row: &Row,
    schema: &Schema,
) -> Result<()> {
    let row_size = schema.row_size();
    let cell_size = leaf_cell_size(row_size);
    let page = pager.get_page(page_num)?;
    let num_cells = leaf_num_cells(page);

    // Shift cells to the right to make room
    if cell_num < num_cells {
        let src_start = leaf_cell_offset(cell_num, row_size);
        let src_end = leaf_cell_offset(num_cells, row_size);
        // Copy right to left (backwards to avoid overlap issues)
        page.copy_within(src_start..src_end, src_start + cell_size);
    }

    // Write the new cell
    let offset = leaf_cell_offset(cell_num, row_size);
    write_u32(page, offset, key);
    row.serialize(schema, &mut page[offset + 4..offset + 4 + row_size])?;

    set_leaf_num_cells(page, num_cells + 1);
    Ok(())
}

/// Split a full leaf and insert. Returns the new root page if the root changed.
fn leaf_split_and_insert(
    pager: &mut Pager,
    old_page_num: u32,
    cell_num: u32,
    key: u32,
    row: &Row,
    schema: &Schema,
    current_root: u32,
) -> Result<u32> {
    let row_size = schema.row_size();
    let cell_size = leaf_cell_size(row_size);
    let max_cells = leaf_max_cells(row_size);
    let left_count = (max_cells + 1) / 2;
    let right_count = (max_cells + 1) - left_count;

    // Allocate new page for the right sibling
    let new_page_num = pager.num_pages;

    // Collect all cells + the new one into a temporary buffer
    let total = max_cells + 1;
    let mut temp = vec![0u8; total as usize * cell_size];

    // Read old page data
    let old_page = pager.get_page(old_page_num)?;
    let old_was_root = is_root(old_page);
    let old_parent = get_parent(old_page);
    let old_next_leaf = leaf_next_leaf(old_page);

    for i in 0..max_cells {
        let dest_i = if i >= cell_num { i + 1 } else { i };
        let src_offset = leaf_cell_offset(i, row_size);
        let dst_offset = dest_i as usize * cell_size;
        temp[dst_offset..dst_offset + cell_size]
            .copy_from_slice(&old_page[src_offset..src_offset + cell_size]);
    }

    // Write the new cell into temp
    {
        let dst_offset = cell_num as usize * cell_size;
        write_u32(&mut temp, dst_offset, key);
        row.serialize(schema, &mut temp[dst_offset + 4..dst_offset + 4 + row_size])?;
    }

    // Write left cells back into old page
    {
        let page = pager.get_page(old_page_num)?;
        initialize_leaf_node(page);
        set_leaf_num_cells(page, left_count);
        set_leaf_next_leaf(page, new_page_num);
        for i in 0..left_count {
            let src_offset = i as usize * cell_size;
            let dst_offset = leaf_cell_offset(i, row_size);
            page[dst_offset..dst_offset + cell_size]
                .copy_from_slice(&temp[src_offset..src_offset + cell_size]);
        }
    }

    // Write right cells into new page
    {
        let new_page = pager.get_page(new_page_num)?;
        initialize_leaf_node(new_page);
        set_leaf_num_cells(new_page, right_count);
        set_leaf_next_leaf(new_page, old_next_leaf);
        for i in 0..right_count {
            let src_offset = (left_count + i) as usize * cell_size;
            let dst_offset = leaf_cell_offset(i, row_size);
            new_page[dst_offset..dst_offset + cell_size]
                .copy_from_slice(&temp[src_offset..src_offset + cell_size]);
        }
    }

    // The max key of the left child
    let left_max_key = {
        let page = pager.get_page(old_page_num)?;
        leaf_cell_key(page, left_count - 1, row_size)
    };

    if old_was_root {
        // Create a new root interior node
        let new_root_page = pager.num_pages;
        let root = pager.get_page(new_root_page)?;
        initialize_interior_node(root);
        set_is_root(root, true);
        set_interior_num_keys(root, 1);
        set_interior_cell(root, 0, old_page_num, left_max_key);
        set_interior_right_child(root, new_page_num);

        // Update children's parent pointers
        let rp = new_root_page;
        let page = pager.get_page(old_page_num)?;
        set_is_root(page, false);
        set_parent(page, rp);

        let page = pager.get_page(new_page_num)?;
        set_parent(page, rp);

        Ok(new_root_page)
    } else {
        // Insert into parent interior node
        let page = pager.get_page(old_page_num)?;
        set_parent(page, old_parent);

        let page = pager.get_page(new_page_num)?;
        set_parent(page, old_parent);

        interior_insert(pager, old_parent, old_page_num, left_max_key, new_page_num, current_root)
    }
}

/// Insert a new child pointer into an interior node after a split below.
fn interior_insert(
    pager: &mut Pager,
    interior_page_num: u32,
    left_child: u32,
    key: u32,
    right_child: u32,
    current_root: u32,
) -> Result<u32> {
    let page = pager.get_page(interior_page_num)?;
    let num_keys = interior_num_keys(page);
    let max_keys = interior_max_keys();

    if num_keys < max_keys {
        // Find position for the new key
        let mut pos = num_keys;
        for i in 0..num_keys {
            if key <= interior_key(page, i) {
                pos = i;
                break;
            }
        }

        // Shift cells right
        let old_right = interior_right_child(page);
        for i in (pos..num_keys).rev() {
            let child = if i == num_keys - 1 {
                old_right
            } else {
                interior_child(page, i + 1)
            };
            let k = interior_key(page, i);
            set_interior_cell(page, i + 1, child, k);
        }

        // If we're inserting at the very end, the new right_child replaces
        if pos == num_keys {
            set_interior_cell(page, pos, left_child, key);
            set_interior_right_child(page, right_child);
        } else {
            // Shift the old cell at pos right (already done above)
            // But we need to fix: the old right child was shifted to cell[num_keys]
            // and we need a new right child
            set_interior_right_child(page, old_right);
            // Actually, let me redo this more carefully:
            // After shift, cell[pos] is free.
            set_interior_cell(page, pos, left_child, key);
            // The child at pos+1 should point to right_child...
            // Actually the right child of the key at pos IS right_child
            // but in our cell layout, cell[i].child is the LEFT child of cell[i].key
            // and the right child of cell[i].key is cell[i+1].child (or right_child if last)
            // So we need to update cell[pos+1].child = right_child
            if pos + 1 <= num_keys {
                // cell[pos+1] exists after the shift
                let k_next = interior_key(page, pos + 1);
                set_interior_cell(page, pos + 1, right_child, k_next);
            } else {
                set_interior_right_child(page, right_child);
            }
        }

        set_interior_num_keys(page, num_keys + 1);
        Ok(current_root)
    } else {
        // Interior node is full — split it (simplified: create new root)
        interior_split_and_insert(pager, interior_page_num, left_child, key, right_child, current_root)
    }
}

/// Split a full interior node and push the median key up.
fn interior_split_and_insert(
    pager: &mut Pager,
    old_page_num: u32,
    left_child: u32,
    new_key: u32,
    right_child: u32,
    current_root: u32,
) -> Result<u32> {
    let page = pager.get_page(old_page_num)?;
    let num_keys = interior_num_keys(page);
    let old_was_root = is_root(page);
    let old_parent = get_parent(page);
    let old_right = interior_right_child(page);

    // Collect all keys and children
    let total_keys = num_keys + 1;
    let mut keys = Vec::with_capacity(total_keys as usize);
    let mut children = Vec::with_capacity(total_keys as usize + 1);

    // Find insertion position
    let mut pos = num_keys;
    for i in 0..num_keys {
        if new_key <= interior_key(page, i) {
            pos = i;
            break;
        }
    }

    for i in 0..num_keys {
        if i == pos {
            children.push(left_child);
            keys.push(new_key);
        }
        children.push(interior_child(page, i));
        keys.push(interior_key(page, i));
    }
    if pos == num_keys {
        children.push(left_child);
        keys.push(new_key);
    }
    children.push(old_right);
    if pos < num_keys {
        // right_child should replace the child after the inserted key
        children[pos as usize + 1] = right_child;
    } else {
        children.push(right_child);
    }

    // Fix: we have total_keys keys and total_keys+1 children (hopefully)
    // Median splits
    let median = total_keys / 2;
    let median_key = keys[median as usize];

    // Left gets keys[0..median], children[0..=median]
    // Right gets keys[median+1..], children[median+1..]

    let new_right_page_num = pager.num_pages;

    // Rewrite old page as left
    {
        let page = pager.get_page(old_page_num)?;
        initialize_interior_node(page);
        let left_keys = median;
        set_interior_num_keys(page, left_keys);
        for i in 0..left_keys {
            set_interior_cell(page, i, children[i as usize], keys[i as usize]);
        }
        set_interior_right_child(page, children[median as usize]);
    }

    // Write new right page
    {
        let page = pager.get_page(new_right_page_num)?;
        initialize_interior_node(page);
        let right_start = (median + 1) as usize;
        let right_keys = total_keys as usize - right_start;
        set_interior_num_keys(page, right_keys as u32);
        for i in 0..right_keys {
            set_interior_cell(
                page,
                i as u32,
                children[right_start + i],
                keys[right_start + i],
            );
        }
        set_interior_right_child(page, *children.last().unwrap_or(&0));
    }

    // Update children's parent pointers for the new right page
    {
        let page = pager.get_page(new_right_page_num)?;
        let nk = interior_num_keys(page);
        let mut child_pages = Vec::new();
        for i in 0..nk {
            child_pages.push(interior_child(page, i));
        }
        child_pages.push(interior_right_child(page));

        for cp in child_pages {
            let child_page = pager.get_page(cp)?;
            set_parent(child_page, new_right_page_num);
        }
    }

    if old_was_root {
        let new_root = pager.num_pages;
        let root = pager.get_page(new_root)?;
        initialize_interior_node(root);
        set_is_root(root, true);
        set_interior_num_keys(root, 1);
        set_interior_cell(root, 0, old_page_num, median_key);
        set_interior_right_child(root, new_right_page_num);

        let nr = new_root;
        let page = pager.get_page(old_page_num)?;
        set_is_root(page, false);
        set_parent(page, nr);
        let page = pager.get_page(new_right_page_num)?;
        set_parent(page, nr);

        Ok(new_root)
    } else {
        let page = pager.get_page(old_page_num)?;
        set_parent(page, old_parent);
        let page = pager.get_page(new_right_page_num)?;
        set_parent(page, old_parent);

        interior_insert(pager, old_parent, old_page_num, median_key, new_right_page_num, current_root)
    }
}

// ─── B-tree scan ─────────────────────────────────────────────────────

/// Scan all rows in the B-tree by traversing leaf nodes left-to-right.
pub fn btree_scan(pager: &mut Pager, root_page: u32, schema: &Schema) -> Result<Vec<Row>> {
    let row_size = schema.row_size();
    let mut rows = Vec::new();

    // Find the leftmost leaf
    let mut page_num = root_page;
    loop {
        let page = pager.get_page(page_num)?;
        if get_node_type(page) == LEAF_TYPE {
            break;
        }
        // Go to leftmost child
        page_num = if interior_num_keys(page) > 0 {
            interior_child(page, 0)
        } else {
            interior_right_child(page)
        };
    }

    // Traverse leaf chain
    loop {
        let page = pager.get_page(page_num)?;
        let num_cells = leaf_num_cells(page);
        for i in 0..num_cells {
            let value_bytes = leaf_cell_value(page, i, row_size).to_vec();
            let row = Row::deserialize(schema, &value_bytes)?;
            rows.push(row);
        }
        let next = leaf_next_leaf(page);
        if next == 0 {
            break;
        }
        page_num = next;
    }

    Ok(rows)
}

// ─── B-tree debug print ──────────────────────────────────────────────

pub fn btree_print(pager: &mut Pager, page_num: u32, row_size: usize, indent: usize) -> Result<String> {
    let mut out = String::new();
    let prefix = " ".repeat(indent);

    // Read all needed data from the page first, then drop the borrow
    let page = pager.get_page(page_num)?;
    let node_type = get_node_type(page);

    if node_type == LEAF_TYPE {
        let num_cells = leaf_num_cells(page);
        out.push_str(&format!("{}leaf (size {}):\n", prefix, num_cells));
        for i in 0..num_cells {
            let key = leaf_cell_key(page, i, row_size);
            out.push_str(&format!("{}  - {}\n", prefix, key));
        }
    } else {
        let num_keys = interior_num_keys(page);
        let mut children = Vec::new();
        let mut keys = Vec::new();
        for i in 0..num_keys {
            children.push(interior_child(page, i));
            keys.push(interior_key(page, i));
        }
        let right = interior_right_child(page);

        out.push_str(&format!("{}interior (size {}):\n", prefix, num_keys));
        for i in 0..num_keys as usize {
            let child_str = btree_print(pager, children[i], row_size, indent + 2)?;
            out.push_str(&child_str);
            out.push_str(&format!("{}  key {}\n", prefix, keys[i]));
        }
        if right != 0 {
            let child_str = btree_print(pager, right, row_size, indent + 2)?;
            out.push_str(&child_str);
        }
    }

    Ok(out)
}
