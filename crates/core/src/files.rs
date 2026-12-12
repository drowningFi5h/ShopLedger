use crate::{
    Engine, adjust_stock, create_party, create_product, db, model::*, opening_balance, pdf,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use calamine::Reader;
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Cursor, Write},
    path::{Component, Path},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

impl Engine {
    pub(crate) fn add_attachment(
        &self,
        conn: &Connection,
        user: &User,
        p: &Value,
    ) -> Result<Value> {
        let iid = p["invoice_id"].as_str().unwrap_or("");
        db::invoice(conn, iid)?;
        let name = p["name"].as_str().unwrap_or("");
        required(name, "Attachment filename")?;
        let bytes = decode(p, 20 * 1024 * 1024)?;
        let (ext, mime) = if bytes.starts_with(b"%PDF-") {
            ("pdf", "application/pdf")
        } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            ("png", "image/png")
        } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            ("jpg", "image/jpeg")
        } else {
            return invalid("Attach a PDF, PNG, or JPEG file");
        };
        let aid = id();
        let stored = format!("{aid}.{ext}");
        let path = self.root.join("attachments").join(&stored);
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        let result = conn.execute(
            "INSERT INTO attachments VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                aid,
                iid,
                name,
                stored,
                mime,
                hash(&bytes),
                bytes.len() as i64,
                user.id,
                now()
            ],
        );
        if let Err(e) = result {
            let _ = std::fs::remove_file(path);
            return Err(e.into());
        }
        db::audit(
            conn,
            user,
            "ATTACHMENT_ADDED",
            &aid,
            &json!({"invoice_id":iid,"sha256":hash(&bytes),"name":name}),
        )?;
        Ok(json!({"id":aid}))
    }
    pub(crate) fn file_command(&self, command: &str, user: &User, p: Value) -> Result<Value> {
        match command {
            "file_read" | "file_save" | "file_info" => {
                let (filename, mime, bytes) = self.read_file(user, &p)?;
                if command == "file_info" {
                    return Ok(json!({"filename":filename,"mime":mime,"size":bytes.len()}));
                }
                if command == "file_save" {
                    let destination = p["destination"]
                        .as_str()
                        .ok_or_else(|| Error::Validation("Choose a destination".into()))?;
                    let target = Path::new(destination);
                    if !target.is_absolute() {
                        return invalid("Choose an absolute destination path");
                    }
                    let app_root = self.root.canonicalize()?;
                    if target
                        .parent()
                        .and_then(|p| p.canonicalize().ok())
                        .is_some_and(|p| p.starts_with(&app_root))
                    {
                        return invalid("Save outside the app's managed data directory");
                    }
                    std::fs::write(target, bytes)?;
                    Ok(json!({"saved":true,"filename":filename}))
                } else {
                    Ok(
                        json!({"filename":filename,"mime":mime,"data_base64":STANDARD.encode(bytes)}),
                    )
                }
            }
            "backup_create" => {
                user.permit("settings")?;
                let pass = p["password"].as_str().unwrap_or("");
                if !pass.is_empty() && pass.len() < 8 {
                    return invalid("Use at least eight characters for the backup passphrase");
                }
                self.create_backup(user, pass, false)
            }
            "backup_preview" | "backup_restore" => {
                user.permit("settings")?;
                let pass = p["password"].as_str().unwrap_or("");
                let bytes = decode(&p, 256 * 1024 * 1024)?;
                let stage = self.root.join("scratch").join(format!("restore-{}", id()));
                std::fs::create_dir_all(&stage)?;
                let outcome = (|| {
                    let manifest = unpack_backup(&bytes, pass, &stage)?;
                    let dbpath = stage.join("company.sqlite3");
                    let check = Connection::open(&dbpath)?;
                    let integrity: String =
                        check.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
                    let version: i64 = check.query_row("PRAGMA user_version", [], |r| r.get(0))?;
                    if integrity != "ok" || version != 1 {
                        return invalid(
                            "Backup database is damaged or needs a different app version",
                        );
                    }
                    let company = db::company(&check)?;
                    let count: i64 = check.query_row(
                        "SELECT count(*) FROM invoices WHERE status='POSTED'",
                        [],
                        |r| r.get(0),
                    )?;
                    let fk = db::rows(&check, "PRAGMA foreign_key_check", [])?;
                    if !fk.is_empty() {
                        return invalid("Backup has broken database references");
                    }
                    let attachment_rows =
                        db::rows(&check, "SELECT stored_name,sha256 FROM attachments", [])?;
                    for a in attachment_rows {
                        let path = stage
                            .join("attachments")
                            .join(a["stored_name"].as_str().unwrap_or(""));
                        let contents = std::fs::read(path)?;
                        if hash(&contents) != a["sha256"].as_str().unwrap_or("") {
                            return invalid("An attachment in the backup failed verification");
                        }
                    }
                    drop(check);
                    if command == "backup_preview" {
                        return Ok(
                            json!({"company":company,"documents":count,"created_at":manifest["created_at"],"verified":true,"backup_sha256":hash(&bytes)}),
                        );
                    }
                    if p["confirm_company_name"].as_str() != Some(company.name.as_str())
                        || p["verified_sha256"].as_str() != Some(hash(&bytes).as_str())
                    {
                        return invalid(
                            "Preview this backup, then type its shop name to confirm restoration",
                        );
                    }
                    if self
                        .jobs
                        .lock()
                        .unwrap()
                        .values()
                        .any(|j| j.status["state"] == "running")
                    {
                        return invalid("Wait for running exports to finish before restoring");
                    }
                    // Independent safety copy remains available even if restore is interrupted.
                    self.create_backup(user, "", false)?;
                    let mut conn = self.conn.lock().unwrap();
                    let existing = db::company(&conn)?;
                    if existing.id != company.id
                        && p["allow_different_company"].as_bool() != Some(true)
                    {
                        return invalid(
                            "This is another shop's backup. Explicitly allow replacing this shop before restoring.",
                        );
                    }
                    // Publish immutable attachment files first; extra files are harmless after a rollback.
                    let attachment_dir = stage.join("attachments");
                    if attachment_dir.exists() {
                        for entry in std::fs::read_dir(attachment_dir)? {
                            let path = entry?.path();
                            let target = self
                                .root
                                .join("attachments")
                                .join(path.file_name().unwrap());
                            if !target.exists()
                                || hash(&std::fs::read(&path)?) != hash(&std::fs::read(&target)?)
                            {
                                std::fs::copy(path, target)?;
                            }
                        }
                    }
                    let source = Connection::open(&dbpath)?;
                    let backup = rusqlite::backup::Backup::new(&source, &mut conn)?;
                    backup.run_to_completion(128, std::time::Duration::from_millis(2), None)?;
                    drop(backup);
                    conn.execute_batch(
                        "PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;",
                    )?;
                    self.sessions.lock().unwrap().clear();
                    self.jobs.lock().unwrap().clear();
                    Ok(json!({"restored":true,"sign_in_required":true}))
                })();
                cleanup_scratch(&self.root, &stage);
                outcome
            }
            _ => invalid("Unknown file operation"),
        }
    }
    pub fn read_file(&self, user: &User, p: &Value) -> Result<(String, String, Vec<u8>)> {
        let kind = p["kind"].as_str().unwrap_or("");
        let fid = p["id"].as_str().unwrap_or("");
        match kind {
            "invoice" => {
                user.permit("print")?;
                let conn = self.conn.lock().unwrap();
                let inv = db::invoice(&conn, fid)?;
                if inv.kind.starts_with("PURCHASE") {
                    user.permit("purchase")?;
                }
                Ok((
                    format!("{}.pdf", inv.number.replace('/', "-")),
                    "application/pdf".into(),
                    pdf::invoice(&inv, p["thermal"].as_bool().unwrap_or(false))?,
                ))
            }
            "attachment" => {
                user.permit("read")?;
                let conn = self.conn.lock().unwrap();
                let record = db::rows(&conn, "SELECT * FROM attachments WHERE id=?1", [fid])?
                    .into_iter()
                    .next()
                    .ok_or_else(|| Error::Validation("Attachment not found".into()))?;
                let invoice_kind: String = conn.query_row(
                    "SELECT kind FROM invoices WHERE id=?1",
                    [record["invoice_id"].as_str().unwrap_or("")],
                    |r| r.get(0),
                )?;
                if invoice_kind.starts_with("PURCHASE") {
                    user.permit("purchase")?;
                }
                let bytes = std::fs::read(
                    self.root
                        .join("attachments")
                        .join(record["stored_name"].as_str().unwrap_or("")),
                )?;
                if hash(&bytes) != record["sha256"].as_str().unwrap_or("") {
                    return invalid("Attachment integrity check failed");
                }
                Ok((
                    record["original_name"]
                        .as_str()
                        .unwrap_or("bill.pdf")
                        .into(),
                    record["mime"]
                        .as_str()
                        .unwrap_or("application/octet-stream")
                        .into(),
                    bytes,
                ))
            }
            "export" => {
                user.permit("export")?;
                let conn = self.conn.lock().unwrap();
                let record = db::rows(
                    &conn,
                    "SELECT file_name,sha256 FROM export_runs WHERE id=?1 AND status='COMPLETE'",
                    [fid],
                )?
                .into_iter()
                .next()
                .ok_or_else(|| Error::Validation("Completed export not found".into()))?;
                let name = record["file_name"].as_str().unwrap_or("");
                let bytes=std::fs::read(self.root.join("exports").join(name)).map_err(|_|Error::Validation("Export file is unavailable after restore. Generate it again from the restored records.".into()))?;
                if hash(&bytes) != record["sha256"].as_str().unwrap_or("") {
                    return invalid("Export checksum verification failed");
                }
                Ok((
                    name.into(),
                    if name.ends_with("xlsx") {
                        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
                    } else {
                        "application/zip"
                    }
                    .into(),
                    bytes,
                ))
            }
            "backup" => {
                user.permit("settings")?;
                if fid.contains(['/', '\\'])
                    || !fid.starts_with("backup-")
                    || !fid.ends_with(".zip")
                {
                    return invalid("Invalid backup ID");
                }
                let bytes = std::fs::read(self.root.join("backups").join(fid))?;
                Ok((fid.into(), "application/zip".into(), bytes))
            }
            _ => invalid("Unknown file type"),
        }
    }
    pub(crate) fn create_backup(
        &self,
        user: &User,
        password: &str,
        automatic: bool,
    ) -> Result<Value> {
        let bid = id();
        let filename = format!("backup-{}.zip", bid);
        let snapshot = self.root.join("scratch").join(format!("backup-{bid}.db"));
        let (company, attachments) = {
            let conn = self.conn.lock().unwrap();
            let c = db::company(&conn)?;
            db::snapshot(&conn, &snapshot)?;
            (
                c,
                db::rows(
                    &conn,
                    "SELECT stored_name,sha256 FROM attachments ORDER BY id",
                    [],
                )?,
            )
        };
        let target = self.root.join("backups").join(&filename);
        let partial = self
            .root
            .join("backups")
            .join(format!("{filename}.partial"));
        let result = (|| {
            let mut writer = ZipWriter::new(File::create(&partial)?);
            let options =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            let options = if password.is_empty() {
                options
            } else {
                options.with_aes_encryption(zip::AesMode::Aes256, password)
            };
            let dbbytes = std::fs::read(&snapshot)?;
            let mut hashes = serde_json::Map::new();
            hashes.insert("company.sqlite3".into(), json!(hash(&dbbytes)));
            writer.start_file("company.sqlite3", options)?;
            writer.write_all(&dbbytes)?;
            for a in &attachments {
                let stored = a["stored_name"].as_str().unwrap_or("");
                let bytes = std::fs::read(self.root.join("attachments").join(stored))?;
                let digest = hash(&bytes);
                if digest != a["sha256"].as_str().unwrap_or("") {
                    return invalid("An attachment failed verification; backup was not published");
                }
                let name = format!("attachments/{stored}");
                hashes.insert(name.clone(), json!(digest));
                writer.start_file(name, options)?;
                writer.write_all(&bytes)?;
            }
            let manifest = json!({"version":1,"created_at":now(),"company_id":company.id,"company_name":company.name,"encrypted":!password.is_empty(),"automatic":automatic,"files":hashes});
            writer.start_file("manifest.json", options)?;
            writer.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
            writer.finish()?.sync_all()?;
            // Verify every entry and checksum before publishing.
            let verify = self.root.join("scratch").join(format!("verify-{bid}"));
            std::fs::create_dir_all(&verify)?;
            let verification = unpack_backup(&std::fs::read(&partial)?, password, &verify);
            cleanup_scratch(&self.root, &verify);
            verification?;
            std::fs::rename(&partial, &target)?;
            let conn = self.conn.lock().unwrap();
            db::audit(
                &conn,
                user,
                "BACKUP_CREATED",
                &bid,
                &json!({"filename":filename,"encrypted":!password.is_empty(),"automatic":automatic}),
            )?;
            Ok(
                json!({"id":filename,"file_name":filename,"encrypted":!password.is_empty(),"verified":true}),
            )
        })();
        let _ = std::fs::remove_file(snapshot);
        if result.is_err() {
            let _ = std::fs::remove_file(partial);
        }
        result
    }
    pub fn automatic_backup(&self) -> Result<()> {
        let user = {
            let conn = self.conn.lock().unwrap();
            let record = db::rows(
                &conn,
                "SELECT id,name,username,role FROM users WHERE role='OWNER' AND active=1 LIMIT 1",
                [],
            )?;
            if record.is_empty() {
                return Ok(());
            }
            serde_json::from_value::<User>(record[0].clone())?
        };
        let fresh = std::fs::read_dir(self.root.join("backups"))?
            .filter_map(|e| e.ok())
            .any(|e| {
                e.file_name().to_string_lossy().ends_with(".zip")
                    && e.metadata()
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .and_then(|m| m.elapsed().ok())
                        .is_some_and(|age| age < std::time::Duration::from_secs(86400))
            });
        if !fresh {
            self.create_backup(&user, "", true)?;
        }
        Ok(())
    }
    pub(crate) fn backup_list(&self) -> Result<Vec<Value>> {
        let mut list = Vec::new();
        for entry in std::fs::read_dir(self.root.join("backups"))? {
            let e = entry?;
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".zip") {
                continue;
            }
            let m = e.metadata()?;
            list.push(json!({"id":name,"size":m.len(),"modified":m.modified().ok().map(chrono::DateTime::<chrono::Utc>::from).map(|d|d.to_rfc3339())}));
        }
        list.sort_by(|a, b| b["id"].as_str().cmp(&a["id"].as_str()));
        list.truncate(30);
        Ok(list)
    }
    pub(crate) fn import_preview(
        &self,
        conn: &Connection,
        user: &User,
        p: &Value,
    ) -> Result<Value> {
        let records = import_records(p)?;
        let tx = conn.unchecked_transaction()?;
        let mut result = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (index, row) in records.iter().enumerate() {
            tx.execute_batch("SAVEPOINT preview_row")?;
            let outcome = import_row(&tx, user, p, row);
            let mut error = outcome.err().map(|e| e.to_string());
            if p["kind"] == "PRODUCTS" {
                let sku = row.get("sku").cloned().unwrap_or_default();
                if !seen.insert(sku) {
                    error = Some("Duplicate SKU within this import".into());
                }
            }
            tx.execute_batch("ROLLBACK TO preview_row; RELEASE preview_row")?;
            result.push(json!({"row":index+2,"data":row,"error":error}));
        }
        tx.rollback()?;
        Ok(
            json!({"rows":result,"valid":result.iter().all(|r|r["error"].is_null()),"count":result.len(),"sha256":hash(serde_json::to_string(p)?.as_bytes())}),
        )
    }
    pub(crate) fn import_commit(&self, conn: &Connection, user: &User, p: &Value) -> Result<Value> {
        let records = import_records(p)?;
        if records.is_empty() {
            return invalid("The import has no data rows");
        }
        for (index, row) in records.iter().enumerate() {
            import_row(conn, user, p, row).map_err(|e| {
                Error::Validation(format!("Row {}: {e}. Nothing was imported.", index + 2))
            })?;
        }
        Ok(json!({"imported":records.len()}))
    }
}
pub(crate) fn cleanup_scratch(root: &Path, path: &Path) {
    if let (Ok(scratch), Ok(target)) = (root.join("scratch").canonicalize(), path.canonicalize())
        && target.starts_with(&scratch)
        && target != scratch
    {
        let _ = std::fs::remove_dir_all(target);
    }
}
fn decode(p: &Value, limit: usize) -> Result<Vec<u8>> {
    let encoded = p["data_base64"].as_str().unwrap_or("");
    if encoded.len() > limit * 4 / 3 + 8 {
        return invalid("File exceeds the supported size");
    }
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|_| Error::Validation("File encoding is invalid".into()))?;
    if bytes.is_empty() || bytes.len() > limit {
        return invalid("File is empty or exceeds the supported size");
    }
    Ok(bytes)
}
fn unpack_backup(bytes: &[u8], password: &str, target: &Path) -> Result<Value> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    if archive.len() > 100_000 {
        return invalid("Backup contains too many entries");
    }
    let mut names = Vec::new();
    let mut total = 0_u64;
    for i in 0..archive.len() {
        let mut file = archive
            .by_index_decrypt(i, password.as_bytes())
            .map_err(|_| {
                Error::Validation("Backup passphrase is incorrect or archive is damaged".into())
            })?;
        let enclosed = file
            .enclosed_name()
            .ok_or_else(|| Error::Validation("Backup contains an unsafe path".into()))?;
        if enclosed
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        {
            return invalid("Backup path is invalid");
        }
        let name = enclosed.to_string_lossy().replace('\\', "/");
        if name != "manifest.json" && name != "company.sqlite3" && !name.starts_with("attachments/")
        {
            return invalid("Unexpected file in backup");
        }
        if names.contains(&name) {
            return invalid("Duplicate file in backup");
        }
        total = total
            .checked_add(file.size())
            .ok_or_else(|| Error::Validation("Backup too large".into()))?;
        if total > 2 * 1024 * 1024 * 1024 {
            return invalid("Expanded backup exceeds 2 GB");
        }
        let path = target.join(&enclosed);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = File::create(path)?;
        std::io::copy(&mut file, &mut out)?;
        names.push(name);
    }
    let manifest: Value = serde_json::from_slice(&std::fs::read(target.join("manifest.json"))?)?;
    if manifest["version"] != 1 {
        return invalid("Unsupported backup format");
    }
    let files = manifest["files"]
        .as_object()
        .ok_or_else(|| Error::Validation("Backup manifest is incomplete".into()))?;
    for (name, digest) in files {
        if !names.contains(name) {
            return invalid("Backup is missing a file");
        }
        let path = target.join(name);
        let bytes = std::fs::read(path)?;
        if hash(&bytes) != digest.as_str().unwrap_or("") {
            return invalid("Backup checksum does not match");
        }
    }
    if !files.contains_key("company.sqlite3") {
        return invalid("Backup does not contain a database");
    }
    Ok(manifest)
}
fn import_records(p: &Value) -> Result<Vec<std::collections::BTreeMap<String, String>>> {
    let bytes = decode(p, 20 * 1024 * 1024)?;
    let filename = p["name"].as_str().unwrap_or("import.csv").to_lowercase();
    let mut result = Vec::new();
    if filename.ends_with(".xlsx") {
        let mut workbook =
            calamine::open_workbook_auto_from_rs(Cursor::new(bytes)).map_err(|_| {
                Error::Validation(
                    "Cannot read this workbook; use an .xlsx or UTF-8 CSV file".into(),
                )
            })?;
        let range = workbook
            .worksheet_range_at(0)
            .ok_or_else(|| Error::Validation("Workbook has no worksheet".into()))?
            .map_err(|e| Error::Validation(e.to_string()))?;
        let mut rows = range.rows();
        let headers = rows
            .next()
            .ok_or_else(|| Error::Validation("Workbook is empty".into()))?
            .iter()
            .map(|v| v.to_string().trim().to_lowercase())
            .collect::<Vec<_>>();
        for cells in rows {
            if cells.iter().all(|v| v.to_string().trim().is_empty()) {
                continue;
            }
            let record = headers
                .iter()
                .enumerate()
                .map(|(i, h)| {
                    (
                        h.clone(),
                        cells
                            .get(i)
                            .map(ToString::to_string)
                            .unwrap_or_default()
                            .trim()
                            .to_owned(),
                    )
                })
                .collect();
            result.push(record);
        }
    } else if filename.ends_with(".csv") {
        let mut reader = csv::ReaderBuilder::new()
            .trim(csv::Trim::All)
            .from_reader(bytes.as_slice());
        let headers = reader
            .headers()?
            .iter()
            .map(|h| h.trim_start_matches('\u{feff}').trim().to_lowercase())
            .collect::<Vec<_>>();
        for row in reader.records() {
            let row = row?;
            if row.iter().all(str::is_empty) {
                continue;
            }
            result.push(
                headers
                    .iter()
                    .cloned()
                    .zip(row.iter().map(str::to_owned))
                    .collect(),
            );
        }
    } else {
        return invalid("Choose .xlsx or UTF-8 .csv");
    }
    if result.len() > 10000 {
        return invalid("Import up to 10,000 rows at a time");
    }
    Ok(result)
}
fn decimal(value: &str, scale: u32) -> Result<i64> {
    if value.trim().is_empty() {
        return Ok(0);
    }
    let negative = value.starts_with('-');
    let value = value.trim_start_matches('-');
    let pieces = value.split('.').collect::<Vec<_>>();
    if pieces.len() > 2 || pieces[0].is_empty() || !pieces[0].bytes().all(|b| b.is_ascii_digit()) {
        return invalid("Enter plain decimal numbers without currency symbols or commas");
    }
    let fraction = pieces.get(1).copied().unwrap_or("");
    if fraction.len() > scale as usize || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return invalid(format!("Use at most {scale} decimal places"));
    }
    let whole = pieces[0]
        .parse::<i128>()
        .map_err(|_| Error::Validation("Number too large".into()))?;
    let fraction = if fraction.is_empty() {
        0
    } else {
        fraction
            .parse::<i128>()
            .map_err(|_| Error::Validation("Invalid number".into()))?
            * 10_i128.pow(scale - fraction.len() as u32)
    };
    let n = whole * 10_i128.pow(scale) + fraction;
    i64::try_from(if negative { -n } else { n })
        .map_err(|_| Error::Validation("Number too large".into()))
}
fn import_row(
    conn: &Connection,
    user: &User,
    p: &Value,
    row: &std::collections::BTreeMap<String, String>,
) -> Result<()> {
    let get = |key: &str| row.get(key).map(String::as_str).unwrap_or("");
    let date = p["business_date"].as_str().unwrap_or("");
    match p["kind"].as_str() {
        Some("PRODUCTS") => {
            let product = ProductInput {
                sku: get("sku").into(),
                name: get("name").into(),
                barcode: get("barcode").into(),
                category: get("category").into(),
                hsn: get("hsn").into(),
                base_unit: get("base_unit").into(),
                precision: if get("precision").is_empty() {
                    0
                } else {
                    get("precision")
                        .parse()
                        .map_err(|_| Error::Validation("Invalid precision".into()))?
                },
                gst_bps: decimal(get("gst_percent"), 2)?,
                tax_category: if get("tax_category").is_empty() {
                    "TAXABLE"
                } else {
                    get("tax_category")
                }
                .into(),
                inclusive: match get("tax_inclusive").to_ascii_lowercase().as_str() {
                    "" | "true" | "1" | "yes" => true,
                    "false" | "0" | "no" => false,
                    _ => return invalid("tax_inclusive must be TRUE/FALSE, YES/NO, or 1/0"),
                },
                retail_paise: decimal(get("retail_rupees"), 2)?,
                wholesale_paise: decimal(
                    if get("wholesale_rupees").is_empty() {
                        get("retail_rupees")
                    } else {
                        get("wholesale_rupees")
                    },
                    2,
                )?,
                low_stock_qty: decimal(get("low_stock_qty"), 4)?,
                secondary_unit: get("secondary_unit").into(),
                secondary_factor: decimal(get("secondary_factor"), 4)?,
            };
            let created = create_product(conn, user, &product)?;
            let qty = decimal(get("opening_qty"), 4)?;
            let value = decimal(get("opening_value_rupees"), 2)?;
            if qty < 0 || value < 0 || qty == 0 && value != 0 {
                return invalid("Opening stock quantity/value must be nonnegative and consistent");
            }
            if qty > 0 {
                adjust_stock(
                    conn,
                    user,
                    &json!({"product_id":created["id"],"qty_delta":qty,"value_paise":value,"business_date":date,"reason":"Imported opening stock","opening":true}),
                )?;
            }
        }
        Some("PARTIES") => {
            let party = PartyInput {
                name: get("name").into(),
                kind: get("kind").into(),
                phone: get("phone").into(),
                gstin: get("gstin").into(),
                state_code: get("state_code").into(),
                address: get("address").into(),
                price_tier: if get("price_tier").is_empty() {
                    "RETAIL"
                } else {
                    get("price_tier")
                }
                .into(),
                tax_regime: if get("tax_regime").is_empty() {
                    "UNREGISTERED"
                } else {
                    get("tax_regime")
                }
                .into(),
            };
            let created = create_party(conn, user, &party)?;
            for (key, account) in [
                ("opening_receivable_rupees", "AR"),
                ("opening_payable_rupees", "AP"),
            ] {
                let amount = decimal(get(key), 2)?;
                if amount < 0 {
                    return invalid("Use positive opening balances; record advances separately");
                }
                if amount > 0 {
                    opening_balance(
                        conn,
                        user,
                        &json!({"party_id":created["id"],"account":account,"amount_paise":amount,"business_date":date}),
                    )?;
                }
            }
        }
        _ => return invalid("Choose PRODUCTS or PARTIES import"),
    }
    Ok(())
}
