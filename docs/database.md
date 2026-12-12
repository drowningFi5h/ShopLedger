# Database design

The executable migration is `crates/core/migrations/0001_initial.sql`. It is the source of truth; this document explains the relationships and invariants. Each company workspace has a separate database and managed attachment directory.

```mermaid
erDiagram
    COMPANY ||--o{ TAX_PROFILES : versions
    USERS ||--o{ INVOICES : posts
    FINANCIAL_YEARS ||--o{ INVOICES : groups
    FINANCIAL_YEARS ||--o{ DOCUMENT_SEQUENCES : numbers
    PARTIES o|--o{ INVOICES : trades
    INVOICES ||--|{ INVOICE_ITEMS : contains
    INVOICES o|--o{ INVOICES : corrects
    INVOICE_ITEMS o|--o{ INVOICE_ITEMS : returns
    PRODUCTS ||--|{ PRODUCT_UNITS : converts
    PRODUCTS ||--o{ INVOICE_ITEMS : snapshots
    PRODUCTS ||--o{ INVENTORY_MOVEMENTS : moves
    PRODUCTS ||--|| STOCK_BALANCES : projects
    INVOICE_ITEMS o|--o{ INVENTORY_MOVEMENTS : generates
    PARTIES o|--o{ PAYMENTS : settles
    PAYMENTS ||--o{ PAYMENT_ALLOCATIONS : allocates
    INVOICES ||--o{ PAYMENT_ALLOCATIONS : receives
    JOURNAL_ENTRIES ||--|{ JOURNAL_LINES : balances
    ACCOUNTS ||--o{ JOURNAL_LINES : classifies
    PARTIES o|--o{ JOURNAL_LINES : subledger
    INVOICES ||--o{ ATTACHMENTS : supports
    EXPORT_RUNS ||--o{ EXPORT_DOCUMENTS : manifests
    INVOICES ||--o{ EXPORT_DOCUMENTS : fingerprints
```

## Conventions

- UUIDv7 text primary keys; sequences scoped by financial year and document kind.
- Posted money uses integer paise. Quantity and conversion factors use integers scaled by 10,000. Rates use basis points; `1800` means 18%.
- Arithmetic uses checked `i128` intermediates with deterministic half-up rounding. Product precision is enforced after unit conversion.
- UTC event timestamps and separate local business dates. Financial years run April–March. State codes and tax profiles are explicit.
- Core money relationships use foreign keys. JSON is limited to snapshots, flexible settings, draft payloads, audit events, and export metadata.
- Indexes support invoice date/party filters, invoice-item product/original references, account/party ledger queries, payment allocations, and product stock movements. Product search uses maintained FTS5 triggers.

## Posting boundary

`post_invoice` obtains the single database writer and begins an immediate transaction. It validates the session permission, business date/period lock, party, units, quantities, prices, and stock, assigns a number, inserts document snapshots and lines, posts movements and balanced journals, records tenders/allocations, writes an audit event, and stores the idempotent response. Every step commits together or rolls back.

Printing and original-file uploads happen separately, after posting. Neither failure can cause a second sale. File uploads use generated names; original filenames are metadata only. Backups include only referenced attachment files.

Posted invoice headers and lines, journal rows, inventory movements, payments, allocations, expenses, and audit events have update/delete guards. Returns and subsequent payment allocations append records rather than overwriting history. Stock balances are derived and can be rebuilt from movements through the owner-only `rebuild_stock` operation.

Payments can settle multiple invoices; multiple payments can settle an invoice. Additional allocations from the same existing payment are append-only and cannot exceed its unused amount. Customer and supplier subledgers are separate AR/AP controls, including for parties marked BOTH. Unallocated money remains an advance on the party ledger.

Cash counts are retained as audit events with expected, declared, and variance amounts. They do not create money or silently post a balancing entry.

## Historical records and costing

Invoice lines snapshot SKU, description, HSN, category, prices, entered/base units, conversion, tax treatment, totals, and stock cost. Documents snapshot seller and recipient details. Product edits affect future documents; base stock unit/precision cannot change once movements exist. Returns use original snapshots even when a pack conversion changes later.

Stock balances store total quantity and total paise value. Weighted-average COGS is derived at posting; emptying a balance consumes the remaining value. Partial sales returns restore original COGS, with the last return absorbing rounding remainders. Purchase returns remove current weighted-average value and explicitly post the difference from the original bill value.

## Evolution and recovery

`schema_migrations` and `PRAGMA user_version` record the schema. Startup verifies the released migration checksum and refuses newer schemas. Migration writes are transactional, preserving the old state on failure. Add future numbered migrations and extend the runner; never rewrite a migration already distributed to shops. Snapshot and verify the existing database before a future upgrade.

Export workers snapshot the database and work outside the live writer. An export records its filters, creator, file checksum, and document fingerprints. Interrupted jobs become failed on startup. A same-period, same-filter CA export compares the prior fingerprints and identifies added documents or changes to related attachments/settlements.

Backups snapshot SQLite and preserve attachments with a manifest and per-file checksums. Restoration validates the archive paths, expanded size, database integrity, foreign keys, and attachment contents before replacing the current workspace. See README for recovery of an installation whose existing database cannot be opened.
