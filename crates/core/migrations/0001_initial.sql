CREATE TABLE schema_migrations(version INTEGER PRIMARY KEY, checksum TEXT NOT NULL, applied_at TEXT NOT NULL);
CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);
CREATE TABLE company(
 id TEXT PRIMARY KEY, name TEXT NOT NULL, gstin TEXT, state_code TEXT NOT NULL,
 address TEXT NOT NULL DEFAULT '', phone TEXT NOT NULL DEFAULT '',
 tax_regime TEXT NOT NULL CHECK(tax_regime IN ('REGULAR','COMPOSITION','UNREGISTERED')),
 created_at TEXT NOT NULL
);
CREATE TABLE tax_profiles(id TEXT PRIMARY KEY, company_id TEXT NOT NULL REFERENCES company(id), regime TEXT NOT NULL, gstin TEXT, state_code TEXT NOT NULL, effective_from TEXT NOT NULL, created_at TEXT NOT NULL);
CREATE TABLE users(id TEXT PRIMARY KEY, username TEXT NOT NULL UNIQUE COLLATE NOCASE, name TEXT NOT NULL, password_hash TEXT NOT NULL, role TEXT NOT NULL CHECK(role IN ('OWNER','CASHIER','ACCOUNTANT')), active INTEGER NOT NULL DEFAULT 1 CHECK(active IN(0,1)), created_at TEXT NOT NULL);
CREATE TABLE financial_years(id TEXT PRIMARY KEY, label TEXT NOT NULL UNIQUE, start_date TEXT NOT NULL, end_date TEXT NOT NULL, lock_before_date TEXT, CHECK(start_date<end_date));
CREATE TABLE document_sequences(fy_id TEXT NOT NULL REFERENCES financial_years(id), kind TEXT NOT NULL, next_number INTEGER NOT NULL CHECK(next_number>0), PRIMARY KEY(fy_id,kind));
CREATE TABLE products(
 id TEXT PRIMARY KEY, sku TEXT NOT NULL UNIQUE, barcode TEXT NOT NULL DEFAULT '', name TEXT NOT NULL,
 category TEXT NOT NULL DEFAULT '', hsn TEXT NOT NULL DEFAULT '', base_unit TEXT NOT NULL,
 precision INTEGER NOT NULL CHECK(precision BETWEEN 0 AND 4), gst_bps INTEGER NOT NULL CHECK(gst_bps BETWEEN 0 AND 10000),
 tax_category TEXT NOT NULL DEFAULT 'TAXABLE' CHECK(tax_category IN('TAXABLE','NIL','EXEMPT','NON_GST')),
 inclusive INTEGER NOT NULL DEFAULT 1 CHECK(inclusive IN(0,1)), retail_paise INTEGER NOT NULL CHECK(retail_paise>=0),
 wholesale_paise INTEGER NOT NULL CHECK(wholesale_paise>=0), low_stock_qty INTEGER NOT NULL DEFAULT 0 CHECK(low_stock_qty>=0),
 active INTEGER NOT NULL DEFAULT 1 CHECK(active IN(0,1)), created_at TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE TABLE product_units(product_id TEXT NOT NULL REFERENCES products(id), unit TEXT NOT NULL, factor INTEGER NOT NULL CHECK(factor>0), PRIMARY KEY(product_id,unit));
CREATE VIRTUAL TABLE products_fts USING fts5(name,sku,barcode,category, content='products',content_rowid='rowid');
CREATE TRIGGER products_fts_ai AFTER INSERT ON products BEGIN INSERT INTO products_fts(rowid,name,sku,barcode,category) VALUES(new.rowid,new.name,new.sku,new.barcode,new.category); END;
CREATE TRIGGER products_fts_au AFTER UPDATE ON products BEGIN INSERT INTO products_fts(products_fts,rowid,name,sku,barcode,category) VALUES('delete',old.rowid,old.name,old.sku,old.barcode,old.category); INSERT INTO products_fts(rowid,name,sku,barcode,category) VALUES(new.rowid,new.name,new.sku,new.barcode,new.category); END;
CREATE TABLE parties(id TEXT PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN('CUSTOMER','SUPPLIER','BOTH')), phone TEXT NOT NULL DEFAULT '', gstin TEXT NOT NULL DEFAULT '', state_code TEXT NOT NULL, address TEXT NOT NULL DEFAULT '', tax_regime TEXT NOT NULL DEFAULT 'UNREGISTERED' CHECK(tax_regime IN('REGULAR','COMPOSITION','UNREGISTERED')), price_tier TEXT NOT NULL DEFAULT 'RETAIL' CHECK(price_tier IN('RETAIL','WHOLESALE')), created_at TEXT NOT NULL);
CREATE TABLE accounts(code TEXT PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN('ASSET','LIABILITY','EQUITY','INCOME','EXPENSE')));
INSERT INTO accounts VALUES
 ('CASH','Cash','ASSET'),('BANK','Bank / UPI / Card','ASSET'),('AR','Customer receivables','ASSET'),('AP','Supplier payables','LIABILITY'),
 ('INVENTORY','Inventory','ASSET'),('SALES','Sales','INCOME'),('COGS','Cost of goods sold','EXPENSE'),('EXPENSE','Operating expenses','EXPENSE'),
 ('INPUT_CGST','Input CGST pending CA review','ASSET'),('INPUT_SGST','Input SGST pending CA review','ASSET'),('INPUT_IGST','Input IGST pending CA review','ASSET'),
 ('OUTPUT_CGST','Output CGST','LIABILITY'),('OUTPUT_SGST','Output SGST','LIABILITY'),('OUTPUT_IGST','Output IGST','LIABILITY'),('OPENING','Opening balance equity','EQUITY'),('STOCK_ADJUST','Stock adjustment','EXPENSE'),('PURCHASE_VARIANCE','Purchase return valuation difference','INCOME');
