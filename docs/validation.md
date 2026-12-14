# Validation and pilot acceptance

Automated results: **26 Rust workflow tests passed**, 8 financial input/format regression checks, TypeScript, and Clippy checks passed, and the headless Edge trading/export workflow passed, including a partial sales return. Exported PDFs, workbooks, and archives were independently parsed. Lost-confirmation and page-reload recovery tests passed without duplicate sales. Test data is isolated under the task's `work` directory; packaged binaries start with a fresh user workspace.

## Automated checks

- Rust workflow tests exercise balanced posting, inventory valuation, negative-stock rejection and sequence rollback, box/piece conversion, fractional precision, idempotency, partial returns, composition purchases/sales, historical snapshots, posted-record immutability, period locks, permissions, Excel data types, CA package changes, encrypted restore, imports, and migration checksums.
- Additional tests cover simultaneous last-item sales, advances without duplicate cash, conversion changes followed by historical returns, paise remainders, cash counts, and export filename isolation.
- TypeScript build checks the entire interface. Clippy and Rust formatting check the core/development code.
- Browser tests operate onboarding, catalogue/opening stock, a supplier purchase with original attachment, a partial credit sale, PDF export, Excel export, CA packaging, record verification, and a narrow viewport. Exported PDFs, spreadsheets, and ZIP contents are independently read by Python libraries.
- Windows Tauri compilation and NSIS packaging verify that the desktop application and offline installer can be produced on this machine. Building an installer does not establish that it has been installed or that every physical printer works.

## Before live books

1. Have the pilot CA review document headings/required fields, registration profiles, purchase-tax handling, rounding, return documents, and the chart of accounts against that shop's actual activity.
2. Print A4 and thermal samples on the shop's actual drivers and paper. Confirm scaling, pagination, totals, and legibility.
3. Reconcile a sample month against the current bookkeeping process, including dues, advances, refunds, and supplier originals.
4. Restore an encrypted backup on a replacement PC using the retained passphrase and restored user credentials; compare bill count, attachments, trial balance, and inventory value.
5. Run on the intended 4 GB/HDD shop PC with a representative catalogue and trading history. Large exports use row-wise XLSX writing. Native saves keep artifact bytes out of the UI bridge; browser-development downloads and file uploads use base64. Profile the Rust file read/copy and attachment flow with real files.
6. Obtain a code-signing certificate and test signed installation/update behavior before broad commercial distribution.

No real-shop pilot, CA signoff, physical printer test, signed distribution, or measured low-spec-hardware acceptance has been performed by this coding task.
