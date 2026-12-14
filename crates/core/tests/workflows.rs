use base64::{Engine as _, engine::general_purpose::STANDARD};
use calamine::Reader;
use serde_json::{Value, json};
use shopledger_core::{Engine, db};
use std::{
    io::{Cursor, Read},
    sync::Arc,
};
use tempfile::TempDir;

struct Shop {
    _dir: TempDir,
    e: Arc<Engine>,
    token: String,
    product: String,
    supplier: String,
    customer: String,
}

#[test]
fn committed_request_status_recovers_response_for_its_actor() {
    let s = Shop::new();
    s.buy(100000);
    let mut input = s.input("SALE", 10000);
    input["key"] = json!("recover-this-checkout");
    let sale = s.e.execute("post_invoice", input, &s.token).unwrap();
    let status = s.read("request_status", json!({"key":"recover-this-checkout"}));
    assert_eq!(status["found"], true);
    assert_eq!(status["response"]["id"], sale["id"]);
    assert_eq!(
        s.read("request_status", json!({"key":"not-posted"}))["found"],
        false
    );
    s.assert_integrity();
}

#[test]
fn csv_excel_boolean_flags_are_case_insensitive_and_invalid_flags_fail() {
    let s = Shop::new();
    let csv = "sku,name,base_unit,retail_rupees,wholesale_rupees,tax_inclusive\nCSV-BOOL,CSV product,PCS,100,,FALSE\n";
    s.write("import_commit",json!({"kind":"PRODUCTS","name":"products.csv","data_base64":STANDARD.encode(csv),"business_date":"2026-12-13"}));
    let product = s.read("products", json!({"query":"CSV-BOOL"}))["rows"][0].clone();
    assert_eq!(product["inclusive"], 0);
    assert_eq!(product["wholesale_paise"], 10000);
    let invalid =
        "sku,name,base_unit,retail_rupees,tax_inclusive\nBAD-BOOL,Bad flag,PCS,100,perhaps\n";
    assert_eq!(s.read("import_preview",json!({"kind":"PRODUCTS","name":"products.csv","data_base64":STANDARD.encode(invalid),"business_date":"2026-12-13"}))["valid"],false);
}

#[test]
fn opening_value_without_quantity_is_rejected_atomically() {
    let s = Shop::new();
    let bad = json!({"key":"bad-opening-stock-value","sku":"INVALID-OPENING","name":"Invalid opening","base_unit":"PCS","retail_paise":100,"opening_qty":0,"opening_value_paise":100});
    assert!(s.e.execute("create_product", bad, &s.token).is_err());
    assert_eq!(
        s.read("products", json!({"query":"INVALID-OPENING"}))["total"],
        0
    );
    let (job, _) = s.export("SALES_XLSX");
    let info = s.read("file_info", json!({"kind":"export","id":job["id"]}));
    assert!(info["size"].as_u64().unwrap() > 0);
    assert!(info.get("data_base64").is_none());
    s.assert_integrity();
}

#[test]
fn fractional_weight_sale_keeps_scaled_quantity_and_cost() {
    let s = Shop::new();
    let p=s.write("create_product",json!({"sku":"WEIGHT","name":"Wire by weight","base_unit":"KG","precision":3,"gst_bps":1800,"retail_paise":23600,"opening_qty":10000,"opening_value_paise":10000,"business_date":"2026-12-13"}));
    let sale=s.write("post_invoice",json!({"kind":"SALE","business_date":"2026-12-13","party_id":s.customer,"place_of_supply":"27","lines":[{"product_id":p["id"],"qty":2500,"unit":"KG","unit_price_paise":23600}]}));
    assert_eq!(sale["total_paise"], 5900);
    assert_eq!(sale["lines"][0]["cost_paise"], 2500);
    let product = s.read("product", json!({"id":p["id"]}));
    assert_eq!(product["stock_qty"], 7500);
    assert_eq!(product["stock_value_paise"], 7500);
    s.assert_integrity();
}

