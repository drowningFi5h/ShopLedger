pub mod db;
mod files;
pub mod model;
mod pdf;
mod reports;
mod trading;

use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use model::*;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::AtomicBool},
    time::{Duration, Instant},
};

pub struct Engine {
    pub root: PathBuf,
    pub(crate) conn: Mutex<Connection>,
    sessions: Mutex<HashMap<String, (User, Instant)>>,
    failures: Mutex<HashMap<String, (u32, Instant)>>,
    pub(crate) jobs: Mutex<HashMap<String, Job>>,
}
pub(crate) struct Job {
    pub status: Value,
    pub cancel: Arc<AtomicBool>,
    pub actor_id: String,
}
impl Engine {
    pub fn open(root: impl AsRef<Path>) -> Result<Arc<Self>> {
        let root = root.as_ref().to_path_buf();
        for directory in ["attachments", "exports", "backups", "scratch"] {
            std::fs::create_dir_all(root.join(directory))?;
        }
        let mut conn = db::connect(&root.join("company.sqlite3"))?;
        db::migrate(&mut conn, &root)?;
        conn.execute(
            "UPDATE export_runs SET status='FAILED' WHERE status='RUNNING'",
            [],
        )?;
        let engine = Arc::new(Self {
            root,
            conn: Mutex::new(conn),
            sessions: Mutex::new(HashMap::new()),
            failures: Mutex::new(HashMap::new()),
            jobs: Mutex::new(HashMap::new()),
        });
        Ok(engine)
    }
    fn user(&self, token: &str) -> Result<User> {
        let mut sessions = self.sessions.lock().unwrap();
        sessions.retain(|_, (_, expiry)| *expiry > Instant::now());
        sessions
            .get(token)
            .map(|(u, _)| u.clone())
            .ok_or(Error::Unauthorized)
    }
    pub fn execute(self: &Arc<Self>, command: &str, payload: Value, token: &str) -> Result<Value> {
        if command == "bootstrap" {
            let conn = self.conn.lock().unwrap();
            let count: i64 = conn.query_row("SELECT count(*) FROM company", [], |r| r.get(0))?;
            return Ok(
                json!({"configured":count>0,"company":if count>0{Some(db::company(&conn)?)}else{None},"version":env!("CARGO_PKG_VERSION")}),
            );
        }
        if command == "setup" {
            return self.setup(payload);
        }
        if command == "login" {
            return self.login(payload);
        }
        let user = self.user(token)?;
        if command == "logout" {
            self.sessions.lock().unwrap().remove(token);
            return Ok(json!({"ok":true}));
        }
        if command == "export_start" {
            user.permit("export")?;
            return self.start_export(&user, payload);
        }
        if command == "export_status" || command == "export_cancel" {
            user.permit("export")?;
            let jid = payload["id"].as_str().unwrap_or("");
            let jobs = self.jobs.lock().unwrap();
            let job = jobs.get(jid).ok_or_else(|| {
                Error::Validation("Export job not found; see export history".into())
            })?;
            if job.actor_id != user.id && user.role != "OWNER" {
                return Err(Error::Forbidden);
            }
            if command == "export_cancel" {
                job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            return Ok(job.status.clone());
        }
        if matches!(
            command,
            "backup_create"
                | "backup_preview"
                | "backup_restore"
                | "file_read"
                | "file_save"
                | "file_info"
        ) {
            return self.file_command(command, &user, payload);
        }
        user.permit("read")?;
        let mut conn = self.conn.lock().unwrap();
        match command {
            "me" => Ok(json!(user)),
            "request_status" => {
                let key = payload["key"].as_str().unwrap_or("");
                let found: Option<(String, String, String)> = conn
                    .query_row(
                        "SELECT actor_id,command,response FROM idempotency WHERE key=?1",
                        [key],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?;
                if let Some((actor, command, response)) = found {
                    if actor != user.id {
                        return Err(Error::Forbidden);
                    }
                    let mut value: Value = serde_json::from_str(&response)?;
                    if value["kind"]
                        .as_str()
                        .is_some_and(|k| k.starts_with("PURCHASE"))
                    {
                        user.permit("purchase")?;
                    }
                    if user.permit("cost").is_err()
                        && let Some(lines) = value["lines"].as_array_mut()
                    {
                        for line in lines {
                            line.as_object_mut().unwrap().remove("cost_paise");
                        }
                    }
                    Ok(json!({"found":true,"command":command,"response":value}))
                } else {
                    Ok(json!({"found":false}))
                }
            }
            "products" => db::products(
                &conn,
                payload["query"].as_str().unwrap_or(""),
                payload["page"].as_i64().unwrap_or(0),
                user.permit("cost").is_ok(),
            ),
            "product" => db::product(
                &conn,
                payload["id"].as_str().unwrap_or(""),
                user.permit("cost").is_ok(),
            ),
            "parties" => db::parties(&conn),
            "users" => {
                user.permit("export")?;
                Ok(json!(db::rows(
                    &conn,
                    "SELECT id,name,username,role,active FROM users ORDER BY name",
                    []
                )?))
            }
            "categories" => Ok(json!(db::rows(
                &conn,
                "SELECT DISTINCT category FROM products WHERE category!='' ORDER BY category",
                []
            )?)),
            "quote" => {
                let input: InvoiceInput = serde_json::from_value(payload)?;
                let mut value = serde_json::to_value(trading::calculate(&conn, &user, &input)?)?;
                if user.permit("cost").is_err() {
                    for line in value["lines"].as_array_mut().unwrap() {
                        line.as_object_mut().unwrap().remove("cost_paise");
                    }
                }
                Ok(value)
            }
            "invoice" => {
                let mut value = serde_json::to_value(db::invoice(
                    &conn,
                    payload["id"].as_str().unwrap_or(""),
                )?)?;
                if value["kind"]
                    .as_str()
                    .is_some_and(|k| k.starts_with("PURCHASE"))
                {
                    user.permit("purchase")?;
                }
                if user.permit("cost").is_err() {
                    for line in value["lines"].as_array_mut().unwrap() {
                        line.as_object_mut().unwrap().remove("cost_paise");
                    }
                }
                value["attachments"] = json!(db::rows(
                    &conn,
                    "SELECT id,original_name,mime,size,created_at FROM attachments WHERE invoice_id=?1",
                    [payload["id"].as_str().unwrap_or("")]
                )?);
                for line in value["lines"].as_array_mut().unwrap() {
                    let used:i64=conn.query_row("SELECT coalesce(sum(base_qty),0) FROM invoice_items WHERE original_line_id=?1",[line["id"].as_str().unwrap_or("")],|r|r.get(0))?;
                    line["returnable_base_qty"] =
                        json!(line["base_qty"].as_i64().unwrap_or(0) - used);
                }
                Ok(value)
            }
            "invoices" => self.invoice_list(&conn, &payload, &user),
            "dashboard" => self.dashboard(&conn, &user, &payload),
            "money" => {
                user.permit("expense")?;
                Ok(
                    json!({"payments":db::rows(&conn,"SELECT p.*,coalesce(t.name,'Walk-in customer') party_name,coalesce((SELECT sum(amount_paise) FROM payment_allocations WHERE payment_id=p.id),0) allocated_paise FROM payments p LEFT JOIN parties t ON t.id=p.party_id ORDER BY p.created_at DESC LIMIT 100",[])?,"expenses":db::rows(&conn,"SELECT * FROM expenses ORDER BY created_at DESC LIMIT 100",[])?}),
                )
            }
            "cash_book" => {
                user.permit("expense")?;
                let date = payload["date"].as_str().unwrap_or("");
                validate_date(date)?;
                let expected:i64=conn.query_row("SELECT coalesce(sum(l.debit_paise-l.credit_paise),0) FROM journal_lines l JOIN journal_entries e ON e.id=l.entry_id WHERE l.account_code='CASH' AND e.business_date<=?1",[date],|r|r.get(0))?;
                Ok(
                    json!({"expected_paise":expected,"counts":db::rows(&conn,"SELECT id,created_at,payload FROM audit_logs WHERE action='CASH_COUNT_RECORDED' AND entity_id=?1 ORDER BY seq DESC LIMIT 20",[date])?}),
                )
            }
            "ledger" => {
                user.permit("export")?;
                let pid = payload["party_id"].as_str().unwrap_or("");
                Ok(json!(db::rows(
                    &conn,
                    "SELECT e.business_date,e.ref_kind,e.ref_id,e.narration,l.account_code,l.debit_paise,l.credit_paise FROM journal_lines l JOIN journal_entries e ON e.id=l.entry_id WHERE (?1='' OR l.party_id=?1) ORDER BY e.created_at DESC,e.id LIMIT 500",
                    [pid]
                )?))
            }
            "trial_balance" => {
                user.permit("export")?;
                Ok(json!(db::rows(
                    &conn,
                    "SELECT a.code,a.name,a.kind,coalesce(sum(l.debit_paise),0) debit_paise,coalesce(sum(l.credit_paise),0) credit_paise FROM accounts a LEFT JOIN journal_lines l ON l.account_code=a.code GROUP BY a.code ORDER BY a.code",
                    []
                )?))
            }
            "drafts" => Ok(json!(db::rows(
                &conn,
                "SELECT id,payload,updated_at FROM drafts WHERE created_by=?1 ORDER BY updated_at DESC",
                [&user.id]
            )?)),
            "settings" => {
                user.permit("settings")?;
                Ok(
                    json!({"company":db::company(&conn)?,"lock_date":conn.query_row("SELECT value FROM settings WHERE key='lock_date'",[],|r|r.get::<_,String>(0)).optional()?,"tax_profiles":db::rows(&conn,"SELECT * FROM tax_profiles ORDER BY effective_from",[])?,"backups":self.backup_list()?}),
                )
            }
            "export_history" => {
                user.permit("export")?;
                Ok(json!(db::rows(
                    &conn,
                    "SELECT * FROM export_runs ORDER BY created_at DESC LIMIT 100",
                    []
                )?))
            }
            "integrity" => {
                user.permit("settings")?;
                self.integrity(&conn)
            }
            "import_preview" => {
                user.permit("settings")?;
                self.import_preview(&conn, &user, &payload)
            }
            _ => {
                let tx =
                    conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                let key = payload["key"].as_str().ok_or_else(|| {
                    Error::Validation("A request key is required for safe retries".into())
                })?;
                if key.len() < 8 || key.len() > 128 {
                    return invalid("Invalid request key");
                }
                // Never persist a fast password verifier alongside the Argon2 hash.
                let mut fingerprint_payload = payload.clone();
                if command == "create_user" {
                    fingerprint_payload
                        .as_object_mut()
                        .unwrap()
                        .remove("password");
                }
                let digest = hash(serde_json::to_string(&fingerprint_payload)?.as_bytes());
                let existing:Option<(String,String,String,String)>=tx.query_row("SELECT actor_id,command,payload_hash,response FROM idempotency WHERE key=?1",[key],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
                if let Some((actor, cmd, old_digest, response)) = existing {
                    if actor != user.id || cmd != command || digest != old_digest {
                        return invalid(
                            "This request key was already used for a different operation",
                        );
                    }
                    return Ok(serde_json::from_str(&response)?);
                }
                let mut response = self.mutate(&tx, &user, command, &payload)?;
                if command == "post_invoice" && user.permit("cost").is_err() {
                    for l in response["lines"].as_array_mut().unwrap() {
                        l.as_object_mut().unwrap().remove("cost_paise");
                    }
                }
                tx.execute(
                    "INSERT INTO idempotency VALUES(?1,?2,?3,?4,?5,?6)",
                    params![
                        key,
                        user.id,
                        command,
                        digest,
                        serde_json::to_string(&response)?,
                        now()
                    ],
                )?;
                tx.commit()?;
                Ok(response)
            }
        }
    }
    fn setup(&self, payload: Value) -> Result<Value> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let count: i64 = tx.query_row("SELECT count(*) FROM company", [], |r| r.get(0))?;
        if count > 0 {
            return invalid("This shop has already been configured");
        }
        let mut company: Company = serde_json::from_value(payload["company"].clone())?;
        company.id = id();
        validate_company(&company)?;
        let username = payload["username"].as_str().unwrap_or("");
        let name = payload["name"].as_str().unwrap_or("");
        let password = payload["password"].as_str().unwrap_or("");
        required(username, "Username")?;
        required(name, "Owner name")?;
        let password_hash = password_hash(password)?;
        let uid = id();
        let time = now();
        tx.execute(
            "INSERT INTO company VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                company.id,
                company.name,
                company.gstin,
                company.state_code,
                company.address,
                company.phone,
                company.tax_regime,
                time
            ],
        )?;
        tx.execute(
            "INSERT INTO tax_profiles VALUES(?1,?2,?3,?4,?5,'1900-01-01',?6)",
            params![
                id(),
                company.id,
                company.tax_regime,
                company.gstin,
                company.state_code,
                time
            ],
        )?;
        tx.execute(
            "INSERT INTO users VALUES(?1,?2,?3,?4,'OWNER',1,?5)",
            params![uid, username, name, password_hash, time],
        )?;
        let user = User {
            id: uid,
            name: name.into(),
            username: username.into(),
            role: "OWNER".into(),
        };
        db::audit(
            &tx,
            &user,
            "SHOP_CREATED",
            &company.id,
            &json!({"name":company.name}),
        )?;
        tx.commit()?;
        self.new_session(user)
    }
    fn login(&self, payload: Value) -> Result<Value> {
        let username = payload["username"].as_str().unwrap_or("").to_lowercase();
        let password = payload["password"].as_str().unwrap_or("");
        if password.len() > 256 {
            return invalid("Invalid username or password");
        }
        if self
            .failures
            .lock()
            .unwrap()
            .get(&username)
            .is_some_and(|(n, last)| *n >= 5 && last.elapsed() < Duration::from_secs(60))
        {
            return invalid("Too many attempts. Wait one minute before trying again.");
        }
        let conn = self.conn.lock().unwrap();
        let record:Option<(User,String)>=conn.query_row("SELECT id,name,username,role,password_hash FROM users WHERE username=?1 AND active=1",[&username],|r|Ok((User{id:r.get(0)?,name:r.get(1)?,username:r.get(2)?,role:r.get(3)?},r.get(4)?))).optional()?;
        let valid = record.as_ref().is_some_and(|(_, stored)| {
            PasswordHash::new(stored).is_ok_and(|hash| {
                Argon2::default()
                    .verify_password(password.as_bytes(), &hash)
                    .is_ok()
            })
        });
        if !valid {
            let mut failures = self.failures.lock().unwrap();
            if failures.len() > 1000 {
                failures.clear();
            }
            let entry = failures.entry(username).or_insert((0, Instant::now()));
            if entry.1.elapsed() > Duration::from_secs(60) {
                entry.0 = 0;
            }
            entry.0 += 1;
            entry.1 = Instant::now();
            return invalid("Invalid username or password");
        }
        self.failures.lock().unwrap().remove(&username);
        self.new_session(record.unwrap().0)
    }
    fn new_session(&self, user: User) -> Result<Value> {
        let token = format!("{}{}", id(), id());
        self.sessions.lock().unwrap().insert(
            token.clone(),
            (user.clone(), Instant::now() + Duration::from_secs(8 * 3600)),
        );
        Ok(json!({"token":token,"user":user}))
    }
    fn mutate(&self, conn: &Connection, user: &User, command: &str, p: &Value) -> Result<Value> {
        match command {
            "post_invoice" => trading::post(conn, user, &serde_json::from_value(p.clone())?),
            "create_product" => {
                user.permit("settings")?;
                let result = create_product(conn, user, &serde_json::from_value(p.clone())?)?;
                let qty = p["opening_qty"].as_i64().unwrap_or(0);
                let opening_value = p["opening_value_paise"].as_i64().unwrap_or(0);
                if qty < 0 || opening_value < 0 || (qty == 0 && opening_value != 0) {
                    return invalid(
                        "Opening quantity/value must be nonnegative; a stock value requires an opening quantity",
                    );
                }
                if qty > 0 {
                    adjust_stock(
                        conn,
                        user,
                        &json!({"product_id":result["id"],"qty_delta":qty,"value_paise":p["opening_value_paise"].as_i64().unwrap_or(0),"business_date":p["business_date"],"reason":"Opening stock","opening":true}),
                    )?;
                }
                Ok(result)
            }
            "create_party" => {
                user.permit("party")?;
                let result = create_party(conn, user, &serde_json::from_value(p.clone())?)?;
                for (key, account) in [
                    ("opening_receivable_paise", "AR"),
                    ("opening_payable_paise", "AP"),
                ] {
                    let amount = p[key].as_i64().unwrap_or(0);
                    if amount < 0 {
                        return invalid("Opening amounts must be nonnegative");
                    }
                    if amount > 0 {
                        user.permit("settings")?;
                        opening_balance(
                            conn,
                            user,
                            &json!({"party_id":result["id"],"account":account,"amount_paise":amount,"business_date":p["business_date"]}),
                        )?;
                    }
                }
                Ok(result)
            }
            "record_payment" => trading::payment(conn, user, p, false),
            "rebuild_stock" => {
                user.permit("settings")?;
                required(p["reason"].as_str().unwrap_or(""), "Rebuild reason")?;
                conn.execute(
                    "INSERT OR IGNORE INTO stock_balances(product_id) SELECT id FROM products",
                    [],
                )?;
                conn.execute("UPDATE stock_balances SET qty=coalesce((SELECT sum(qty_delta) FROM inventory_movements WHERE product_id=stock_balances.product_id),0),value_paise=coalesce((SELECT sum(value_delta_paise) FROM inventory_movements WHERE product_id=stock_balances.product_id),0)",[])?;
                db::audit(
                    conn,
                    user,
                    "STOCK_CACHE_REBUILT",
                    "stock_balances",
                    &json!({"reason":p["reason"]}),
                )?;
                Ok(json!({"ok":true}))
            }
            "record_cash_count" => {
                user.permit("expense")?;
                let date = p["business_date"].as_str().unwrap_or("");
                validate_date(date)?;
                let declared = p["declared_paise"].as_i64().unwrap_or(-1);
                if !(0..=9_000_000_000_000).contains(&declared) {
                    return invalid("Enter a nonnegative counted cash amount");
                }
                let expected:i64=conn.query_row("SELECT coalesce(sum(l.debit_paise-l.credit_paise),0) FROM journal_lines l JOIN journal_entries e ON e.id=l.entry_id WHERE l.account_code='CASH' AND e.business_date<=?1",[date],|r|r.get(0))?;
                let result = json!({"date":date,"expected_paise":expected,"declared_paise":declared,"variance_paise":declared-expected,"notes":p["notes"].as_str().unwrap_or("")});
                db::audit(conn, user, "CASH_COUNT_RECORDED", date, &result)?;
                Ok(result)
            }
            "apply_advance" => trading::apply_advance(conn, user, p),
            "update_product" => {
                user.permit("settings")?;
                let input: ProductInput = serde_json::from_value(p.clone())?;
                validate_product(&input)?;
                let pid = p["id"].as_str().unwrap_or("");
                let old = db::product(conn, pid, true)?;
                let used: i64 = conn.query_row(
                    "SELECT count(*) FROM inventory_movements WHERE product_id=?1",
                    [pid],
                    |r| r.get(0),
                )?;
                if used > 0
                    && (old["base_unit"] != input.base_unit || old["precision"] != input.precision)
                {
                    return invalid(
                        "Base unit and precision cannot change after stock movements. Create a separate SKU for a different stock unit.",
                    );
                }
                conn.execute("UPDATE products SET sku=?2,barcode=?3,name=?4,category=?5,hsn=?6,base_unit=?7,precision=?8,gst_bps=?9,tax_category=?10,inclusive=?11,retail_paise=?12,wholesale_paise=?13,low_stock_qty=?14,updated_at=?15 WHERE id=?1",params![pid,input.sku,input.barcode,input.name,input.category,input.hsn,input.base_unit,input.precision,input.gst_bps,input.tax_category,input.inclusive,input.retail_paise,input.wholesale_paise,input.low_stock_qty,now()])?;
                conn.execute("DELETE FROM product_units WHERE product_id=?1", [pid])?;
                conn.execute(
                    "INSERT INTO product_units VALUES(?1,?2,10000)",
                    params![pid, input.base_unit],
                )?;
                if !input.secondary_unit.is_empty() {
                    conn.execute(
                        "INSERT INTO product_units VALUES(?1,?2,?3)",
                        params![pid, input.secondary_unit, input.secondary_factor],
                    )?;
                }
                db::audit(
                    conn,
                    user,
                    "PRODUCT_UPDATED",
                    pid,
                    &json!({"before":old,"after":input}),
                )?;
                Ok(json!({"id":pid}))
            }
            "record_expense" => {
                user.permit("expense")?;
                let date = p["business_date"].as_str().unwrap_or("");
                db::financial_year(conn, date)?;
                let description = p["description"].as_str().unwrap_or("");
                required(description, "Description")?;
                let amount = p["amount_paise"].as_i64().unwrap_or(0);
                let mode = p["mode"].as_str().unwrap_or("");
                if amount <= 0
                    || amount > 9_000_000_000_000
                    || !matches!(mode, "CASH" | "UPI" | "BANK" | "CARD")
                {
                    return invalid("Enter a positive expense and payment mode");
                }
                let eid = id();
                conn.execute(
                    "INSERT INTO expenses VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                    params![
                        eid,
                        date,
                        description,
                        p["category"].as_str().unwrap_or("General"),
                        amount,
                        mode,
                        user.id,
                        now()
                    ],
                )?;
                db::journal(
                    conn,
                    user,
                    date,
                    "EXPENSE",
                    &eid,
                    description,
                    vec![
                        ("EXPENSE", amount, 0, None),
                        (
                            if mode == "CASH" { "CASH" } else { "BANK" },
                            0,
                            amount,
                            None,
                        ),
                    ],
                )?;
                db::audit(
                    conn,
                    user,
                    "EXPENSE_RECORDED",
                    &eid,
                    &json!({"amount_paise":amount}),
                )?;
                Ok(json!({"id":eid}))
            }
            "adjust_stock" => {
                user.permit("settings")?;
                adjust_stock(conn, user, p)
            }
            "opening_balance" => {
                user.permit("settings")?;
                opening_balance(conn, user, p)
            }
            "save_draft" => {
                user.permit("draft")?;
                let draft = p["draft_id"].as_str().map(str::to_owned).unwrap_or_else(id);
                let exists: Option<String> = conn
                    .query_row("SELECT created_by FROM drafts WHERE id=?1", [&draft], |r| {
                        r.get(0)
                    })
                    .optional()?;
                if exists.as_deref().is_some_and(|u| u != user.id) {
                    return Err(Error::Forbidden);
                }
                conn.execute("INSERT INTO drafts VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET payload=excluded.payload,updated_at=excluded.updated_at",params![draft,serde_json::to_string(&p["invoice"])?,user.id,now()])?;
                Ok(json!({"id":draft}))
            }
            "delete_draft" => {
                user.permit("draft")?;
                conn.execute(
                    "DELETE FROM drafts WHERE id=?1 AND created_by=?2",
                    params![p["id"].as_str().unwrap_or(""), user.id],
                )?;
                Ok(json!({"ok":true}))
            }
            "add_attachment" => {
                user.permit("attachment")?;
                self.add_attachment(conn, user, p)
            }
            "create_user" => {
                user.permit("settings")?;
                let username = p["username"].as_str().unwrap_or("");
                let name = p["name"].as_str().unwrap_or("");
                let role = p["role"].as_str().unwrap_or("");
                required(username, "Username")?;
                required(name, "Name")?;
                if !matches!(role, "OWNER" | "CASHIER" | "ACCOUNTANT") {
                    return invalid("Invalid role");
                }
                let uid = id();
                conn.execute(
                    "INSERT INTO users VALUES(?1,?2,?3,?4,?5,1,?6)",
                    params![
                        uid,
                        username,
                        name,
                        password_hash(p["password"].as_str().unwrap_or(""))?,
                        role,
                        now()
                    ],
                )?;
                db::audit(
                    conn,
                    user,
                    "USER_CREATED",
                    &uid,
                    &json!({"username":username,"role":role}),
                )?;
                Ok(json!({"id":uid}))
            }
            "lock_period" => {
                user.permit("settings")?;
                let date = p["date"].as_str().unwrap_or("");
                validate_date(date)?;
                required(p["reason"].as_str().unwrap_or(""), "Lock change reason")?;
                conn.execute("INSERT INTO settings VALUES('lock_date',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",[date])?;
                db::audit(
                    conn,
                    user,
                    "PERIOD_LOCK_CHANGED",
                    date,
                    &json!({"date":date,"reason":p["reason"]}),
                )?;
                Ok(json!({"ok":true}))
            }
            "update_company" => {
                user.permit("settings")?;
                let mut c: Company = serde_json::from_value(p["company"].clone())?;
                validate_company(&c)?;
                let old = db::company(conn)?;
                c.id = old.id.clone();
                let effective = p["effective_from"].as_str().unwrap_or("");
                validate_date(effective)?;
                if effective
                    > chrono::Local::now()
                        .date_naive()
                        .format("%Y-%m-%d")
                        .to_string()
                        .as_str()
                {
                    return invalid("Future tax-profile changes are not supported in this pilot");
                }
                if c.tax_regime != old.tax_regime
                    || c.gstin != old.gstin
                    || c.state_code != old.state_code
                {
                    let posted: i64 = conn.query_row(
                        "SELECT count(*) FROM invoices WHERE status='POSTED' AND business_date>=?1",
                        [effective],
                        |r| r.get(0),
                    )?;
                    if posted > 0 {
                        return invalid(
                            "Choose a tax-profile effective date after existing posted documents",
                        );
                    }
                    conn.execute(
                        "INSERT INTO tax_profiles VALUES(?1,?2,?3,?4,?5,?6,?7)",
                        params![
                            id(),
                            c.id,
                            c.tax_regime,
                            c.gstin,
                            c.state_code,
                            effective,
                            now()
                        ],
                    )?;
                }
                conn.execute("UPDATE company SET name=?1,gstin=?2,state_code=?3,address=?4,phone=?5,tax_regime=?6",params![c.name,c.gstin,c.state_code,c.address,c.phone,c.tax_regime])?;
                db::audit(
                    conn,
                    user,
                    "COMPANY_UPDATED",
                    &c.id,
                    &json!({"company":c,"effective_from":effective}),
                )?;
                Ok(json!({"ok":true}))
            }
            "import_commit" => {
                user.permit("settings")?;
                self.import_commit(conn, user, p)
            }
            _ => invalid(format!("Unknown operation: {command}")),
        }
    }
    fn invoice_list(&self, conn: &Connection, p: &Value, user: &User) -> Result<Value> {
        let kind = p["kind"].as_str().unwrap_or("");
        let party = p["party_id"].as_str().unwrap_or("");
        let page = p["page"].as_i64().unwrap_or(0).max(0);
        let search = p["query"].as_str().unwrap_or("");
        let from = p["from_date"].as_str().unwrap_or("1900-01-01");
        let to = p["to_date"].as_str().unwrap_or("2999-12-31");
        if kind.starts_with("PURCHASE") {
            user.permit("purchase")?;
        }
        let mut condition="i.status='POSTED' AND (?1='' OR i.kind=?1) AND (?2='' OR i.party_id=?2) AND (?3='' OR i.number LIKE '%'||?3||'%' OR t.name LIKE '%'||?3||'%' OR i.supplier_number LIKE '%'||?3||'%') AND i.business_date BETWEEN ?4 AND ?5".to_string();
        if user.role == "CASHIER" {
            condition.push_str(" AND i.kind IN('SALE','SALE_RETURN')");
        }
        let sql = format!(
            "SELECT i.id,i.number,i.kind,i.business_date,i.supplier_number,i.party_id,coalesce(t.name,'Walk-in customer') party_name,i.taxable_paise,i.cgst_paise,i.sgst_paise,i.igst_paise,i.total_paise,coalesce((SELECT sum(amount_paise) FROM payment_allocations WHERE invoice_id=i.id),0) allocated_paise,coalesce((SELECT sum(total_paise) FROM invoices WHERE original_id=i.id AND status='POSTED'),0) returned_paise,(SELECT count(*) FROM attachments WHERE invoice_id=i.id) attachment_count FROM invoices i LEFT JOIN parties t ON t.id=i.party_id WHERE {condition} ORDER BY i.created_at DESC LIMIT 50 OFFSET {}",
            page * 50
        );
        let values = db::rows(conn, &sql, params![kind, party, search, from, to])?;
        let count:i64=conn.query_row(&format!("SELECT count(*) FROM invoices i LEFT JOIN parties t ON t.id=i.party_id WHERE {condition}"),params![kind,party,search,from,to],|r|r.get(0))?;
        Ok(json!({"rows":values,"total":count,"page":page}))
    }
    fn dashboard(&self, conn: &Connection, user: &User, p: &Value) -> Result<Value> {
        let date = p["date"]
            .as_str()
            .ok_or_else(|| Error::Validation("Business date is required".into()))?;
        validate_date(date)?;
        let values=db::rows(conn,"SELECT coalesce(sum(CASE WHEN kind='SALE' THEN total_paise WHEN kind='SALE_RETURN' THEN -total_paise ELSE 0 END),0) net_sales_paise,coalesce(sum(CASE WHEN kind='SALE' THEN 1 ELSE 0 END),0) bills FROM invoices WHERE status='POSTED' AND business_date=?1",[date])?.remove(0);
        let mut result = json!({"trade":values,"low_stock":db::rows(conn,"SELECT p.id,p.name,p.base_unit,p.low_stock_qty,coalesce(s.qty,0) qty FROM products p LEFT JOIN stock_balances s ON s.product_id=p.id WHERE p.active=1 AND coalesce(s.qty,0)<=p.low_stock_qty ORDER BY p.name LIMIT 10",[])?,"recent":self.invoice_list(conn,&json!({"page":0}),user)?["rows"].as_array().unwrap().iter().take(8).cloned().collect::<Vec<_>>()});
        if user.permit("export").is_ok() {
            result["money"]=json!(db::rows(conn,"SELECT coalesce(sum(CASE WHEN kind IN('RECEIPT','REFUND_IN') THEN amount_paise ELSE 0 END),0) received_paise,coalesce(sum(CASE WHEN kind IN('PAYMENT','REFUND_OUT') THEN amount_paise ELSE 0 END),0) paid_paise FROM payments WHERE business_date=?1",[date])?.remove(0));
            result["expenses_paise"] = json!(conn.query_row(
                "SELECT coalesce(sum(amount_paise),0) FROM expenses WHERE business_date=?1",
                [date],
                |r| r.get::<_, i64>(0)
            )?);
            result["cash_paise"]=json!(conn.query_row("SELECT coalesce(sum(debit_paise-credit_paise),0) FROM journal_lines WHERE account_code='CASH'",[],|r|r.get::<_,i64>(0))?);
            result["stock_value_paise"] = json!(conn.query_row(
                "SELECT coalesce(sum(value_paise),0) FROM stock_balances",
                [],
                |r| r.get::<_, i64>(0)
            )?);
            result["receivable_paise"]=json!(conn.query_row("SELECT coalesce(sum(debit_paise-credit_paise),0) FROM journal_lines WHERE account_code='AR'",[],|r|r.get::<_,i64>(0))?);
            result["payable_paise"]=json!(conn.query_row("SELECT coalesce(sum(credit_paise-debit_paise),0) FROM journal_lines WHERE account_code='AP'",[],|r|r.get::<_,i64>(0))?);
        }
        Ok(result)
    }
    fn integrity(&self, conn: &Connection) -> Result<Value> {
        let mut previous = "GENESIS".to_string();
        let logs = db::rows(conn, "SELECT * FROM audit_logs ORDER BY seq", [])?;
        let mut bad = Vec::new();
        for l in &logs {
            let expected = hash(
                serde_json::to_string(&json!([
                    l["prev_hash"],
                    l["id"],
                    l["actor_id"],
                    l["action"],
                    l["entity_id"],
                    l["payload"],
                    l["created_at"]
                ]))?
                .as_bytes(),
            );
            if l["prev_hash"] != previous || l["row_hash"] != expected {
                bad.push(l["seq"].clone());
            }
            previous = l["row_hash"].as_str().unwrap_or("").into();
        }
        let stock = db::rows(
            conn,
            "SELECT s.product_id,s.qty,s.value_paise,coalesce(sum(m.qty_delta),0) ledger_qty,coalesce(sum(m.value_delta_paise),0) ledger_value FROM stock_balances s LEFT JOIN inventory_movements m ON m.product_id=s.product_id GROUP BY s.product_id HAVING s.qty!=ledger_qty OR s.value_paise!=ledger_value",
            [],
        )?;
        let journals = db::rows(
            conn,
            "SELECT entry_id,sum(debit_paise) debit,sum(credit_paise) credit FROM journal_lines GROUP BY entry_id HAVING debit!=credit",
            [],
        )?;
        let fk = db::rows(conn, "PRAGMA foreign_key_check", [])?;
        let db_check: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        let inventory_asset:i64=conn.query_row("SELECT coalesce(sum(debit_paise-credit_paise),0) FROM journal_lines WHERE account_code='INVENTORY'",[],|r|r.get(0))?;
        let stock_value: i64 = conn.query_row(
            "SELECT coalesce(sum(value_paise),0) FROM stock_balances",
            [],
            |r| r.get(0),
        )?;
        let mut missing = Vec::new();
        for a in db::rows(conn, "SELECT id,stored_name,sha256 FROM attachments", [])? {
            let path = self
                .root
                .join("attachments")
                .join(a["stored_name"].as_str().unwrap_or(""));
            if std::fs::read(path)
                .map(|b| hash(&b) != a["sha256"].as_str().unwrap_or(""))
                .unwrap_or(true)
            {
                missing.push(a["id"].clone());
            }
        }
        Ok(
            json!({"ok":bad.is_empty()&&stock.is_empty()&&journals.is_empty()&&fk.is_empty()&&missing.is_empty()&&db_check=="ok"&&inventory_asset==stock_value,"audit_events":logs.len(),"audit_errors":bad,"stock_errors":stock,"journal_errors":journals,"foreign_key_errors":fk,"attachment_errors":missing,"database":db_check,"inventory_asset_paise":inventory_asset,"stock_value_paise":stock_value,"note":"Local checks detect inconsistencies; a database administrator could rewrite records and recompute the chain. Backups are independent evidence, not proof against a fully compromised PC."}),
        )
    }
}

