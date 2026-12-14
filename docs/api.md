# Local API contract

Desktop calls `invoke('request', { command, payload, token })`. The development bridge accepts JSON `POST /api/command` with those same fields and returns `{ ok: true, data }` or `{ ok: false, error }`. It listens only on `127.0.0.1:4319`, rejects cross-site browser origins, and does not allow native file writes. It is not a production HTTP service.

The React DTOs are in `src/api.ts`; authoritative Rust inputs/outputs are in `crates/core/src/model.rs`. Browser integration tests exercise this shared contract.

| Commands                                                            | Behavior                                                          |
| ------------------------------------------------------------------- | ----------------------------------------------------------------- |
| `bootstrap`, `setup`, `login`, `logout`, `me`, `request_status`     | Local setup and in-memory authenticated sessions                  |
| `products`, `product`, `categories`                                 | Paged FTS catalogue; cost fields require permission               |
| `create_product`, `update_product`, `adjust_stock`, `rebuild_stock` | Owner-controlled catalogue and stock changes                      |
| `parties`, `create_party`, `opening_balance`                        | Party master and opening balances                                 |
| `quote`, `post_invoice`, `invoice`, `invoices`                      | Calculated quote, atomic posting, details, paged register         |
| `save_draft`, `drafts`, `delete_draft`                              | Per-user held bills; no numbering or stock commitment             |
| `record_payment`, `apply_advance`, `record_expense`, `money`        | Money movements and append-only allocations                       |
| `cash_book`, `record_cash_count`                                    | Expected cash, retained counts, and variance                      |
| `dashboard`, `ledger`, `trial_balance`, `integrity`                 | Operational summaries and reconciliation                          |
| `add_attachment`, `file_info`, `file_read`, `file_save`             | Original files and generated documents; file-save is desktop only |
| `export_start`, `export_status`, `export_cancel`, `export_history`  | Background XLSX/CSV/CA exports                                    |
| `backup_create`, `backup_preview`, `backup_restore`                 | Verified archives and confirmed restore                           |
| `settings`, `update_company`, `lock_period`, `users`, `create_user` | Owner configuration and access                                    |
| `import_preview`, `import_commit`                                   | Validated Excel/CSV onboarding                                    |

Mutating business commands require a caller-generated `key` (8–128 characters). Repeating an identical request returns the original saved response. Reusing its key for another actor, command, or different payload fails. The UI retains pending request keys locally across reauthentication. Checkout snapshots preserve the attempted key and full cart/payment fields; `request_status` can retrieve only that actor's committed response, allowing recovery when stock has already been deducted. User creation excludes the plaintext password from the persisted request fingerprint so the idempotency store does not become a fast password verifier. The original created user's password is never replaced by retrying a key.

`post_invoice` takes `kind` (`SALE`, `PURCHASE`, `SALE_RETURN`, `PURCHASE_RETURN`), `business_date`, optional `party_id`, `place_of_supply`, supplier bill number where applicable, line inputs, and optional tenders. Each line uses integer `qty` (×10,000), `unit_price_paise`, `discount_paise`, unit name, and product ID. Returns also require original document/line IDs. Payments cannot exceed the bill total; a walk-in document must be settled immediately.

`export_start` takes `kind` (`SALES_XLSX`, `SALES_CSV`, `CA_PACKAGE`) and `filters` with required `from_date`/`to_date`; optional party/product/category/user/document-type fields default to all. `include_cost` defaults false. Jobs return an ID, progress, and a completed artifact reference or error. Cancellation never changes trading records.

`file_read` resolves an authorized artifact ID (`invoice`, `attachment`, `export`, or `backup`) rather than accepting a caller-supplied source path. It returns filename, MIME, and base64 data. Desktop saves request only file metadata before a native destination picker; file bytes stay in Rust instead of crossing the UI bridge. The separate native `open_invoice` command writes an authorized generated PDF into app cache and opens the system PDF reader.

Cashier permissions allow sales, receipts, customer entry, drafts, and sales printing. They do not expose purchase records or stock cost, allow price overrides, or permit exports. Accountants can manage purchases, payments, returns, expenses, and exports. Owners manage configuration and recovery. Sessions expire after eight hours and are revoked by restore.
