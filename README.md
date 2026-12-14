# ShopLedger — offline retail pilot

A working Windows desktop app with a Rust accounting/inventory engine, React UI, and SQLite storage. It creates sales bills, records purchases and supplier originals, tracks money and dues, exports sales to Excel, and produces CA handoff archives.

See the [user guide](guide.md) for setup, daily operations, sales exports, accountant handoff, backups, and live-preview instructions.

This is a pilot build. Have a practising CA review sample postings and printed tax documents, and test the actual shop printer before entering live books. Direct GST filing, e-invoice/e-way bill integration, cloud sync, warehouses, batch/serial tracking, and direct Tally import are outside this version.

## Use the Windows app

Build the Windows app with `npm run desktop:build` after installing the prerequisites below. Installers and standalone executables are local build artifacts and are excluded from this repository. Pilot binaries are unsigned; the desktop app requires WebView2.

On first launch, create the shop and owner account. No online account or subscription is required. Registered profiles require a GSTIN and state code. GSTIN checks are format checks; they do not verify registration against a government service.

Suggested first steps:

1. Open **Shop settings → Opening cash & bank** to record existing money, where applicable.
2. Add products and opening stock, or use **Shop settings → Import data**. Preview imports before committing.
3. Add customers and suppliers with their registration type. Supplier registration controls whether purchase GST is recorded.
4. Record supplier bills, then attach original PDFs, JPEGs, or PNGs.
5. Use **Billing counter** for sales. A named customer is required for unpaid amounts. Cashiers use configured prices; an owner applies price/discount overrides.
6. Record collections, payments, advances, and expenses in **Payments & expenses**. Allocate an existing advance without recording cash twice. Reconcile cash to retain an expected/actual comparison.
7. Export sales from **Reports & exports**, or prepare a CA package for a date range.
8. Create a verified backup and save a copy outside this PC. An optional passphrase encrypts the ZIP using WinZip AES-256; keep the passphrase separately.

Unconfirmed operations retain a hashed retry key until acknowledged. A cart and its attempted checkout key survive reload; reopening the counter checks whether that bill was already posted before allowing another posting.

The counter supports `/` for search and `F10` to post the bill. The PDF opens in the system PDF reader for printing, or can be saved. A4 and 80 mm layouts are provided. Printing happens after posting: a printer failure cannot undo or duplicate a sale.

## Develop and verify

Prerequisites: Node.js 22.12 or newer, Rust stable with `rustfmt` and `clippy`, Visual Studio C++ Build Tools, and WebView2 on Windows. Lockfiles pin the dependency versions used for this build.

```powershell
git clone https://github.com/drowningFi5h/ShopLedger.git
cd ShopLedger
npm ci
npm run dev
```

This starts the same Rust engine behind a loopback-only development bridge and opens the Vite workspace at `http://127.0.0.1:5173`. The browser bridge is a development tool; the packaged desktop app calls Rust directly through Tauri IPC. Do not expose the bridge on a network.

```powershell
npm run core:test
node --experimental-strip-types tests/numbers.mjs
node --experimental-strip-types tests/retries.mjs
npm run check
npm run build
npm run desktop:dev
npm run desktop:build
```

`scripts/run.mjs` uses a workspace-local Rust toolchain if one exists at `../../work/toolchain`, otherwise your installed `cargo`. A normal checkout only needs a standard Rust installation. Browser tests require Python with `python -m pip install -r tests/requirements.txt`, plus Edge (or adjust the test browser channel).

For an isolated browser test workspace:

```powershell
$env:SHOPLEDGER_DATA = 'C:\your-test-folder\shopledger'
npm run dev
# In another terminal, using Python with the test dependencies:
python tests/e2e.py
python tests/recovery.py
```

Never run the browser test against live shop data: it deliberately creates users, products, bills, and payments.

## Data and recovery

