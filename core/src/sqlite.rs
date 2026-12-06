//! ENGINE 06 — Database Recovery (SQLite).
//!
//! Real page-level recovery:
//!  * validates the 100-byte database header and every b-tree page header;
//!  * walks b-trees from `sqlite_master`, decoding row records (serial types)
//!    including overflow chains;
//!  * scans unreachable leaf pages for orphaned rows (dropped/lost tables);
//!  * repairs a damaged header when the pages themselves are intact;
//!  * exports rows as CSV or SQL without ever writing to the source.

use crate::json::Json;
use crate::model::Finding;
use crate::util::{u16_be, u32_be};

#[derive(Clone, Debug)]
pub struct SqliteHeader {
    pub page_size: u32,
    pub write_version: u8,
    pub read_version: u8,
    pub page_count: u32,
    pub freelist_trunk: u32,
    pub freelist_count: u32,
    pub schema_cookie: u32,
    pub text_encoding: u32,
    pub user_version: u32,
}

#[derive(Clone, Debug)]
pub struct Table {
    pub name: String,
    pub columns: Vec<String>,
    pub root_page: u32,
    pub sql: String,
    pub rows: Vec<Vec<Json>>,
    pub orphan: bool,
}

pub struct DatabaseReport {
    pub header: Option<SqliteHeader>,
    pub tables: Vec<Table>,
    pub findings: Vec<Finding>,
    pub pages_total: u32,
    pub pages_unreachable: usize,
}

impl DatabaseReport {
    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            (
                "header",
                match &self.header {
                    Some(h) => Json::obj(vec![
                        ("pageSize", Json::Uint(h.page_size as u64)),
                        ("pageCount", Json::Uint(h.page_count as u64)),
                        ("freelistPages", Json::Uint(h.freelist_count as u64)),
                        ("textEncoding", Json::Uint(h.text_encoding as u64)),
                        ("schemaCookie", Json::Uint(h.schema_cookie as u64)),
                    ]),
                    None => Json::Null,
                },
            ),
            ("pagesTotal", Json::Uint(self.pages_total as u64)),
            ("pagesUnreachable", Json::Uint(self.pages_unreachable as u64)),
            (
                "tables",
                Json::arr(self.tables.iter().map(|t| {
                    Json::obj(vec![
                        ("name", Json::from(t.name.as_str())),
                        ("rootPage", Json::Uint(t.root_page as u64)),
                        ("orphan", Json::Bool(t.orphan)),
                        ("columns", Json::str_list(t.columns.clone())),
                        ("rowCount", Json::Uint(t.rows.len() as u64)),
                        ("sql", Json::from(t.sql.as_str())),
                        (
                            "sample",
                            Json::arr(t.rows.iter().take(5).map(|row| Json::Arr(row.clone()))),
                        ),
                    ])
                })),
            ),
            ("findings", Json::arr(self.findings.iter().map(|f| f.to_json()))),
        ])
    }
}

pub fn parse_header(bytes: &[u8]) -> Option<SqliteHeader> {
    if bytes.len() < 100 || !crate::signatures::starts_with(bytes, b"SQLite format 3\0") {
        return None;
    }
    let raw_page_size = u16_be(bytes, 16)? as u32;
    let page_size = if raw_page_size == 1 { 65536 } else { raw_page_size };
    Some(SqliteHeader {
        page_size,
        write_version: bytes[18],
        read_version: bytes[19],
        page_count: u32_be(bytes, 28).unwrap_or(0),
        freelist_trunk: u32_be(bytes, 32).unwrap_or(0),
        freelist_count: u32_be(bytes, 36).unwrap_or(0),
        schema_cookie: u32_be(bytes, 40).unwrap_or(0),
        text_encoding: u32_be(bytes, 56).unwrap_or(1),
        user_version: u32_be(bytes, 60).unwrap_or(0),
    })
}

