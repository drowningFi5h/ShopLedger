use crate::{Engine, Job, db, model::*, pdf};
use rusqlite::params;
use rust_xlsxwriter::{Color, Format, Workbook, Worksheet};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Write},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use zip::{ZipWriter, write::SimpleFileOptions};

impl Engine {
    pub(crate) fn start_export(self: &Arc<Self>, user: &User, p: Value) -> Result<Value> {
        let filters: Filters = serde_json::from_value(p["filters"].clone())?;
        filters.validate()?;
        if filters.include_cost {
            user.permit("cost")?;
        }
        let kind = p["kind"].as_str().unwrap_or("SALES_XLSX");
        if !matches!(kind, "SALES_XLSX" | "SALES_CSV" | "CA_PACKAGE") {
            return invalid("Choose Excel, CSV, or a CA package");
        }
        let active = self
            .jobs
            .lock()
            .unwrap()
            .values()
            .filter(|j| j.status["state"] == "running")
            .count();
        if active >= 2 {
            return invalid(
                "Two exports are already running. Wait or cancel one before starting another.",
            );
        }
        let jid = id();
        let cancel = Arc::new(AtomicBool::new(false));
        let snapshot_path = self.root.join("scratch").join(format!("{jid}.db"));
        {
            let conn = self.conn.lock().unwrap();
            conn.execute("INSERT INTO export_runs(id,kind,from_date,to_date,filters,created_by,created_at,status) VALUES(?1,?2,?3,?4,?5,?6,?7,'RUNNING')",params![jid,kind,filters.from_date,filters.to_date,serde_json::to_string(&filters)?,user.id,now()])?;
            db::snapshot(&conn, &snapshot_path)?;
        }
        self.jobs.lock().unwrap().insert(jid.clone(),Job{status:json!({"id":jid,"state":"running","progress":0,"message":"Preparing a consistent snapshot"}),cancel:cancel.clone(),actor_id:user.id.clone()});
        let engine = self.clone();
        let kind = kind.to_owned();
        let actor = user.clone();
        let job_id = jid.clone();
        std::thread::spawn(move || {
            let outcome = engine.build_export(&snapshot_path, &job_id, &kind, &filters, &cancel);
            let _ = std::fs::remove_file(&snapshot_path);
            let mut conn = engine.conn.lock().unwrap();
            let tx = conn.transaction().unwrap();
            let status = match outcome {
                Ok((filename, documents)) if !cancel.load(Ordering::Relaxed) => {
                    let path = engine.root.join("exports").join(&filename);
                    match std::fs::read(&path) {
                        Ok(bytes) => {
                            let digest = hash(&bytes);
                            let _=tx.execute("UPDATE export_runs SET status='COMPLETE',file_name=?2,sha256=?3 WHERE id=?1",params![job_id,filename,digest]);
                            for (iid, fingerprint) in documents {
                                let _ = tx.execute(
                                    "INSERT INTO export_documents VALUES(?1,?2,?3)",
                                    params![job_id, iid, fingerprint],
                                );
                            }
                            let _ = db::audit(
                                &tx,
                                &actor,
                                "EXPORT_COMPLETED",
                                &job_id,
                                &json!({"kind":kind,"sha256":digest}),
                            );
                            json!({"id":job_id,"state":"complete","progress":100,"file_name":filename,"sha256":digest})
                        }
                        Err(e) => {
                            let _ = tx.execute(
                                "UPDATE export_runs SET status='FAILED' WHERE id=?1",
                                [&job_id],
                            );
                            json!({"id":job_id,"state":"failed","error":e.to_string()})
                        }
                    }
                }
                Ok((filename, _)) => {
                    let _ = std::fs::remove_file(engine.root.join("exports").join(filename));
                    let _ = tx.execute(
                        "UPDATE export_runs SET status='CANCELLED' WHERE id=?1",
                        [&job_id],
                    );
                    json!({"id":job_id,"state":"cancelled"})
                }
                Err(e) => {
                    let cancelled = cancel.load(Ordering::Relaxed);
                    let _ = tx.execute(
                        "UPDATE export_runs SET status=?2 WHERE id=?1",
                        params![job_id, if cancelled { "CANCELLED" } else { "FAILED" }],
                    );
                    json!({"id":job_id,"state":if cancelled{"cancelled"}else{"failed"},"error":e.to_string()})
                }
            };
            let _ = tx.commit();
            engine.jobs.lock().unwrap().get_mut(&job_id).unwrap().status = status;
        });
        Ok(json!({"id":jid}))
    }
    fn build_export(
        &self,
        snapshot: &Path,
        jid: &str,
        kind: &str,
        filters: &Filters,
        cancel: &AtomicBool,
    ) -> Result<(String, Vec<(String, String)>)> {
        let conn = rusqlite::Connection::open(snapshot)?;
        let ids = db::selected_ids(&conn, filters, kind == "CA_PACKAGE")?;
        let company = db::company(&conn)?;
        let stem = format!(
            "{}-{}-{}-{}",
            if kind == "CA_PACKAGE" {
                "ca-records"
            } else {
                "sales"
            },
            filters.from_date,
            filters.to_date,
            jid
        );
        let extension = if kind == "SALES_XLSX" { "xlsx" } else { "zip" };
        let filename = format!("{stem}.{extension}");
        let stage = self.root.join("scratch").join(format!("export-{jid}"));
        std::fs::create_dir_all(&stage)?;
        let result = (|| {
            let xlsx = stage.join("registers.xlsx");
            let mut book = Workbook::new();
            let mut details = sheet(&mut book, "Export Details", &["Field", "Value"])?;
            let generated = now();
            let info=[("Business",company.name.clone()),("GSTIN",company.gstin.clone().unwrap_or_default()),("From",filters.from_date.clone()),("To",filters.to_date.clone()),("Generated at (UTC)",generated.clone()),("Format version","1".into()),("Filters",serde_json::to_string(filters)?),("Selection","Posted documents only; product/category filters select complete invoices, including all their lines.".into()),("Balances","Paid and outstanding balances are current at the snapshot time, not historical period-end balances.".into()),("Tax","Input tax columns are bookkeeping records, not confirmation of eligibility or filing.".into())];
            for (r, (k, v)) in info.iter().enumerate() {
                details.write_string((r + 1) as u32, 0, *k)?;
                details.write_string((r + 1) as u32, 1, v)?;
            }
            details.set_column_width(1, 100)?;
            book.push_worksheet(details);
            let mut headers = vec![
                "Document ID",
                "Number",
                "Kind",
                "Date",
                "Party",
                "GSTIN",
                "Supplier bill",
                "Original document ID",
                "Taxable INR",
                "Discount INR",
                "CGST INR",
                "SGST INR",
                "IGST INR",
                "Total INR",
                "Paid INR (snapshot)",
                "Returned INR (snapshot)",
                "Outstanding INR (snapshot)",
                "Bill PDF",
                "Supplier attachments",
            ];
            if filters.include_cost {
                headers.extend(["Stock cost INR", "Gross margin INR"]);
            }
            let item_headers = [
                "Document ID",
                "Number",
                "Kind",
                "Date",
                "Line ID",
                "SKU",
                "Product",
                "Category",
                "HSN",
                "Quantity",
                "Unit",
                "Base quantity",
                "Base unit",
                "Unit price INR",
                "Discount INR",
                "GST percent",
                "Taxable INR",
                "CGST INR",
                "SGST INR",
                "IGST INR",
                "Total INR",
            ];
            let mut register = sheet(&mut book, "Invoice Register", &headers)?;
            let mut items = sheet(&mut book, "Item Sales", &item_headers)?;
            let mut reg_csv = csv::Writer::from_path(stage.join("invoice-register.csv"))?;
            reg_csv.write_record(&headers)?;
            let mut item_csv = csv::Writer::from_path(stage.join("item-sales.csv"))?;
            item_csv.write_record(item_headers)?;
            let mut reg_row = 1_u32;
            let mut item_row = 1_u32;
            let mut register_part = 1;
            let mut items_part = 1;
            let mut register_totals = vec![0_i64; headers.len()];
            let mut item_totals = vec![0_i64; item_headers.len()];
            let mut daily = BTreeMap::<String, [i64; 4]>::new();
            let mut products = BTreeMap::<(String, String, String), [i64; 4]>::new();
            let mut documents = Vec::new();
            let mut warnings = Vec::new();
            for (index, iid) in ids.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    return invalid("Export cancelled");
                }
                let inv = db::invoice(&conn, iid)?;
                let sign = if inv.kind.ends_with("RETURN") { -1 } else { 1 };
                let relative_pdf = format!("bills/{}.pdf", inv.id);
                let supplier = db::rows(
                    &conn,
                    "SELECT * FROM attachments WHERE invoice_id=?1 ORDER BY id",
                    [iid],
                )?;
                let mut attachment_paths = Vec::new();
                if kind == "CA_PACKAGE" {
                    std::fs::create_dir_all(stage.join("bills"))?;
                    std::fs::write(stage.join(&relative_pdf), pdf::invoice(&inv, false)?)?;
                    if inv.kind == "PURCHASE" && supplier.is_empty() {
                        warnings.push(json!({"document_id":iid,"number":inv.number,"warning":"Supplier bill attachment is missing"}));
                    }
                    if company.tax_regime == "REGULAR"
                        && inv
                            .lines
                            .iter()
                            .any(|l| l.gst_bps > 0 && l.hsn.trim().is_empty())
                    {
                        warnings.push(json!({"document_id":iid,"number":inv.number,"warning":"HSN is missing on a taxable line"}));
                    }
                    for a in &supplier {
                        let stored = a["stored_name"].as_str().unwrap_or("");
                        let relative = format!("attachments/{stored}");
                        let source = self.root.join("attachments").join(stored);
                        match std::fs::read(source){Ok(bytes) if hash(&bytes)==a["sha256"].as_str().unwrap_or("")=>{std::fs::create_dir_all(stage.join("attachments"))?;std::fs::write(stage.join(&relative),bytes)?;attachment_paths.push(relative);},_=>warnings.push(json!({"document_id":iid,"attachment_id":a["id"],"warning":"Attachment is missing or its checksum changed"}))}
                    }
                }
                let fingerprint = hash(
                    serde_json::to_vec(&json!({"invoice":inv,"attachments":supplier}))?.as_slice(),
                );
                documents.push((iid.clone(), fingerprint));
                let mut row = vec![
                    Cell::Text(inv.id.clone()),
                    Cell::Text(inv.number.clone()),
                    Cell::Text(inv.kind.clone()),
                    Cell::Date(inv.business_date.clone()),
                    Cell::Text(
                        inv.party["name"]
                            .as_str()
                            .unwrap_or("Walk-in customer")
                            .into(),
                    ),
                    Cell::Text(inv.party["gstin"].as_str().unwrap_or("").into()),
                    Cell::Text(inv.supplier_number.clone()),
                    Cell::Text(inv.original_id.clone().unwrap_or_default()),
                ];
                for n in [
                    inv.taxable_paise,
                    inv.discount_paise,
                    inv.cgst_paise,
                    inv.sgst_paise,
                    inv.igst_paise,
                    inv.total_paise,
                    inv.allocated_paise,
                    inv.returned_paise,
                    inv.outstanding_paise,
                ] {
                    row.push(Cell::Money(sign * n));
                }
                row.push(Cell::Text(if kind == "CA_PACKAGE" {
                    relative_pdf
                } else {
                    String::new()
                }));
                row.push(Cell::Text(attachment_paths.join("; ")));
                if filters.include_cost {
                    let cost: i64 = inv.lines.iter().map(|l| l.cost_paise).sum();
                    row.push(Cell::Money(sign * cost));
                    row.push(Cell::Money(sign * (inv.taxable_paise - cost)));
                }
                if reg_row >= 1_048_575 {
                    finish(&mut register, reg_row, headers.len())?;
                    book.push_worksheet(register);
                    register_part += 1;
                    register = sheet(
                        &mut book,
                        &format!("Invoice Register {register_part}"),
                        &headers,
                    )?;
                    reg_row = 1;
                }
                write_row(&mut register, reg_row, &row)?;
                accumulate(&mut register_totals, &row)?;
                reg_csv.write_record(row.iter().map(Cell::csv))?;
                reg_row += 1;
                for l in &inv.lines {
                    let row = vec![
                        Cell::Text(inv.id.clone()),
                        Cell::Text(inv.number.clone()),
                        Cell::Text(inv.kind.clone()),
                        Cell::Date(inv.business_date.clone()),
                        Cell::Text(l.id.clone()),
                        Cell::Text(l.sku.clone()),
                        Cell::Text(l.description.clone()),
                        Cell::Text(l.category.clone()),
                        Cell::Text(l.hsn.clone()),
                        Cell::Qty(sign * l.qty),
                        Cell::Text(l.unit.clone()),
                        Cell::Qty(sign * l.base_qty),
                        Cell::Text(l.base_unit.clone()),
                        Cell::Money(l.unit_price_paise),
                        Cell::Money(sign * l.discount_paise),
                        Cell::Number(l.gst_bps as f64 / 100.0),
                        Cell::Money(sign * l.taxable_paise),
                        Cell::Money(sign * l.cgst_paise),
                        Cell::Money(sign * l.sgst_paise),
                        Cell::Money(sign * l.igst_paise),
                        Cell::Money(sign * l.total_paise),
                    ];
                    if item_row >= 1_048_575 {
                        finish(&mut items, item_row, item_headers.len())?;
                        book.push_worksheet(items);
                        items_part += 1;
                        items = sheet(
                            &mut book,
                            &format!("Item Sales {items_part}"),
                            &item_headers,
                        )?;
                        item_row = 1;
                    }
                    write_row(&mut items, item_row, &row)?;
                    accumulate(&mut item_totals, &row)?;
                    item_csv.write_record(row.iter().map(Cell::csv))?;
                    item_row += 1;
                    if inv.kind == "SALE" || inv.kind == "SALE_RETURN" {
                        let p = products
                            .entry((l.sku.clone(), l.description.clone(), l.base_unit.clone()))
                            .or_default();
                        if sign > 0 {
                            p[0] += l.base_qty;
                        } else {
                            p[1] += l.base_qty;
                        }
                        p[2] += sign * l.taxable_paise;
                        p[3] += sign * l.total_paise;
                    }
                }
                if inv.kind == "SALE" || inv.kind == "SALE_RETURN" {
                    let d = daily.entry(inv.business_date.clone()).or_default();
                    if sign > 0 {
                        d[0] += inv.total_paise;
                    } else {
                        d[1] += inv.total_paise;
                    }
                    d[2] += sign * inv.taxable_paise;
                    d[3] += sign * (inv.cgst_paise + inv.sgst_paise + inv.igst_paise);
                }
                if let Some(job) = self.jobs.lock().unwrap().get_mut(jid) {
                    job.status["progress"] = json!((index + 1) * 85 / ids.len().max(1));
                    job.status["message"] =
                        json!(format!("Processed {} of {} bills", index + 1, ids.len()));
                }
            }
            reg_csv.flush()?;
            item_csv.flush()?;
            finish(&mut register, reg_row, headers.len())?;
            finish(&mut items, item_row, item_headers.len())?;
            let mut register_money = (8..17).collect::<Vec<usize>>();
            if filters.include_cost {
                register_money.extend([19, 20]);
            }
            write_totals(&mut register, reg_row, &register_totals, &register_money)?;
            write_totals(
                &mut items,
                item_row,
                &item_totals,
                &[14, 16, 17, 18, 19, 20],
            )?;
            book.push_worksheet(register);
            book.push_worksheet(items);
            let daily_headers = [
                "Date",
                "Sales INR",
                "Returns INR",
                "Net sales INR",
                "Net taxable INR",
                "Net tax INR",
            ];
            let mut daily_sheet = sheet(&mut book, "Daily Summary", &daily_headers)?;
            let mut daily_csv = csv::Writer::from_path(stage.join("daily-summary.csv"))?;
            daily_csv.write_record(daily_headers)?;
            let mut daily_totals = vec![0_i64; 6];
            for (index, (date, s)) in daily.iter().enumerate() {
                let row = vec![
                    Cell::Date(date.clone()),
                    Cell::Money(s[0]),
                    Cell::Money(s[1]),
                    Cell::Money(s[0] - s[1]),
                    Cell::Money(s[2]),
                    Cell::Money(s[3]),
                ];
                write_row(&mut daily_sheet, index as u32 + 1, &row)?;
                accumulate(&mut daily_totals, &row)?;
                daily_csv.write_record(row.iter().map(Cell::csv))?;
            }
            daily_csv.flush()?;
            finish(&mut daily_sheet, daily.len() as u32 + 1, 6)?;
            write_totals(
                &mut daily_sheet,
                daily.len() as u32 + 1,
                &daily_totals,
                &[1, 2, 3, 4, 5],
            )?;
            book.push_worksheet(daily_sheet);
            let product_headers = [
                "SKU",
                "Product",
                "Base unit",
                "Sold quantity",
                "Returned quantity",
                "Net quantity",
                "Net taxable INR",
                "Net sales INR",
            ];
            let mut product_sheet = sheet(&mut book, "Product Summary", &product_headers)?;
            let mut product_csv = csv::Writer::from_path(stage.join("product-summary.csv"))?;
            product_csv.write_record(product_headers)?;
            let mut product_totals = vec![0_i64; 8];
            for (index, ((sku, name, unit), s)) in products.iter().enumerate() {
                let row = vec![
                    Cell::Text(sku.clone()),
                    Cell::Text(name.clone()),
                    Cell::Text(unit.clone()),
                    Cell::Qty(s[0]),
                    Cell::Qty(s[1]),
                    Cell::Qty(s[0] - s[1]),
                    Cell::Money(s[2]),
                    Cell::Money(s[3]),
                ];
                write_row(&mut product_sheet, index as u32 + 1, &row)?;
                accumulate(&mut product_totals, &row)?;
                product_csv.write_record(row.iter().map(Cell::csv))?;
            }
            product_csv.flush()?;
            finish(&mut product_sheet, products.len() as u32 + 1, 8)?;
            write_totals(
                &mut product_sheet,
                products.len() as u32 + 1,
                &product_totals,
                &[6, 7],
            )?;
            book.push_worksheet(product_sheet);
            if cancel.load(Ordering::Relaxed) {
                return invalid("Export cancelled");
            }
            book.save(&xlsx)?;
            if kind == "CA_PACKAGE" {
                for (name, sql) in [
                    (
                        "payments",
                        "SELECT p.*,t.name party_name FROM payments p LEFT JOIN parties t ON t.id=p.party_id WHERE p.business_date BETWEEN ?1 AND ?2 ORDER BY p.business_date,p.created_at",
                    ),
                    (
                        "expenses",
                        "SELECT * FROM expenses WHERE business_date BETWEEN ?1 AND ?2 ORDER BY business_date,created_at",
                    ),
                    (
                        "journal",
                        "SELECT e.business_date,e.ref_kind,e.ref_id,e.narration,l.account_code,l.party_id,l.debit_paise,l.credit_paise FROM journal_entries e JOIN journal_lines l ON l.entry_id=e.id WHERE e.business_date BETWEEN ?1 AND ?2 ORDER BY e.created_at,e.id",
                    ),
                ] {
                    let values = db::rows(&conn, sql, params![filters.from_date, filters.to_date])?;
                    write_json_csv(&stage.join(format!("{name}.csv")), &values)?;
                }
                let previous:Option<String>=conn.query_row("SELECT id FROM export_runs WHERE kind='CA_PACKAGE' AND status='COMPLETE' AND from_date=?1 AND to_date=?2 AND filters=?3 ORDER BY created_at DESC LIMIT 1",params![filters.from_date,filters.to_date,serde_json::to_string(filters)?],|r|r.get(0)).optional()?;
                let mut changes = Vec::new();
                for (iid, fingerprint) in &documents {
                    let prior: Option<String> = if let Some(ref old) = previous {
                        conn.query_row("SELECT fingerprint FROM export_documents WHERE export_id=?1 AND invoice_id=?2",params![old,iid],|r|r.get(0)).optional()?
                    } else {
                        None
                    };
                    if prior.as_ref() != Some(fingerprint) {
                        changes.push(json!({"document_id":iid,"change":if prior.is_none(){"ADDED"}else{"RELATED_RECORDS_CHANGED"}}));
                    }
                }
                write_json_csv(&stage.join("changes-since-last-export.csv"), &changes)?;
                let manifest = json!({"format_version":1,"business":company,"period":{"from":filters.from_date,"to":filters.to_date},"filters":filters,"generated_at":generated,"document_count":documents.len(),"documents":documents.iter().map(|(id,fingerprint)|json!({"id":id,"fingerprint":fingerprint})).collect::<Vec<_>>(),"previous_export_id":previous,"warnings":warnings,"changes":changes,"scope":"Invoice filters apply to registers; payments, expenses, and journals include the entire business period for reconciliation.","filing_status":"Exported only; this does not establish GST filing or input-credit eligibility."});
                std::fs::write(
                    stage.join("manifest.json"),
                    serde_json::to_vec_pretty(&manifest)?,
                )?;
                std::fs::write(
                    stage.join("READ-ME.txt"),
                    "ShopLedger CA package\r\nOpen registers.xlsx for bill and item registers. The Bill PDF and Supplier attachments columns contain relative paths within this package. All amounts are INR unless the CSV column explicitly ends with _paise. Return rows carry negative signs in sales registers. Payments and expenses are separate period flows. Check manifest.json for missing documents, filters, and changes. Input GST is pending accountant review. Exporting is not filing.\r\n",
                )?;
            }
            let target = self.root.join("exports").join(&filename);
            let temporary = self
                .root
                .join("exports")
                .join(format!("{filename}.partial"));
            if kind == "SALES_XLSX" {
                std::fs::copy(xlsx, &temporary)?;
            } else {
                zip_folder(&stage, &temporary, cancel)?;
            }
            if cancel.load(Ordering::Relaxed) {
                let _ = std::fs::remove_file(&temporary);
                return invalid("Export cancelled");
            }
            std::fs::rename(temporary, &target)?;
            Ok((filename.clone(), documents))
        })();
        crate::files::cleanup_scratch(&self.root, &stage);
        if result.is_err() {
            let _ = std::fs::remove_file(
                self.root
                    .join("exports")
                    .join(format!("{filename}.partial")),
            );
        }
        result
    }
}
use rusqlite::OptionalExtension;
enum Cell {
    Text(String),
    Date(String),
    Money(i64),
    Qty(i64),
    Number(f64),
}
impl Cell {
    fn csv(&self) -> String {
        match self {
            Self::Text(s) => {
                if s.trim_start().starts_with(['=', '+', '-', '@', '\t', '\r']) {
                    format!("'{s}")
                } else {
                    s.clone()
                }
            }
            Self::Date(s) => s.clone(),
            Self::Money(n) => format!("{:.2}", *n as f64 / 100.0),
            Self::Qty(n) => format!("{:.4}", *n as f64 / 10000.0),
            Self::Number(n) => n.to_string(),
        }
    }
}
fn sheet(book: &mut Workbook, name: &str, headers: &[&str]) -> Result<Worksheet> {
    let mut s = book.new_worksheet_with_constant_memory()?;
    s.set_name(name)?;
    s.set_freeze_panes(1, 2)?;
    s.set_column_width(0, 20)?;
    s.set_column_width(1, 22)?;
    s.set_column_width(2, 20)?;
    for c in 3..headers.len() {
        s.set_column_width(c as u16, 22)?;
    }
    let f = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0x163A62))
        .set_font_color(Color::White);
    for (i, h) in headers.iter().enumerate() {
        s.write_string_with_format(0, i as u16, *h, &f)?;
    }
    Ok(s)
}
fn write_row(s: &mut Worksheet, row: u32, cells: &[Cell]) -> Result<()> {
    let money = Format::new().set_num_format("#,##0.00;[Red]-#,##0.00");
    let qty = Format::new().set_num_format("0.####");
    let date = Format::new().set_num_format("dd-mmm-yyyy");
    for (c, cell) in cells.iter().enumerate() {
        match cell {
            Cell::Text(v) => {
                s.write_string(row, c as u16, v)?;
            }
            Cell::Date(v) => {
                s.write_datetime_with_format(row, c as u16, validate_date(v)?, &date)?;
            }
            Cell::Money(v) => {
                s.write_number_with_format(row, c as u16, *v as f64 / 100.0, &money)?;
            }
            Cell::Qty(v) => {
                s.write_number_with_format(row, c as u16, *v as f64 / 10000.0, &qty)?;
            }
            Cell::Number(v) => {
                s.write_number(row, c as u16, *v)?;
            }
        }
    }
    Ok(())
}
fn accumulate(total: &mut [i64], cells: &[Cell]) -> Result<()> {
    for (i, cell) in cells.iter().enumerate() {
        if let Cell::Money(n) = cell {
            total[i] = total[i].checked_add(*n).ok_or_else(|| {
                Error::Validation(
                    "Export totals exceed the supported range; choose a shorter period".into(),
                )
            })?;
        }
    }
    Ok(())
}
fn write_totals(sheet: &mut Worksheet, row: u32, total: &[i64], columns: &[usize]) -> Result<()> {
    sheet.write_string_with_format(row, 0, "Grand total (all parts)", &Format::new().set_bold())?;
    let format = Format::new()
        .set_bold()
        .set_num_format("#,##0.00;[Red]-#,##0.00")
        .set_background_color(Color::RGB(0xEAF1FA));
    for col in columns {
        sheet.write_number_with_format(row, *col as u16, total[*col] as f64 / 100.0, &format)?;
    }
    Ok(())
}
fn finish(s: &mut Worksheet, rows: u32, columns: usize) -> Result<()> {
    if rows > 1 {
        s.autofilter(0, 0, rows - 1, columns as u16 - 1)?;
    }
    Ok(())
}
fn write_json_csv(path: &Path, values: &[Value]) -> Result<()> {
    let mut writer = csv::Writer::from_path(path)?;
    if let Some(first) = values.first() {
        let headers: Vec<_> = first.as_object().unwrap().keys().cloned().collect();
        writer.write_record(&headers)?;
        for row in values {
            writer.write_record(headers.iter().map(|h| {
                let v = &row[h];
                if let Some(s) = v.as_str() {
                    Cell::Text(s.into()).csv()
                } else if v.is_null() {
                    String::new()
                } else {
                    v.to_string()
                }
            }))?;
        }
    }
    writer.flush()?;
    Ok(())
}
fn zip_folder(source: &Path, target: &Path, cancel: &AtomicBool) -> Result<()> {
    let mut zip = ZipWriter::new(File::create(target)?);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    fn walk(
        zip: &mut ZipWriter<File>,
        root: &Path,
        dir: &Path,
        options: SimpleFileOptions,
        cancel: &AtomicBool,
    ) -> Result<()> {
        for entry in std::fs::read_dir(dir)? {
            if cancel.load(Ordering::Relaxed) {
                return invalid("Export cancelled");
            }
            let path = entry?.path();
            if path.is_dir() {
                walk(zip, root, &path, options, cancel)?;
            } else {
                let name = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                zip.start_file(name, options)?;
                let mut file = File::open(path)?;
                let mut buffer = [0_u8; 65536];
                loop {
                    let n = file.read(&mut buffer)?;
                    if n == 0 {
                        break;
                    }
                    zip.write_all(&buffer[..n])?;
                }
            }
        }
        Ok(())
    }
    walk(&mut zip, source, source, options, cancel)?;
    zip.finish()?;
    Ok(())
}