The desktop app stores one company workspace under the operating system's app-data directory for `in.shopledger.desktop`. The development bridge uses `SHOPLEDGER_DATA`, defaulting to `../../work/runtime` relative to the project through the launcher.

```text
company.sqlite3       Authoritative relational records
attachments/          Original supplier files with checksums
exports/              Generated Excel and CA packages
backups/              Verified database + attachment ZIPs
scratch/              Temporary snapshots and export staging
```

The database uses WAL, full synchronous commits, and foreign keys. Do not copy only a live `.sqlite3` file as a backup. Use the app's backup operation, which snapshots SQLite and includes referenced attachments. Daily local backups are made while the app is open; they are unencrypted and are not a substitute for an external copy. Automatic retention/pruning and cloud backup are not implemented.

Restore previews the company, bill count, date, checksums, and database integrity. Type the backup's company name to restore; replacing a different company also requires explicit confirmation. Restoration creates a safety backup and signs out all sessions. Sign in with the credentials contained in the restored database. Generated exports can be recreated after restore; original supplier attachments are included in the backup.

On a replacement PC, create a temporary local workspace, then restore the backup from **Shop settings → Backup & restore**. If a damaged live database prevents startup or safety backup, preserve/rename the entire app-data folder before starting a fresh workspace and restoring. Never delete the only copy of damaged records.

## What the exports mean

- Excel has typed dates, numeric currency/quantity cells, and text SKUs, GSTINs, and bill numbers. Footer totals are numeric. Large detail registers split across worksheets.
- CSVs contain plain decimal amounts. Import identifier columns as text in Excel to preserve leading zeros. Potential formula text is escaped.
- Sales returns have negative signs in registers. Payments are separate cash flows; credit sales are not collections.
- Paid/outstanding columns are current at the export snapshot, not historical period-end balances.
- Product/category filters select complete matching invoices, including every line, so totals reconcile.
- A CA package includes purchases, returns, supporting files, period-wide payment/expense/journal CSVs, a manifest, warnings, and changes since the prior package with the same period and filters.
- Purchase GST recorded separately is pending accountant review, not a claim that ITC is eligible or filed. Expense entries currently record gross amounts; expense ITC classification remains an external CA task.
- Exporting does not mark GST as filed or lock a period.

## Pilot limits and deployment gates

Weighted-average valuation follows posting order. Backdated entries do not recalculate historical posted COGS. The app blocks negative stock; record missing receipts or an authorised correction first. Returns reference the original bill and cannot exceed original quantities. Purchase-return valuation differences are posted explicitly.

The interface and invoice renderer target English text with an embedded Noto Sans font. Indic-script shaping and printer-specific calibration need separate work. Templates have not been validated for UTGST, cess, reverse charge, exports/SEZ, or mixed/exempt-supply billing. Exclude those workflows from live pilot use until the CA review establishes the required implementation. Local role checks protect normal app operations, not a PC administrator who can rewrite the database or app. Local audit chains and reconciliation expose inconsistencies but are not independent proof against a fully compromised computer.

Sessions last eight hours and are held in memory; restarting requires sign-in. Owner credential recovery, account deactivation/reset UI, signed installers, automatic app updates, and a formal migration/restore drill on shop hardware remain commercial rollout work. Keep owner credentials and an external backup before a pilot.

See [database design](docs/database.md), [accounting examples](docs/accounting.md), [API contract](docs/api.md), and [validation notes](docs/validation.md).

## Three-day development plan

- **Day 1:** Establish the workspace, database, double-entry ledger, inventory posting, sales exports, invoice PDFs, and backup recovery.
- **Day 2:** Connect the preview API and build the application shell, billing, product, purchase, and party workflows.
- **Day 3:** Complete reporting and business settings, package the desktop app, validate workflows, and document shop and accountant handoff.

The initial 13 commits organize an existing working pilot into these three development phases. Their dates on 12-14 December 2026 are reconstructed for this initial import, rather than a record of when each feature was originally written.