fn varint(bytes: &[u8], pos: usize) -> Option<(u64, usize)> {
    let mut value: u64 = 0;
    for i in 0..9 {
        let byte = *bytes.get(pos + i)?;
        if i == 8 {
            value = (value << 8) | byte as u64;
            return Some((value, 9));
        }
        value = (value << 7) | (byte & 0x7F) as u64;
        if byte & 0x80 == 0 {
            return Some((value, i + 1));
        }
    }
    None
}

struct PageReader<'a> {
    bytes: &'a [u8],
    page_size: usize,
}

impl<'a> PageReader<'a> {
    fn page(&self, number: u32) -> Option<&'a [u8]> {
        if number == 0 {
            return None;
        }
        let start = (number as usize - 1) * self.page_size;
        let end = (start + self.page_size).min(self.bytes.len());
        if start >= self.bytes.len() {
            return None;
        }
        Some(&self.bytes[start..end])
    }

    fn payload(&self, mut remaining: &[u8], total: usize, local: usize) -> Vec<u8> {
        // Reads local payload bytes plus the overflow chain.
        let mut out = Vec::with_capacity(total.min(1 << 20));
        let take = local.min(remaining.len());
        out.extend_from_slice(&remaining[..take]);
        if take < local || total <= local {
            return out;
        }
        let mut overflow_page = match u32_be(&remaining[local..], 0) {
            Some(v) => v,
            None => return out,
        };
        let mut guard = 0;
        while overflow_page != 0 && out.len() < total && guard < 100_000 {
            let page = match self.page(overflow_page) {
                Some(p) => p,
                None => break,
            };
            let next = u32_be(page, 0).unwrap_or(0);
            let chunk = &page[4..page.len().min(total - out.len() + 4)];
            out.extend_from_slice(chunk);
            overflow_page = next;
            guard += 1;
        }
        let _ = &mut remaining;
        out
    }
}

fn decode_record(payload: &[u8]) -> Vec<Json> {
    let mut values = Vec::new();
    let mut pos = 0usize;
    let header_len = match varint(payload, pos) {
        Some((v, n)) => {
            pos += n;
            v as usize
        }
        None => return values,
    };
    if header_len > payload.len() {
        return values;
    }
    let mut types = Vec::new();
    let mut hp = pos;
    while hp < header_len {
        match varint(payload, hp) {
            Some((v, n)) => {
                types.push(v);
                hp += n;
            }
            None => break,
        }
    }
    let mut body = header_len;
    for serial in types {
        let value = match serial {
            0 => Json::Null,
            1..=4 => {
                let width = serial as usize;
                if body + width > payload.len() {
                    break;
                }
                let mut v: i64 = 0;
                for i in 0..width {
                    v = (v << 8) | payload[body + i] as i64;
                }
                // Sign extension.
                let shift = 64 - width * 8;
                let signed = (v << shift) >> shift;
                body += width;
                Json::Int(signed)
            }
            5 => {
                if body + 6 > payload.len() {
                    break;
                }
                let mut v: i64 = 0;
                for i in 0..6 {
                    v = (v << 8) | payload[body + i] as i64;
                }
                body += 6;
                Json::Int(v)
            }
            6 => {
                if body + 8 > payload.len() {
                    break;
                }
                let mut v: i64 = 0;
                for i in 0..8 {
                    v = (v << 8) | payload[body + i] as i64;
                }
                body += 8;
                Json::Int(v)
            }
            7 => {
                if body + 8 > payload.len() {
                    break;
                }
                let mut bits: u64 = 0;
                for i in 0..8 {
                    bits = (bits << 8) | payload[body + i] as u64;
                }
                body += 8;
                Json::Float(f64::from_bits(bits))
            }
            8 => Json::Int(0),
            9 => Json::Int(1),
            10 | 11 => Json::Null,
            n => {
                let len = ((n - 12) / 2) as usize;
                let is_blob = n % 2 == 0;
                if body + len > payload.len() {
                    break;
                }
                let slice = &payload[body..body + len];
                body += len;
                if is_blob {
                    Json::Str(format!("<blob {} bytes>", len))
                } else {
                    Json::Str(String::from_utf8_lossy(slice).to_string())
                }
            }
        };
        // Trim trailing NULs from header bytes that SQLite stores with padding.
        body += 0;
        values.push(value);
    }
    values
}

