use crate::model::*;
use chrono::Datelike;
use rusqlite::{Connection, OptionalExtension, Params, params, types::ValueRef};
use serde_json::{Value, json};
use std::path::Path;

pub const MIGRATION: &str = include_str!("../migrations/0001_initial.sql");

pub fn connect(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA trusted_schema=OFF;")?;
    Ok(conn)
}
pub fn migrate(conn: &mut Connection, root: &Path) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > 1 {
        return invalid(
            "This database is newer than the app. Install the newer app; no data was changed.",
        );
    }
    if version == 1 {
        let checksum: String = conn.query_row(
            "SELECT checksum FROM schema_migrations WHERE version=1",
            [],
            |r| r.get(0),
        )?;
        if checksum != hash(MIGRATION.as_bytes()) {
            return invalid("Released migration checksum does not match this app");
        }
        return Ok(());
    }
    let existing: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
        [],
        |r| r.get(0),
    )?;
    if existing > 0 {
        let path = root
            .join("backups")
            .join(format!("pre-migration-{}.db", id()));
        snapshot(conn, &path)?;
    }
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    tx.execute_batch(MIGRATION)?;
    tx.execute(
        "INSERT INTO schema_migrations VALUES(1,?1,?2)",
        params![hash(MIGRATION.as_bytes()), now()],
    )?;
    tx.execute_batch("PRAGMA user_version=1;")?;
    tx.commit()?;
    Ok(())
}
pub fn snapshot(conn: &Connection, path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut dest = Connection::open(path)?;
    let backup = rusqlite::backup::Backup::new(conn, &mut dest)?;
    backup.run_to_completion(128, std::time::Duration::from_millis(2), None)?;
    drop(backup);
    let result: String = dest.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if result != "ok" {
        return invalid("Backup integrity verification failed");
    }
    Ok(())
}
pub fn rows(conn: &Connection, sql: &str, args: impl Params) -> Result<Vec<Value>> {
    let mut statement = conn.prepare(sql)?;
    let names: Vec<String> = statement
        .column_names()
        .iter()
        .map(|s| s.to_string())
        .collect();
    let result = statement
        .query_map(args, |row| {
            let mut obj = serde_json::Map::new();
            for (i, name) in names.iter().enumerate() {
                let v = match row.get_ref(i)? {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(n) => json!(n),
                    ValueRef::Real(n) => json!(n),
                    ValueRef::Text(s) => Value::String(String::from_utf8_lossy(s).into_owned()),
                    ValueRef::Blob(_) => Value::Null,
                };
                obj.insert(name.clone(), v);
            }
            Ok(Value::Object(obj))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(result)
}
pub fn company(conn: &Connection) -> Result<Company> {
    let values = rows(
        conn,
        "SELECT id,name,gstin,state_code,address,phone,tax_regime FROM company LIMIT 1",
        [],
    )?;
    let value = values
        .into_iter()
        .next()
        .ok_or_else(|| Error::Validation("Set up your shop first".into()))?;
    Ok(serde_json::from_value(value)?)
}
pub fn company_on(conn: &Connection, date: &str) -> Result<Company> {
    let mut c = company(conn)?;
    let p = rows(
        conn,
        "SELECT regime,gstin,state_code FROM tax_profiles WHERE effective_from<=?1 ORDER BY effective_from DESC,created_at DESC LIMIT 1",
        [date],
    )?;
    if let Some(p) = p.first() {
        c.tax_regime = p["regime"].as_str().unwrap_or("UNREGISTERED").into();
        c.gstin = p["gstin"].as_str().map(str::to_owned);
        c.state_code = p["state_code"].as_str().unwrap_or(&c.state_code).into();
    }
    Ok(c)
}
pub fn financial_year(conn: &Connection, date: &str) -> Result<String> {
    let parsed = validate_date(date)?;
    let lock: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key='lock_date'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    if lock.as_deref().is_some_and(|lock| date <= lock) {
        return invalid(
            "This date belongs to a locked period. Ask the owner to review the period lock.",
        );
    }
    let year = if parsed.month() < 4 {
        parsed.year() - 1
    } else {
        parsed.year()
    };
    let label = format!("{}-{:02}", year, (year + 1) % 100);
    let fy: Option<String> = conn
        .query_row(
            "SELECT id FROM financial_years WHERE label=?1",
            [&label],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(fy) = fy {
        return Ok(fy);
    }
    let fy = id();
    conn.execute(
        "INSERT INTO financial_years(id,label,start_date,end_date) VALUES(?1,?2,?3,?4)",
        params![
            fy,
            label,
            format!("{year}-04-01"),
            format!("{}-03-31", year + 1)
        ],
    )?;
    Ok(fy)
}
pub fn number(conn: &Connection, fy: &str, kind: &str) -> Result<String> {
    conn.execute(
        "INSERT OR IGNORE INTO document_sequences VALUES(?1,?2,1)",
        params![fy, kind],
    )?;
    let n: i64 = conn.query_row(
        "SELECT next_number FROM document_sequences WHERE fy_id=?1 AND kind=?2",
        params![fy, kind],
        |r| r.get(0),
    )?;
    if n > 999999 {
        return invalid("Document series exhausted; contact support before posting");
    }
    conn.execute(
        "UPDATE document_sequences SET next_number=next_number+1 WHERE fy_id=?1 AND kind=?2",
        params![fy, kind],
    )?;
    let year: String =
        conn.query_row("SELECT label FROM financial_years WHERE id=?1", [fy], |r| {
            r.get(0)
        })?;
    let prefix = match kind {
        "SALE" => "S",
        "PURCHASE" => "P",
        "SALE_RETURN" => "SR",
        "PURCHASE_RETURN" => "PR",
        _ => "D",
    };
    Ok(format!("{prefix}/{}/{n:06}", year.replace('-', "")))
}
pub fn audit(
    conn: &Connection,
    user: &User,
    action: &str,
    entity: &str,
    payload: &Value,
) -> Result<()> {
    let prev: String = conn
        .query_row(
            "SELECT row_hash FROM audit_logs ORDER BY seq DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_else(|| "GENESIS".into());
    let event = id();
    let time = now();
    let content = serde_json::to_string(payload)?;
    let row_hash = hash(
        serde_json::to_string(&json!([
            prev, event, user.id, action, entity, content, time
        ]))?
        .as_bytes(),
    );
    conn.execute("INSERT INTO audit_logs(id,actor_id,action,entity_id,payload,created_at,prev_hash,row_hash) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",params![event,user.id,action,entity,content,time,prev,row_hash])?;
    Ok(())
}
pub fn journal(
    conn: &Connection,
    user: &User,
    date: &str,
    kind: &str,
    reference: &str,
    narration: &str,
    lines: Vec<(&str, i64, i64, Option<&str>)>,
) -> Result<()> {
    let debit: i128 = lines.iter().map(|l| l.1 as i128).sum();
    let credit: i128 = lines.iter().map(|l| l.2 as i128).sum();
    if debit != credit || debit < 0 {
        return invalid("Journal is not balanced; transaction was not posted");
    }
    if debit == 0 {
        return Ok(());
    }
    let entry = id();
    conn.execute(
        "INSERT INTO journal_entries VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![entry, date, kind, reference, narration, user.id, now()],
    )?;
    for (account, dr, cr, party) in lines {
        if dr == 0 && cr == 0 {
            continue;
        }
        conn.execute(
            "INSERT INTO journal_lines VALUES(?1,?2,?3,?4,?5,?6)",
            params![id(), entry, account, party, dr, cr],
        )?;
    }
    Ok(())
}
#[expect(
    clippy::too_many_arguments,
    reason = "The append helper explicitly carries the complete stock movement and its actor"
)]
pub fn move_stock(
    conn: &Connection,
    user: &User,
    product: &str,
    qty: i64,
    value: i64,
    kind: &str,
    reference: &str,
    line: Option<&str>,
    reason: &str,
) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO stock_balances(product_id) VALUES(?1)",
        [product],
    )?;
    conn.execute(
        "UPDATE stock_balances SET qty=qty+?2,value_paise=value_paise+?3 WHERE product_id=?1",
        params![product, qty, value],
    )?;
    conn.execute(
        "INSERT INTO inventory_movements VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        params![
            id(),
            product,
            qty,
            value,
            kind,
            reference,
            line,
            reason,
            user.id,
            now()
        ],
    )?;
    Ok(())
}
pub fn products(conn: &Connection, query: &str, page: i64, include_cost: bool) -> Result<Value> {
    let search = query.trim();
    let fts = search
        .split_whitespace()
        .filter(|s| !s.is_empty())
        .map(|s| format!("\"{}\"*", s.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" AND ");
    let where_sql = if search.is_empty() {
        "p.active=1"
    } else {
        "p.active=1 AND (p.rowid IN (SELECT rowid FROM products_fts WHERE products_fts MATCH ?1) OR p.barcode=?2)"
    };
    let limit = 50;
    let offset = page.max(0) * limit;
    let sql = format!(
        "SELECT p.*,coalesce(s.qty,0) stock_qty,coalesce(s.value_paise,0) stock_value_paise,(SELECT json_group_array(json_object('unit',unit,'factor',factor)) FROM product_units WHERE product_id=p.id) units_json FROM products p LEFT JOIN stock_balances s ON s.product_id=p.id WHERE {where_sql} ORDER BY p.name LIMIT {limit} OFFSET {offset}"
    );
    let count = format!("SELECT count(*) FROM products p WHERE {where_sql}");
    let (mut values, total) = if search.is_empty() {
        (
            rows(conn, &sql, [])?,
            conn.query_row(&count, [], |r| r.get::<_, i64>(0))?,
        )
    } else {
        (
            rows(conn, &sql, params![fts, search])?,
            conn.query_row(&count, params![fts, search], |r| r.get::<_, i64>(0))?,
        )
    };
    for v in &mut values {
        v["units"] = serde_json::from_str(v["units_json"].as_str().unwrap_or("[]"))?;
        v.as_object_mut().unwrap().remove("units_json");
        if !include_cost {
            v.as_object_mut().unwrap().remove("stock_value_paise");
        }
    }
    Ok(json!({"rows":values,"total":total,"page":page.max(0),"page_size":limit}))
}
pub fn parties(conn: &Connection) -> Result<Value> {
    Ok(json!(rows(
        conn,
        "SELECT p.*,coalesce((SELECT sum(l.debit_paise-l.credit_paise) FROM journal_lines l WHERE l.party_id=p.id AND l.account_code='AR'),0) receivable_paise,coalesce((SELECT sum(l.credit_paise-l.debit_paise) FROM journal_lines l WHERE l.party_id=p.id AND l.account_code='AP'),0) payable_paise FROM parties p ORDER BY name",
        []
    )?))
}
pub fn product(conn: &Connection, product_id: &str, include_cost: bool) -> Result<Value> {
    let mut p=rows(conn,"SELECT p.*,coalesce(s.qty,0) stock_qty,coalesce(s.value_paise,0) stock_value_paise FROM products p LEFT JOIN stock_balances s ON s.product_id=p.id WHERE p.id=?1",[product_id])?.into_iter().next().ok_or_else(||Error::Validation("Product not found".into()))?;
    p["units"] = json!(rows(
        conn,
        "SELECT unit,factor FROM product_units WHERE product_id=?1 ORDER BY factor",
        [product_id]
    )?);
    if !include_cost {
        p.as_object_mut().unwrap().remove("stock_value_paise");
    }
    Ok(p)
}
pub fn invoice(conn: &Connection, invoice_id: &str) -> Result<Invoice> {
    let v=rows(conn,"SELECT i.*,coalesce((SELECT sum(amount_paise) FROM payment_allocations WHERE invoice_id=i.id),0) allocated_paise,coalesce((SELECT sum(total_paise) FROM invoices WHERE original_id=i.id AND status='POSTED'),0) returned_paise FROM invoices i WHERE i.id=?1 AND i.status='POSTED'",[invoice_id])?.into_iter().next().ok_or_else(||Error::Validation("Invoice not found".into()))?;
    let lines = rows(
        conn,
        "SELECT * FROM invoice_items WHERE invoice_id=?1 ORDER BY position",
        [invoice_id],
    )?
    .into_iter()
    .map(|mut v| {
        v["inclusive"] = json!(v["inclusive"].as_i64() == Some(1));
        serde_json::from_value(v)
    })
    .collect::<std::result::Result<Vec<Line>, _>>()?;
    let allocated = v["allocated_paise"].as_i64().unwrap_or(0);
    let returned = v["returned_paise"].as_i64().unwrap_or(0);
    let total = v["total_paise"].as_i64().unwrap_or(0);
    let mut data = v.clone();
    data["party"] = serde_json::from_str(v["party_snapshot"].as_str().unwrap_or("{}"))?;
    data["company"] = serde_json::from_str(v["company_snapshot"].as_str().unwrap_or("{}"))?;
    data["outstanding_paise"] = json!((total - allocated - returned).max(0));
    data["input_tax_recoverable"] = json!(v["input_tax_recoverable"].as_i64() == Some(1));
    data["lines"] = json!(lines);
    Ok(serde_json::from_value(data)?)
}
pub fn selected_ids(conn: &Connection, f: &Filters, all: bool) -> Result<Vec<String>> {
    f.validate()?;
    let mut sql="SELECT i.id FROM invoices i WHERE i.status='POSTED' AND i.business_date>=?1 AND i.business_date<=?2 AND (?3='' OR i.party_id=?3) AND (?4='' OR EXISTS(SELECT 1 FROM invoice_items l WHERE l.invoice_id=i.id AND l.product_id=?4)) AND (?5='' OR EXISTS(SELECT 1 FROM invoice_items l WHERE l.invoice_id=i.id AND l.category=?5)) AND (?6='' OR i.created_by=?6) AND (?7='' OR i.kind=?7)".to_string();
    if !all {
        sql.push_str(" AND i.kind IN('SALE','SALE_RETURN')");
    }
    sql.push_str(" ORDER BY i.business_date,i.number");
    let mut statement = conn.prepare(&sql)?;
    Ok(statement
        .query_map(
            params![
                f.from_date,
                f.to_date,
                f.party_id,
                f.product_id,
                f.category,
                f.cashier_id,
                f.kind
            ],
            |r| r.get(0),
        )?
        .collect::<std::result::Result<Vec<_>, _>>()?)
}