CREATE TABLE invoices(
 id TEXT PRIMARY KEY, fy_id TEXT NOT NULL REFERENCES financial_years(id),
 kind TEXT NOT NULL CHECK(kind IN('SALE','PURCHASE','SALE_RETURN','PURCHASE_RETURN')),
 status TEXT NOT NULL CHECK(status IN('DRAFT','HELD','POSTED')),
 number TEXT, supplier_number TEXT NOT NULL DEFAULT '', business_date TEXT NOT NULL,
 party_id TEXT REFERENCES parties(id), party_snapshot TEXT NOT NULL, company_snapshot TEXT NOT NULL,
 tax_regime TEXT NOT NULL, place_of_supply TEXT NOT NULL, original_id TEXT REFERENCES invoices(id),
 subtotal_paise INTEGER NOT NULL DEFAULT 0, discount_paise INTEGER NOT NULL DEFAULT 0,
 taxable_paise INTEGER NOT NULL DEFAULT 0, cgst_paise INTEGER NOT NULL DEFAULT 0, sgst_paise INTEGER NOT NULL DEFAULT 0, igst_paise INTEGER NOT NULL DEFAULT 0,
 total_paise INTEGER NOT NULL DEFAULT 0 CHECK(total_paise>=0), input_tax_recoverable INTEGER NOT NULL DEFAULT 0 CHECK(input_tax_recoverable IN(0,1)),
 notes TEXT NOT NULL DEFAULT '', created_by TEXT NOT NULL REFERENCES users(id), created_at TEXT NOT NULL, posted_at TEXT,
 UNIQUE(fy_id,number), CHECK(status!='POSTED' OR(number IS NOT NULL AND posted_at IS NOT NULL))
);
CREATE UNIQUE INDEX unique_supplier_bill ON invoices(party_id,supplier_number,fy_id) WHERE kind='PURCHASE' AND status='POSTED' AND supplier_number!='';
CREATE INDEX invoice_period ON invoices(business_date,status,kind);
CREATE INDEX invoice_party ON invoices(party_id,business_date);
CREATE TABLE invoice_items(
 id TEXT PRIMARY KEY, invoice_id TEXT NOT NULL REFERENCES invoices(id), product_id TEXT NOT NULL REFERENCES products(id),
 original_line_id TEXT REFERENCES invoice_items(id), position INTEGER NOT NULL,
 sku TEXT NOT NULL, description TEXT NOT NULL, hsn TEXT NOT NULL, category TEXT NOT NULL,
 qty INTEGER NOT NULL CHECK(qty>0), unit TEXT NOT NULL, unit_factor INTEGER NOT NULL CHECK(unit_factor>0),
 base_qty INTEGER NOT NULL CHECK(base_qty>0), base_unit TEXT NOT NULL,
 unit_price_paise INTEGER NOT NULL CHECK(unit_price_paise>=0), discount_paise INTEGER NOT NULL CHECK(discount_paise>=0),
 inclusive INTEGER NOT NULL CHECK(inclusive IN(0,1)), gst_bps INTEGER NOT NULL, tax_category TEXT NOT NULL,
 taxable_paise INTEGER NOT NULL CHECK(taxable_paise>=0), cgst_paise INTEGER NOT NULL CHECK(cgst_paise>=0), sgst_paise INTEGER NOT NULL CHECK(sgst_paise>=0), igst_paise INTEGER NOT NULL CHECK(igst_paise>=0),
 total_paise INTEGER NOT NULL CHECK(total_paise>=0), cost_paise INTEGER NOT NULL CHECK(cost_paise>=0), UNIQUE(invoice_id,position)
);
CREATE INDEX items_product ON invoice_items(product_id,invoice_id);
CREATE INDEX items_original ON invoice_items(original_line_id);
CREATE TABLE stock_balances(product_id TEXT PRIMARY KEY REFERENCES products(id), qty INTEGER NOT NULL DEFAULT 0 CHECK(qty>=0), value_paise INTEGER NOT NULL DEFAULT 0 CHECK(value_paise>=0));
CREATE TABLE inventory_movements(id TEXT PRIMARY KEY, product_id TEXT NOT NULL REFERENCES products(id), qty_delta INTEGER NOT NULL CHECK(qty_delta!=0), value_delta_paise INTEGER NOT NULL, kind TEXT NOT NULL, ref_id TEXT NOT NULL, line_id TEXT REFERENCES invoice_items(id), reason TEXT NOT NULL, created_by TEXT NOT NULL REFERENCES users(id), created_at TEXT NOT NULL);
CREATE INDEX movement_product ON inventory_movements(product_id,created_at);
CREATE TABLE journal_entries(id TEXT PRIMARY KEY, business_date TEXT NOT NULL, ref_kind TEXT NOT NULL, ref_id TEXT NOT NULL, narration TEXT NOT NULL, created_by TEXT NOT NULL REFERENCES users(id), created_at TEXT NOT NULL);
CREATE TABLE journal_lines(id TEXT PRIMARY KEY, entry_id TEXT NOT NULL REFERENCES journal_entries(id), account_code TEXT NOT NULL REFERENCES accounts(code), party_id TEXT REFERENCES parties(id), debit_paise INTEGER NOT NULL DEFAULT 0, credit_paise INTEGER NOT NULL DEFAULT 0, CHECK((debit_paise>0 AND credit_paise=0) OR(credit_paise>0 AND debit_paise=0)));
CREATE INDEX journal_account ON journal_lines(account_code,entry_id);
CREATE INDEX journal_party ON journal_lines(party_id,account_code);
CREATE TABLE payments(id TEXT PRIMARY KEY, kind TEXT NOT NULL CHECK(kind IN('RECEIPT','PAYMENT','REFUND_OUT','REFUND_IN')), party_id TEXT REFERENCES parties(id), business_date TEXT NOT NULL, amount_paise INTEGER NOT NULL CHECK(amount_paise>0), mode TEXT NOT NULL CHECK(mode IN('CASH','UPI','CARD','BANK')), reference TEXT NOT NULL, notes TEXT NOT NULL, created_by TEXT NOT NULL REFERENCES users(id), created_at TEXT NOT NULL);
CREATE TABLE payment_allocations(id TEXT PRIMARY KEY, payment_id TEXT NOT NULL REFERENCES payments(id), invoice_id TEXT NOT NULL REFERENCES invoices(id), amount_paise INTEGER NOT NULL CHECK(amount_paise>0));
CREATE INDEX allocation_invoice ON payment_allocations(invoice_id);
CREATE INDEX allocation_payment ON payment_allocations(payment_id);
CREATE TABLE expenses(id TEXT PRIMARY KEY, business_date TEXT NOT NULL, description TEXT NOT NULL, category TEXT NOT NULL, amount_paise INTEGER NOT NULL CHECK(amount_paise>0), mode TEXT NOT NULL CHECK(mode IN('CASH','UPI','CARD','BANK')), created_by TEXT NOT NULL REFERENCES users(id), created_at TEXT NOT NULL);
CREATE TABLE attachments(id TEXT PRIMARY KEY, invoice_id TEXT NOT NULL REFERENCES invoices(id), original_name TEXT NOT NULL, stored_name TEXT NOT NULL UNIQUE, mime TEXT NOT NULL, sha256 TEXT NOT NULL, size INTEGER NOT NULL, created_by TEXT NOT NULL REFERENCES users(id), created_at TEXT NOT NULL);
CREATE TABLE drafts(id TEXT PRIMARY KEY,payload TEXT NOT NULL,created_by TEXT NOT NULL REFERENCES users(id),updated_at TEXT NOT NULL);
CREATE TABLE audit_logs(seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE, actor_id TEXT NOT NULL REFERENCES users(id), action TEXT NOT NULL, entity_id TEXT NOT NULL, payload TEXT NOT NULL, created_at TEXT NOT NULL, prev_hash TEXT NOT NULL, row_hash TEXT NOT NULL);
CREATE TABLE idempotency(key TEXT PRIMARY KEY, actor_id TEXT NOT NULL REFERENCES users(id), command TEXT NOT NULL, payload_hash TEXT NOT NULL, response TEXT NOT NULL, created_at TEXT NOT NULL);
CREATE TABLE export_runs(id TEXT PRIMARY KEY, kind TEXT NOT NULL, from_date TEXT NOT NULL, to_date TEXT NOT NULL, filters TEXT NOT NULL, created_by TEXT NOT NULL REFERENCES users(id), created_at TEXT NOT NULL, status TEXT NOT NULL CHECK(status IN('RUNNING','COMPLETE','CANCELLED','FAILED')), file_name TEXT, sha256 TEXT);
CREATE TABLE export_documents(export_id TEXT NOT NULL REFERENCES export_runs(id), invoice_id TEXT NOT NULL REFERENCES invoices(id), fingerprint TEXT NOT NULL, PRIMARY KEY(export_id,invoice_id));
CREATE TRIGGER invoice_update_guard BEFORE UPDATE ON invoices WHEN old.status='POSTED' BEGIN SELECT RAISE(ABORT,'Posted documents are immutable; create a linked correction'); END;
CREATE TRIGGER invoice_delete_guard BEFORE DELETE ON invoices WHEN old.status='POSTED' BEGIN SELECT RAISE(ABORT,'Posted documents cannot be deleted'); END;
CREATE TRIGGER item_insert_guard BEFORE INSERT ON invoice_items WHEN (SELECT status FROM invoices WHERE id=new.invoice_id)='POSTED' BEGIN SELECT RAISE(ABORT,'Posted document lines are immutable'); END;
CREATE TRIGGER item_update_guard BEFORE UPDATE ON invoice_items WHEN (SELECT status FROM invoices WHERE id=old.invoice_id)='POSTED' BEGIN SELECT RAISE(ABORT,'Posted document lines are immutable'); END;
CREATE TRIGGER item_delete_guard BEFORE DELETE ON invoice_items WHEN (SELECT status FROM invoices WHERE id=old.invoice_id)='POSTED' BEGIN SELECT RAISE(ABORT,'Posted document lines are immutable'); END;
CREATE TRIGGER journal_update_guard BEFORE UPDATE ON journal_entries BEGIN SELECT RAISE(ABORT,'Journal entries are append-only'); END;
CREATE TRIGGER journal_delete_guard BEFORE DELETE ON journal_entries BEGIN SELECT RAISE(ABORT,'Journal entries are append-only'); END;
CREATE TRIGGER journal_line_update_guard BEFORE UPDATE ON journal_lines BEGIN SELECT RAISE(ABORT,'Journal lines are append-only'); END;
CREATE TRIGGER journal_line_delete_guard BEFORE DELETE ON journal_lines BEGIN SELECT RAISE(ABORT,'Journal lines are append-only'); END;
CREATE TRIGGER movement_update_guard BEFORE UPDATE ON inventory_movements BEGIN SELECT RAISE(ABORT,'Inventory movements are append-only'); END;
CREATE TRIGGER movement_delete_guard BEFORE DELETE ON inventory_movements BEGIN SELECT RAISE(ABORT,'Inventory movements are append-only'); END;
CREATE TRIGGER audit_update_guard BEFORE UPDATE ON audit_logs BEGIN SELECT RAISE(ABORT,'Audit events are append-only'); END;
CREATE TRIGGER audit_delete_guard BEFORE DELETE ON audit_logs BEGIN SELECT RAISE(ABORT,'Audit events are append-only'); END;
CREATE TRIGGER payment_update_guard BEFORE UPDATE ON payments BEGIN SELECT RAISE(ABORT,'Payments are immutable'); END;
CREATE TRIGGER payment_delete_guard BEFORE DELETE ON payments BEGIN SELECT RAISE(ABORT,'Payments are immutable'); END;
CREATE TRIGGER allocation_update_guard BEFORE UPDATE ON payment_allocations BEGIN SELECT RAISE(ABORT,'Payment allocations are immutable'); END;
CREATE TRIGGER allocation_delete_guard BEFORE DELETE ON payment_allocations BEGIN SELECT RAISE(ABORT,'Payment allocations are immutable'); END;
CREATE TRIGGER expense_update_guard BEFORE UPDATE ON expenses BEGIN SELECT RAISE(ABORT,'Expenses are immutable'); END;
CREATE TRIGGER expense_delete_guard BEFORE DELETE ON expenses BEGIN SELECT RAISE(ABORT,'Expenses are immutable'); END;