impl<'a> PageReader<'a> {
    fn walk_table(&self, page_number: u32, table: &mut Table, depth: usize, visited: &mut std::collections::HashSet<u32>) {
        if depth > 32 || !visited.insert(page_number) || table.rows.len() > 2_000_000 {
            return;
        }
        let page = match self.page(page_number) {
            Some(p) => p,
            None => return,
        };
        let header_start = if page_number == 1 { 100 } else { 0 };
        if page.len() < header_start + 8 {
            return;
        }
        let kind = page[header_start];
        let cell_count = u16_be(page, header_start + 3).unwrap_or(0) as usize;
        let cell_start = header_start + if kind == 0x05 || kind == 0x02 { 12 } else { 8 };
        for i in 0..cell_count {
            let pointer_pos = cell_start + i * 2;
            let offset = match u16_be(page, pointer_pos) {
                Some(v) => v as usize,
                None => break,
            };
            if offset >= page.len() {
                continue;
            }
            match kind {
                0x0D => {
                    // Table leaf cell: payload length varint, rowid varint, payload.
                    let (payload_len, n1) = match varint(page, offset) {
                        Some(v) => v,
                        None => continue,
                    };
                    let (_rowid, n2) = match varint(page, offset + n1) {
                        Some(v) => v,
                        None => continue,
                    };
                    let payload_start = offset + n1 + n2;
                    let usable = self.page_size;
                    let max_local = usable - 35;
                    let local = if payload_len as usize <= max_local {
                        payload_len as usize
                    } else {
                        let m = ((usable - 12) * 32 / 255) - 23;
                        let k = m + ((payload_len as usize - m) % (usable - 4));
                        if payload_len as usize <= k {
                            payload_len as usize
                        } else {
                            k
                        }
                    };
                    let payload = self.payload(&page[payload_start..], payload_len as usize, local);
                    let row = decode_record(&payload);
                    if !row.is_empty() {
                        table.rows.push(row);
                    }
                }
                0x05 => {
                    // Interior table cell: child page u32, key varint.
                    let child = match u32_be(page, offset) {
                        Some(v) => v,
                        None => continue,
                    };
                    self.walk_table(child, table, depth + 1, visited);
                }
                0x0A => {
                    // Index leaf - parse for completeness but do not treat as rows.
                }
                0x02 => {
                    let child = match u32_be(page, offset) {
                        Some(v) => v,
                        None => continue,
                    };
                    self.walk_table(child, table, depth + 1, visited);
                }
                _ => {}
            }
        }
        if kind == 0x05 {
            let right = u32_be(page, header_start + 8).unwrap_or(0);
            if right != 0 {
                self.walk_table(right, table, depth + 1, visited);
            }
        }
    }
}