fn password_hash(value: &str) -> Result<String> {
    if value.chars().count() < 8 || value.len() > 256 {
        return invalid("Use a password of 8–256 characters");
    }
    let salt = SaltString::generate(&mut rand::rngs::OsRng);
    Argon2::default()
        .hash_password(value.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|_| Error::Validation("Could not protect the password".into()))
}
fn validate_company(c: &Company) -> Result<()> {
    required(&c.name, "Shop name")?;
    state(&c.state_code)?;
    if !matches!(
        c.tax_regime.as_str(),
        "REGULAR" | "COMPOSITION" | "UNREGISTERED"
    ) {
        return invalid("Invalid tax regime");
    }
    validate_gstin(
        c.gstin.as_deref().unwrap_or(""),
        &c.state_code,
        c.tax_regime != "UNREGISTERED",
    )
}
fn validate_gstin(gstin: &str, state_code: &str, required_gstin: bool) -> Result<()> {
    if gstin.is_empty() {
        return if required_gstin {
            invalid("GSTIN is required for a registered business")
        } else {
            Ok(())
        };
    }
    let b = gstin.as_bytes();
    if b.len() != 15
        || &b[..2] != state_code.as_bytes()
        || !b
            .iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        || b[13] != b'Z'
    {
        return invalid(
            "GSTIN must contain 15 uppercase letters/digits, match the state code, and have Z in position 14",
        );
    }
    Ok(())
}
fn validate_product(p: &ProductInput) -> Result<()> {
    required(&p.sku, "SKU")?;
    required(&p.name, "Product name")?;
    required(&p.base_unit, "Base unit")?;
    if p.precision > 4
        || p.gst_bps < 0
        || p.gst_bps > 10000
        || p.retail_paise < 0
        || p.wholesale_paise < 0
        || p.retail_paise > 1_000_000_000_000
        || p.wholesale_paise > 1_000_000_000_000
        || p.low_stock_qty < 0
        || !matches!(
            p.tax_category.as_str(),
            "TAXABLE" | "NIL" | "EXEMPT" | "NON_GST"
        )
    {
        return invalid("Invalid product quantity precision, tax, or price");
    }
    if !p.secondary_unit.is_empty()
        && (p.secondary_unit == p.base_unit
            || p.secondary_factor <= 0
            || p.secondary_factor > 1_000_000_000)
    {
        return invalid("Secondary unit must be different and have a positive fixed conversion");
    }
    if p.tax_category != "TAXABLE" && p.gst_bps != 0 {
        return invalid("Non-taxable categories must have a zero GST rate");
    }
    Ok(())
}
pub(crate) fn create_product(conn: &Connection, user: &User, p: &ProductInput) -> Result<Value> {
    validate_product(p)?;
    let pid = id();
    let time = now();
    conn.execute(
        "INSERT INTO products VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,1,?15,?15)",
        params![
            pid,
            p.sku,
            p.barcode,
            p.name,
            p.category,
            p.hsn,
            p.base_unit,
            p.precision,
            p.gst_bps,
            p.tax_category,
            p.inclusive,
            p.retail_paise,
            p.wholesale_paise,
            p.low_stock_qty,
            time
        ],
    )?;
    conn.execute(
        "INSERT INTO product_units VALUES(?1,?2,10000)",
        params![pid, p.base_unit],
    )?;
    if !p.secondary_unit.is_empty() {
        conn.execute(
            "INSERT INTO product_units VALUES(?1,?2,?3)",
            params![pid, p.secondary_unit, p.secondary_factor],
        )?;
    }
    conn.execute("INSERT INTO stock_balances(product_id) VALUES(?1)", [&pid])?;
    db::audit(conn, user, "PRODUCT_CREATED", &pid, &json!(p))?;
    Ok(json!({"id":pid}))
}
pub(crate) fn create_party(conn: &Connection, user: &User, p: &PartyInput) -> Result<Value> {
    required(&p.name, "Party name")?;
    state(&p.state_code)?;
    if !matches!(p.kind.as_str(), "CUSTOMER" | "SUPPLIER" | "BOTH")
        || !matches!(p.price_tier.as_str(), "RETAIL" | "WHOLESALE")
        || !matches!(
            p.tax_regime.as_str(),
            "REGULAR" | "COMPOSITION" | "UNREGISTERED"
        )
    {
        return invalid("Choose a valid party type, tax regime, and price tier");
    }
    validate_gstin(&p.gstin, &p.state_code, p.tax_regime != "UNREGISTERED")?;
    let pid = id();
    conn.execute(
        "INSERT INTO parties VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        params![
            pid,
            p.name,
            p.kind,
            p.phone,
            p.gstin,
            p.state_code,
            p.address,
            p.tax_regime,
            p.price_tier,
            now()
        ],
    )?;
    db::audit(conn, user, "PARTY_CREATED", &pid, &json!(p))?;
    Ok(json!({"id":pid}))
}
pub(crate) fn adjust_stock(conn: &Connection, user: &User, p: &Value) -> Result<Value> {
    let pid = p["product_id"].as_str().unwrap_or("");
    let qty = p["qty_delta"].as_i64().unwrap_or(0);
    let date = p["business_date"].as_str().unwrap_or("");
    let reason = p["reason"].as_str().unwrap_or("");
    required(reason, "Adjustment reason")?;
    db::financial_year(conn, date)?;
    if qty == 0 || qty.unsigned_abs() > 1_000_000_000_000 {
        return invalid("Enter a nonzero stock quantity");
    }
    let (precision,stock_qty,stock_value):(u32,i64,i64)=conn.query_row("SELECT p.precision,s.qty,s.value_paise FROM products p JOIN stock_balances s ON s.product_id=p.id WHERE p.id=?1",[pid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    if qty % 10_i64.pow(4 - precision) != 0 || stock_qty + qty < 0 {
        return invalid("Adjustment violates product precision or would make stock negative");
    }
    let value = if qty < 0 {
        -round_ratio(stock_value as i128 * (-qty) as i128, stock_qty as i128)?
    } else {
        let v = p["value_paise"].as_i64().unwrap_or(-1);
        if !(0..=9_000_000_000_000).contains(&v) {
            return invalid("Enter the total cost value of added stock");
        }
        v
    };
    let aid = id();
    let opening = p["opening"].as_bool().unwrap_or(false);
    db::move_stock(
        conn,
        user,
        pid,
        qty,
        value,
        if opening {
            "OPENING_STOCK"
        } else {
            "ADJUSTMENT"
        },
        &aid,
        None,
        reason,
    )?;
    let contra = if opening { "OPENING" } else { "STOCK_ADJUST" };
    let lines = if value >= 0 {
        vec![("INVENTORY", value, 0, None), (contra, 0, value, None)]
    } else {
        vec![(contra, -value, 0, None), ("INVENTORY", 0, -value, None)]
    };
    db::journal(conn, user, date, "STOCK_ADJUSTMENT", &aid, reason, lines)?;
    db::audit(
        conn,
        user,
        "STOCK_ADJUSTED",
        &aid,
        &json!({"product_id":pid,"qty_delta":qty,"value_delta_paise":value,"reason":reason}),
    )?;
    Ok(json!({"id":aid}))
}
pub(crate) fn opening_balance(conn: &Connection, user: &User, p: &Value) -> Result<Value> {
    let date = p["business_date"].as_str().unwrap_or("");
    db::financial_year(conn, date)?;
    let account = p["account"].as_str().unwrap_or("");
    let amount = p["amount_paise"].as_i64().unwrap_or(0);
    let party = p["party_id"].as_str();
    if !matches!(account, "AR" | "AP" | "CASH" | "BANK")
        || amount <= 0
        || amount > 9_000_000_000_000
        || (matches!(account, "AR" | "AP") && party.is_none())
    {
        return invalid("Choose Cash/Bank or a party balance and a positive amount");
    }
    let oid = id();
    let credit = p["credit"].as_bool().unwrap_or(account == "AP");
    let lines = if credit {
        vec![("OPENING", amount, 0, None), (account, 0, amount, party)]
    } else {
        vec![(account, amount, 0, party), ("OPENING", 0, amount, None)]
    };
    db::journal(
        conn,
        user,
        date,
        "OPENING_BALANCE",
        &oid,
        "Opening balance",
        lines,
    )?;
    db::audit(
        conn,
        user,
        "OPENING_BALANCE",
        &oid,
        &json!({"account":account,"amount_paise":amount,"party_id":party,"credit":credit}),
    )?;
    Ok(json!({"id":oid}))
}