#[test]
fn malicious_backup_paths_are_rejected_without_changing_records() {
    use std::io::Write;
    let s = Shop::new();
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file("../escaped.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    writer.write_all(b"bad").unwrap();
    let bytes = writer.finish().unwrap().into_inner();
    assert!(
        s.e.execute(
            "backup_preview",
            json!({"data_base64":STANDARD.encode(bytes)}),
            &s.token
        )
        .is_err()
    );
    s.assert_integrity();
}

#[test]
fn advance_allocations_do_not_duplicate_money_and_can_be_topped_up() {
    let s = Shop::new();
    s.buy(100000);
    let receipt=s.write("record_payment",json!({"kind":"RECEIPT","party_id":s.customer,"business_date":"2026-12-13","amount_paise":10000,"mode":"CASH"}));
    let sale = s.write("post_invoice", s.input("SALE", 20000));
    for _ in 0..2 {
        s.write("apply_advance",json!({"payment_id":receipt["id"],"allocations":[{"invoice_id":sale["id"],"amount_paise":5000}]}));
    }
    let updated = s.read("invoice", json!({"id":sale["id"]}));
    assert_eq!(updated["outstanding_paise"], 13600);
    let cash = s.read("cash_book", json!({"date":"2026-12-13"}));
    assert_eq!(cash["expected_paise"], 10000);
    let mut too_much = json!({"key":"overallocated-advance","payment_id":receipt["id"],"allocations":[{"invoice_id":sale["id"],"amount_paise":1}]});
    assert!(
        s.e.execute("apply_advance", too_much.take(), &s.token)
            .is_err()
    );
    s.assert_integrity();
}
#[test]
fn concurrent_sales_cannot_sell_the_same_last_item() {
    let s = Shop::new();
    s.buy(10000);
    let mut handles = Vec::new();
    for _ in 0..2 {
        let e = s.e.clone();
        let token = s.token.clone();
        let mut input = s.input("SALE", 10000);
        input["key"] = json!(shopledger_core::model::id());
        handles.push(std::thread::spawn(move || {
            e.execute("post_invoice", input, &token).is_ok()
        }));
    }
    assert_eq!(
        handles
            .into_iter()
            .map(|h| usize::from(h.join().unwrap()))
            .sum::<usize>(),
        1
    );
    assert_eq!(s.product()["stock_qty"], 0);
    s.assert_integrity();
}
#[test]
fn unit_conversion_edits_preserve_original_sales_and_returns() {
    let s = Shop::new();
    s.buy(300000);
    let mut sale = s.input("SALE", 10000);
    sale["lines"][0]["unit"] = json!("BOX");
    sale["lines"][0]["unit_price_paise"] = json!(141600);
    let sale = s.write("post_invoice", sale);
    s.write("update_product",json!({"id":s.product,"sku":"0001","name":"Renamed bolt","base_unit":"PCS","precision":0,"gst_bps":1800,"retail_paise":12000,"secondary_unit":"BOX","secondary_factor":240000}));
    let returned=s.write("post_invoice",json!({"kind":"SALE_RETURN","business_date":"2026-12-13","party_id":s.customer,"place_of_supply":"27","original_id":sale["id"],"lines":[{"product_id":s.product,"qty":10000,"unit":"BOX","unit_price_paise":0,"original_line_id":sale["lines"][0]["id"]}]}));
    assert_eq!(returned["lines"][0]["unit_factor"], 120000);
    assert_eq!(returned["lines"][0]["description"], "Steel Bolt");
    assert_eq!(s.product()["stock_qty"], 300000);
    s.assert_integrity();
}
#[test]
fn odd_paise_tax_and_cogs_remainders_stay_balanced() {
    let s = Shop::new();
    s.write("adjust_stock",json!({"product_id":s.product,"qty_delta":30000,"value_paise":100,"business_date":"2026-12-13","reason":"Opening stock","opening":true}));
    let mut sale = s.input("SALE", 20000);
    sale["lines"][0]["unit_price_paise"] = json!(4);
    let sale = s.write("post_invoice", sale);
    assert_eq!(sale["cgst_paise"], 0);
    assert_eq!(sale["sgst_paise"], 1);
    let mut costs = 0;
    for _ in 0..2 {
        let ret=s.write("post_invoice",json!({"kind":"SALE_RETURN","business_date":"2026-12-13","party_id":s.customer,"place_of_supply":"27","original_id":sale["id"],"lines":[{"product_id":s.product,"qty":10000,"unit":"PCS","unit_price_paise":0,"original_line_id":sale["lines"][0]["id"]}]}));
        costs += ret["lines"][0]["cost_paise"].as_i64().unwrap();
    }
    assert_eq!(costs, sale["lines"][0]["cost_paise"].as_i64().unwrap());
    assert_eq!(s.product()["stock_value_paise"], 100);
    s.assert_integrity();
}
#[test]
fn cash_count_is_an_audit_record_and_does_not_change_cash() {
    let s = Shop::new();
    s.write(
        "opening_balance",
        json!({"account":"CASH","business_date":"2026-12-13","amount_paise":10000}),
    );
    let count = s.write(
        "record_cash_count",
        json!({"business_date":"2026-12-13","declared_paise":9900,"notes":"One rupee short"}),
    );
    assert_eq!(count["variance_paise"], -100);
    assert_eq!(
        s.read("cash_book", json!({"date":"2026-12-13"}))["expected_paise"],
        10000
    );
    s.assert_integrity();
}
#[test]
fn repeated_exports_have_distinct_files_and_remain_downloadable() {
    let s = Shop::new();
    s.buy(10000);
    s.write("post_invoice", s.input("SALE", 10000));
    let (first, _) = s.export("SALES_XLSX");
    let (second, _) = s.export("SALES_XLSX");
    let a = s.read("file_read", json!({"kind":"export","id":first["id"]}));
    let b = s.read("file_read", json!({"kind":"export","id":second["id"]}));
    assert_ne!(a["filename"], b["filename"]);
}
impl Shop {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let e = Engine::open(dir.path()).unwrap();
        let setup=e.execute("setup",json!({"company":{"id":"","name":"Test Hardware","gstin":"27ABCDE1234F1Z5","state_code":"27","address":"Market Road","phone":"","tax_regime":"REGULAR"},"name":"Owner","username":"owner","password":"StrongPassword123"}),"").unwrap();
        let token = setup["token"].as_str().unwrap().into();
        let mut s = Self {
            _dir: dir,
            e,
            token,
            product: String::new(),
            supplier: String::new(),
            customer: String::new(),
        };
        s.product=s.write("create_product",json!({"sku":"0001","name":"Steel Bolt","category":"Fasteners","hsn":"7318","base_unit":"PCS","precision":0,"gst_bps":1800,"retail_paise":11800,"wholesale_paise":11210,"secondary_unit":"BOX","secondary_factor":120000}))["id"].as_str().unwrap().into();
        s.supplier=s.write("create_party",json!({"name":"Supplier","kind":"SUPPLIER","gstin":"27ABCDE1234F1Z5","state_code":"27","tax_regime":"REGULAR"}))["id"].as_str().unwrap().into();
        s.customer = s.write(
            "create_party",
            json!({"name":"Customer","kind":"CUSTOMER","state_code":"27"}),
        )["id"]
            .as_str()
            .unwrap()
            .into();
        s
    }
    fn write(&self, command: &str, mut payload: Value) -> Value {
        payload["key"] = json!(shopledger_core::model::id());
        self.e.execute(command, payload, &self.token).unwrap()
    }
    fn input(&self, kind: &str, qty: i64) -> Value {
        json!({"kind":kind,"business_date":"2026-12-13","party_id":if kind=="PURCHASE"{&self.supplier}else{&self.customer},"place_of_supply":"27","supplier_number":shopledger_core::model::id(),"input_tax_recoverable":true,"lines":[{"product_id":self.product,"qty":qty,"unit":"PCS","unit_price_paise":if kind=="PURCHASE"{10000}else{11800},"inclusive":kind!="PURCHASE"}]})
    }
    fn buy(&self, qty: i64) -> Value {
        self.write("post_invoice", self.input("PURCHASE", qty))
    }
    fn read(&self, command: &str, payload: Value) -> Value {
        self.e.execute(command, payload, &self.token).unwrap()
    }
    fn product(&self) -> Value {
        self.read("product", json!({"id":self.product}))
    }
    fn assert_integrity(&self) {
        let check = self.read("integrity", json!({}));
        assert_eq!(check["ok"], true, "{check}");
    }
    fn export(&self, kind: &str) -> (Value, Vec<u8>) {
        let started = self.read(
            "export_start",
            json!({"kind":kind,"filters":{"from_date":"2026-12-01","to_date":"2026-12-31"}}),
        );
        let mut result = Value::Null;
        for _ in 0..1000 {
            result = self.read("export_status", json!({"id":started["id"]}));
            if result["state"] != "running" {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(result["state"], "complete", "{result}");
        let file = self.read("file_read", json!({"kind":"export","id":started["id"]}));
        (
            started,
            STANDARD
                .decode(file["data_base64"].as_str().unwrap())
                .unwrap(),
        )
    }
}

#[test]
fn purchase_sale_credit_receipt_reconcile() {
    let s = Shop::new();
    s.buy(100000);
    let sale = s.write("post_invoice", s.input("SALE", 20000));
    assert_eq!(sale["total_paise"], 23600);
    assert_eq!(sale["taxable_paise"], 20000);
    assert_eq!(sale["outstanding_paise"], 23600);
    assert_eq!(s.product()["stock_qty"], 80000);
    assert_eq!(s.product()["stock_value_paise"], 80000);
    s.write("record_payment",json!({"kind":"RECEIPT","party_id":s.customer,"business_date":"2026-12-13","amount_paise":10000,"mode":"CASH","allocations":[{"invoice_id":sale["id"],"amount_paise":10000}]}));
    let invoice = s.read("invoice", json!({"id":sale["id"]}));
    assert_eq!(invoice["outstanding_paise"], 13600);
    s.assert_integrity();
}
#[test]
fn insufficient_stock_rolls_back_number_and_journal() {
    let s = Shop::new();
    s.buy(10000);
    let mut bad = s.input("SALE", 20000);
    bad["key"] = json!("bad-request-123");
    assert!(s.e.execute("post_invoice", bad, &s.token).is_err());
    let sale = s.write("post_invoice", s.input("SALE", 10000));
    assert!(sale["number"].as_str().unwrap().ends_with("000001"));
    s.assert_integrity();
}
#[test]
fn idempotent_retry_posts_once_and_rejects_changed_payload() {
    let s = Shop::new();
    s.buy(100000);
    let mut payload = s.input("SALE", 10000);
    payload["key"] = json!("same-checkout-key");
    let a =
        s.e.execute("post_invoice", payload.clone(), &s.token)
            .unwrap();
    let b =
        s.e.execute("post_invoice", payload.clone(), &s.token)
            .unwrap();
    assert_eq!(a["id"], b["id"]);
    assert_eq!(s.product()["stock_qty"], 90000);
    payload["lines"][0]["qty"] = json!(20000);
    assert!(s.e.execute("post_invoice", payload, &s.token).is_err());
    s.assert_integrity();
}
#[test]
fn box_to_piece_conversion_and_precision() {
    let s = Shop::new();
    let mut buy = s.input("PURCHASE", 10000);
    buy["lines"][0]["unit"] = json!("BOX");
    buy["lines"][0]["unit_price_paise"] = json!(120000);
    s.write("post_invoice", buy);
    assert_eq!(s.product()["stock_qty"], 120000);
    s.write("post_invoice", s.input("SALE", 30000));
    assert_eq!(s.product()["stock_qty"], 90000);
    let mut fractional = s.input("SALE", 2500);
    fractional["key"] = json!("invalid-fraction");
    assert!(s.e.execute("post_invoice", fractional, &s.token).is_err());
    s.assert_integrity();
}
#[test]
fn partial_return_preserves_original_tax_and_cost_and_limits_quantity() {
    let s = Shop::new();
    s.buy(100000);
    let sale = s.write("post_invoice", s.input("SALE", 20000));
    let input = json!({"kind":"SALE_RETURN","business_date":"2026-12-13","party_id":s.customer,"place_of_supply":"27","original_id":sale["id"],"lines":[{"product_id":s.product,"qty":10000,"unit":"PCS","unit_price_paise":0,"original_line_id":sale["lines"][0]["id"]}]});
    let returned = s.write("post_invoice", input.clone());
    assert_eq!(returned["total_paise"], 11800);
    assert_eq!(returned["lines"][0]["cost_paise"], 10000);
    assert_eq!(s.product()["stock_qty"], 90000);
    s.write("post_invoice", input.clone());
    let mut bad = input;
    bad["key"] = json!("third-return-key");
    assert!(s.e.execute("post_invoice", bad, &s.token).is_err());
    s.assert_integrity();
}
#[test]
fn weighted_average_purchase_return_posts_variance() {
    let s = Shop::new();
    let old = s.buy(100000);
    let mut newer = s.input("PURCHASE", 100000);
    newer["lines"][0]["unit_price_paise"] = json!(20000);
    s.write("post_invoice", newer);
    let returned=s.write("post_invoice",json!({"kind":"PURCHASE_RETURN","business_date":"2026-12-13","party_id":s.supplier,"place_of_supply":"27","original_id":old["id"],"lines":[{"product_id":s.product,"qty":10000,"unit":"PCS","unit_price_paise":0,"original_line_id":old["lines"][0]["id"]}]}));
    assert_eq!(returned["lines"][0]["cost_paise"], 15000);
    assert_eq!(returned["total_paise"], 11800);
    s.assert_integrity();
}
#[test]
fn composition_sales_zero_tax_and_purchase_tax_in_cost() {
    let s = Shop::new();
    let mut c = s.read("bootstrap", json!({}))["company"].clone();
    c["tax_regime"] = json!("COMPOSITION");
    s.write(
        "update_company",
        json!({"company":c,"effective_from":"2026-12-01"}),
    );
    let purchase = s.buy(20000);
    assert_eq!(purchase["cgst_paise"], 1800);
    assert_eq!(purchase["lines"][0]["cost_paise"], 23600);
    let sale = s.write("post_invoice", s.input("SALE", 10000));
    assert_eq!(sale["cgst_paise"], 0);
    assert_eq!(sale["taxable_paise"], 11800);
    s.assert_integrity();
}
#[test]
fn snapshots_and_immutable_documents() {
    let s = Shop::new();
    s.buy(20000);
    let sale = s.write("post_invoice", s.input("SALE", 10000));
    let mut c = s.read("bootstrap", json!({}))["company"].clone();
    c["name"] = json!("Renamed Shop");
    s.write(
        "update_company",
        json!({"company":c,"effective_from":"2026-12-13"}),
    );
    let old = s.read("invoice", json!({"id":sale["id"]}));
    assert_eq!(old["company"]["name"], "Test Hardware");
    let conn = db::connect(&s.e.root.join("company.sqlite3")).unwrap();
    assert!(
        conn.execute(
            "UPDATE invoices SET total_paise=1 WHERE id=?1",
            [sale["id"].as_str().unwrap()]
        )
        .is_err()
    );
    assert!(
        conn.execute(
            "DELETE FROM invoice_items WHERE invoice_id=?1",
            [sale["id"].as_str().unwrap()]
        )
        .is_err()
    );
    s.assert_integrity();
}
#[test]
fn locked_period_prevents_posting() {
    let s = Shop::new();
    s.buy(20000);
    s.write(
        "lock_period",
        json!({"date":"2026-12-13","reason":"CA review complete"}),
    );
    let mut payload = s.input("SALE", 10000);
    payload["key"] = json!("locked-checkout-key");
    assert!(s.e.execute("post_invoice", payload, &s.token).is_err());
    assert_eq!(s.product()["stock_qty"], 20000);
}
#[test]
fn cashier_cannot_export_view_cost_or_override_price() {
    let s = Shop::new();
    let purchase = s.buy(100000);
    s.write("create_user",json!({"username":"cashier","name":"Cashier","role":"CASHIER","password":"CashierPassword1"}));
    let login =
        s.e.execute(
            "login",
            json!({"username":"cashier","password":"CashierPassword1"}),
            "",
        )
        .unwrap();
    let token = login["token"].as_str().unwrap();
    assert!(
        s.e.execute("invoice", json!({"id":purchase["id"]}), token)
            .is_err()
    );
    assert!(
        s.e.execute(
            "file_read",
            json!({"kind":"invoice","id":purchase["id"]}),
            token
        )
        .is_err()
    );
    assert!(
        s.e.execute("invoices", json!({"kind":"PURCHASE"}), token)
            .is_err()
    );
    assert!(s.e.execute("export_start", json!({}), token).is_err());
    let products = s.e.execute("products", json!({}), token).unwrap();
    assert!(products["rows"][0].get("stock_value_paise").is_none());
    let mut payload = s.input("SALE", 10000);
    payload["key"] = json!("cashier-discount-key");
    payload["lines"][0]["discount_paise"] = json!(1);
    assert!(s.e.execute("post_invoice", payload, token).is_err());
}
#[test]
fn sales_workbook_has_real_numbers_dates_and_text_sku() {
    let s = Shop::new();
    s.buy(100000);
    let sale = s.write("post_invoice", s.input("SALE", 10000));
    let (_, bytes) = s.export("SALES_XLSX");
    let mut workbook = calamine::open_workbook_auto_from_rs(Cursor::new(bytes)).unwrap();
    let reg = workbook.worksheet_range("Invoice Register").unwrap();
    assert_eq!(
        reg.get_value((1, 1)).unwrap().to_string(),
        sale["number"].as_str().unwrap()
    );
    assert!(matches!(
        reg.get_value((1, 13)),
        Some(calamine::Data::Float(_)) | Some(calamine::Data::Int(_))
    ));
    let items = workbook.worksheet_range("Item Sales").unwrap();
    assert!(matches!(items.get_value((1,5)),Some(calamine::Data::String(s)) if s=="0001"));
    assert_eq!(items.get_value((1, 20)).unwrap().to_string(), "118");
}
#[test]
fn ca_package_has_bill_pdf_original_attachment_and_change_tracking() {
    let s = Shop::new();
    let buy = s.buy(100000);
    let (_, first) = s.export("CA_PACKAGE");
    let mut zip = zip::ZipArchive::new(Cursor::new(first)).unwrap();
    let mut manifest = String::new();
    zip.by_name("manifest.json")
        .unwrap()
        .read_to_string(&mut manifest)
        .unwrap();
    let m: Value = serde_json::from_str(&manifest).unwrap();
    assert!(!m["warnings"].as_array().unwrap().is_empty());
    s.write("add_attachment",json!({"invoice_id":buy["id"],"name":"source.pdf","data_base64":STANDARD.encode(b"%PDF-1.4 test supplier original")}));
    let (_, second) = s.export("CA_PACKAGE");
    let mut zip = zip::ZipArchive::new(Cursor::new(second)).unwrap();
    assert!(
        zip.by_name(&format!("bills/{}.pdf", buy["id"].as_str().unwrap()))
            .is_ok()
    );
    let mut changes = String::new();
    zip.by_name("changes-since-last-export.csv")
        .unwrap()
        .read_to_string(&mut changes)
        .unwrap();
    assert!(changes.contains("RELATED_RECORDS_CHANGED"));
}
#[test]
fn encrypted_backup_restores_database_attachments_and_revokes_sessions() {
    let s = Shop::new();
    let buy = s.buy(100000);
    s.write("add_attachment",json!({"invoice_id":buy["id"],"name":"bill.pdf","data_base64":STANDARD.encode(b"%PDF-1.4 original")}));
    let backup = s.read("backup_create", json!({"password":"BackupPassphrase123"}));
    let file = s.read("file_read", json!({"kind":"backup","id":backup["id"]}));
    let p = json!({"password":"BackupPassphrase123","data_base64":file["data_base64"]});
    assert!(
        s.e.execute(
            "backup_preview",
            json!({"password":"wrong","data_base64":file["data_base64"]}),
            &s.token
        )
        .is_err()
    );
    let preview = s.read("backup_preview", p.clone());
    s.write("post_invoice", s.input("SALE", 10000));
    let mut restore = p;
    restore["confirm_company_name"] = json!("Test Hardware");
    restore["verified_sha256"] = preview["backup_sha256"].clone();
    let result = s.read("backup_restore", restore);
    assert_eq!(result["restored"], true);
    assert!(s.e.execute("products", json!({}), &s.token).is_err());
    let login =
        s.e.execute(
            "login",
            json!({"username":"owner","password":"StrongPassword123"}),
            "",
        )
        .unwrap();
    let integrity =
        s.e.execute("integrity", json!({}), login["token"].as_str().unwrap())
            .unwrap();
    assert_eq!(integrity["ok"], true);
}
#[test]
fn import_preview_does_not_write_and_commit_is_atomic() {
    let s = Shop::new();
    let csv = "sku,name,base_unit,retail_rupees,opening_qty,opening_value_rupees\nA,Good,PCS,10,5,25\n0001,Duplicate,PCS,10,0,0\n";
    let p = json!({"kind":"PRODUCTS","name":"products.csv","data_base64":STANDARD.encode(csv),"business_date":"2026-12-13"});
    let preview = s.read("import_preview", p.clone());
    assert_eq!(preview["valid"], false);
    assert_eq!(s.read("products", json!({}))["total"], 1);
    let mut commit = p;
    commit["key"] = json!("atomic-import-key");
    assert!(s.e.execute("import_commit", commit, &s.token).is_err());
    assert_eq!(s.read("products", json!({}))["total"], 1);
    s.assert_integrity();
}
#[test]
fn migration_reopen_preserves_data_and_checks_checksum() {
    let s = Shop::new();
    s.buy(10000);
    let reopened = Engine::open(&s.e.root).unwrap();
    assert_eq!(
        reopened.execute("bootstrap", json!({}), "").unwrap()["configured"],
        true
    );
    let conn = db::connect(&s.e.root.join("company.sqlite3")).unwrap();
    conn.execute("UPDATE schema_migrations SET checksum='wrong'", [])
        .unwrap();
    assert!(Engine::open(&s.e.root).is_err());
}