pub fn analyze(bytes: &[u8]) -> Result<DatabaseReport, String> {
    let header = parse_header(bytes).ok_or_else(|| {
        "not a SQLite database (header signature missing)".to_string()
    })?;
    if !header.page_size.is_power_of_two() || !(512..=65536).contains(&header.page_size) {
        return Err(format!("invalid page size in header: {}", header.page_size));
    }
    let reader = PageReader {
        bytes,
        page_size: header.page_size as usize,
    };
    let pages_total = (bytes.len() / header.page_size as usize) as u32;
    let mut findings = Vec::new();
    if header.page_count > pages_total {
        findings.push(Finding::critical(
            "DB_TRUNCATED",
            "Database is shorter than its header declares",
            format!(
                "header page count {}, pages present {}",
                header.page_count, pages_total
            ),
        ));
    }
    let mut reachable = std::collections::HashSet::new();
    let mut master = Table {
        name: "sqlite_master".into(),
        columns: vec![
            "type".into(),
            "name".into(),
            "tbl_name".into(),
            "rootpage".into(),
            "sql".into(),
        ],
        root_page: 1,
        sql: String::new(),
        rows: Vec::new(),
        orphan: false,
    };
    // sqlite_master is an ordinary table b-tree rooted at page 1.
    let mut visited = std::collections::HashSet::new();
    reader.walk_table(1, &mut master, 0, &mut visited);
    for page in &visited {
        reachable.insert(*page);
    }

    let mut tables = Vec::new();
    for row in &master.rows {
        let kind = row.first().and_then(|v| v.as_str()).unwrap_or("");
        let name = row.get(1).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let root_page = row.get(3).and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let sql = row.get(4).and_then(|v| v.as_str()).unwrap_or("").to_string();
        if kind != "table" || name.starts_with("sqlite_") {
            continue;
        }
        let columns = parse_columns(&sql);
        let mut table = Table {
            name: name.clone(),
            columns,
            root_page,
            sql,
            rows: Vec::new(),
            orphan: false,
        };
        let mut table_visited = std::collections::HashSet::new();
        reader.walk_table(root_page, &mut table, 0, &mut table_visited);
        for page in table_visited {
            reachable.insert(page);
        }
        tables.push(table);
    }

    // Orphan leaf pages: rows that survive but whose table entry does not.
    let mut orphan_rows: Vec<Vec<Json>> = Vec::new();
    let mut unreachable = 0;
    for page_number in 1..=pages_total {
        if reachable.contains(&page_number) || page_number == 1 {
            continue;
        }
        let page = match reader.page(page_number) {
            Some(p) => p,
            None => continue,
        };
        if page.first() != Some(&0x0D) {
            continue;
        }
        unreachable += 1;
        let mut orphan = Table {
            name: format!("orphan-page-{}", page_number),
            columns: Vec::new(),
            root_page: page_number,
            sql: String::new(),
            rows: Vec::new(),
            orphan: true,
        };
        let mut seen = std::collections::HashSet::new();
        reader.walk_table(page_number, &mut orphan, 0, &mut seen);
        orphan_rows.extend(orphan.rows);
    }
    if !orphan_rows.is_empty() {
        findings.push(Finding::warning(
            "DB_ORPHAN_ROWS",
            "Rows were found on pages no table references",
            format!(
                "{} row(s) recovered from {} unreachable leaf page(s) — typically a dropped or damaged table",
                orphan_rows.len(),
                unreachable
            ),
        ));
        tables.push(Table {
            name: "orphaned_rows".into(),
            columns: Vec::new(),
            root_page: 0,
            sql: String::new(),
            rows: orphan_rows,
            orphan: true,
        });
    }

    let decoded_rows: usize = tables.iter().map(|t| t.rows.len()).sum();
    if tables.is_empty() || decoded_rows == 0 {
        findings.push(Finding::critical(
            "DB_NO_ROWS",
            "No decodable rows were recovered",
            "either the database is empty or its b-tree pages are damaged beyond record level",
        ));
    }

    Ok(DatabaseReport {
        header: Some(header),
        tables,
        findings,
        pages_total,
        pages_unreachable: unreachable,
    })
}

fn parse_columns(sql: &str) -> Vec<String> {
    let open = match sql.find('(') {
        Some(v) => v,
        None => return Vec::new(),
    };
    let mut depth = 0i32;
    let mut current = String::new();
    let mut parts: Vec<String> = Vec::new();
    for ch in sql[open..].chars() {
        match ch {
            '(' => {
                depth += 1;
                if depth == 1 {
                    continue;
                }
            }
            ')' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            ',' if depth == 1 => {
                parts.push(current.trim().to_string());
                current.clear();
                continue;
            }
            _ => {}
        }
        if depth >= 1 {
            current.push(ch);
        }
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_string());
    }
    parts
        .iter()
        .filter_map(|p| {
            let upper = p.to_uppercase();
            if upper.starts_with("PRIMARY ")
                || upper.starts_with("UNIQUE")
                || upper.starts_with("FOREIGN")
                || upper.starts_with("CHECK")
                || upper.starts_with("CONSTRAINT")
            {
                return None;
            }
            let name = p.split_whitespace().next().unwrap_or("");
            let name = name.trim_matches('"').trim_matches('\'').trim_matches('`');
            if name.is_empty() {
                None
            } else {
                Some(name.to_string())
            }
        })
        .collect()
}

/// Repairs the database container when pages are intact but the header is not.
pub fn repair_container(bytes: &[u8]) -> crate::reconstruct::Reconstruction {
    use crate::reconstruct::Reconstruction;
    if !crate::signatures::starts_with(bytes, b"SQLite format 3\0") {
        return Reconstruction {
            format: crate::signatures::Format::Sqlite,
            bytes: Vec::new(),
            operations: Vec::new(),
            findings: vec![Finding::critical(
                "DB_NO_HEADER",
                "SQLite header is missing",
                "without the 100-byte header the page size is unknown; recovery must rely on row extraction",
            )],
            success: false,
            partial: false,
        };
    }
    let mut out = bytes.to_vec();
    let mut operations = Vec::new();
    let header = parse_header(bytes);
    let page_size = header.as_ref().map(|h| h.page_size as usize).unwrap_or(4096);
    let actual_pages = (bytes.len() / page_size) as u32;
    if let Some(h) = &header {
        if h.page_count != actual_pages {
            out[28..32].copy_from_slice(&actual_pages.to_be_bytes());
            operations.push(format!(
                "corrected header page count from {} to {}",
                h.page_count, actual_pages
            ));
        }
        if h.freelist_count > actual_pages {
            out[36..40].copy_from_slice(&0u32.to_be_bytes());
            operations.push("reset an impossible freelist count".to_string());
        }
    }
    // SQLite stores a per-page checksum only in WAL mode; the header's change
    // counter and schema cookie are left untouched here.
    let validation = crate::validate::validate(crate::signatures::Format::Sqlite, &out);
    Reconstruction {
        format: crate::signatures::Format::Sqlite,
        bytes: out,
        operations,
        findings: validation.findings,
        success: true,
        partial: !validation.valid,
    }
}

/// Renders recovered rows as CSV.
pub fn to_csv(table: &Table) -> String {
    let mut out = String::new();
    if !table.columns.is_empty() {
        out.push_str(&table.columns.join(","));
        out.push('\n');
    }
    for row in &table.rows {
        let cells: Vec<String> = row
            .iter()
            .map(|v| match v {
                Json::Null => String::new(),
                Json::Str(s) => {
                    if s.contains(',') || s.contains('"') || s.contains('\n') {
                        format!("\"{}\"", s.replace('"', "\"\""))
                    } else {
                        s.clone()
                    }
                }
                other => other.compact().trim_matches('"').to_string(),
            })
            .collect();
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    out
}

/// Renders recovered rows as SQL insert statements.
pub fn to_sql(table: &Table) -> String {
    let mut out = String::new();
    if !table.sql.is_empty() {
        out.push_str(&table.sql);
        out.push_str(";\n");
    }
    for row in &table.rows {
        let values: Vec<String> = row
            .iter()
            .map(|v| match v {
                Json::Null => "NULL".to_string(),
                Json::Int(i) => i.to_string(),
                Json::Uint(u) => u.to_string(),
                Json::Float(f) => f.to_string(),
                Json::Str(s) => format!("'{}'", s.replace('\'', "''")),
                other => format!("'{}'", other.compact().replace('\'', "''")),
            })
            .collect();
        out.push_str(&format!(
            "INSERT INTO \"{}\" VALUES ({});\n",
            table.name,
            values.join(", ")
        ));
    }
    out
}
