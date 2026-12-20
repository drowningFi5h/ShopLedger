# ShopLedger user guide

This guide covers the current pilot for a single billing PC: sales, purchases, inventory, receipts, payments, and digital records for a Chartered Accountant (CA). Records are stored locally and billing works without an internet connection.

## Live preview and development

The current preview is available at [http://127.0.0.1:5173/](http://127.0.0.1:5173/) while the development server is running.

- **Demo username:** `demo`
- **Demo password:** `DemoShop123!`
- The preview uses fictional records in `work/live-preview-data`, separate from the packaged application's records.
- Request changes to wording, layout, or behaviour while reviewing the app. Saved interface changes appear automatically; a browser refresh may occasionally be needed.
- The existing EXE and installer represent the previous packaged build. Preview changes are included when a new desktop build is made.

To restart development, open a terminal in `outputs/shopledger` and run `npm run dev`. Node.js and Rust must be installed; see [README.md](README.md) for prerequisites. Set `SHOPLEDGER_DATA` to the intended demo folder before starting if you want to reuse its records. Otherwise, the launcher uses `work/runtime`. Only run one development instance at a time.

## 1. Set up the business

On first launch, enter the legal business name, address, state code, phone number, and tax registration type. Registered businesses must provide a GSTIN. Create an owner username and password with at least eight characters.

Select the profile that applies to the business: **Regular GST**, **Composition**, or **Unregistered**. GSTIN validation checks its format; it does not confirm registration with a government service. Have the accountant confirm the profile and tax settings before using live records.

Under **Shop settings**:

1. Review **Business details**. Posted bills retain the business details and tax treatment used at issue.
2. Use **Opening cash & bank** to record existing cash and bank balances at the starting date. Do not record these amounts again as receipts.
3. Use **Team access** to create individual user accounts.

| Role       | Typical access                                                                                |
| ---------- | --------------------------------------------------------------------------------------------- |
| Owner      | Billing, purchases, inventory, accounts, exports, settings, backups, and user management      |
| Cashier    | Billing and customer receipts; restricted stock-cost, export, and price access                |
| Accountant | Purchases, returns, financial records, and exports; no sales-counter or owner-settings access |

Keep the owner credentials securely. Password reset and account deactivation screens are not included in this pilot.

## 2. Add products and opening stock

Open **Stock & products → Add product**.

- Enter a unique SKU, product name, category, and optional barcode.
- Choose a base stock unit and quantity precision for whole or fractional quantities.
- Enter retail and wholesale prices, HSN, GST rate, tax category, and low-stock alert quantity.
- Add a fixed pack conversion when needed, for example `1 BOX = 12 PCS`. Stock remains recorded in the base unit.
- Enter opening quantity, opening date, and **total opening stock cost**. For 10 items costing ₹50 each, the total opening stock cost is ₹500.

For bulk setup, open **Shop settings → Import data**, choose the import type, and download its template. Upload an Excel workbook or UTF-8 CSV, select the opening date, and use **Preview import**. Correct all validation errors before importing. The first Excel worksheet is used, with a limit of 10,000 rows per file.

Use authorised stock adjustments for documented physical-count corrections, damage, or loss. Record genuine purchases as purchases rather than stock adjustments.

## 3. Add customers and suppliers

Open **Customers & suppliers → Add party**. Choose Customer, Supplier, or Both, and enter the contact details, registration type, GSTIN where applicable, state code, and default price tier.

Enter opening receivables or payables only for amounts already outstanding when starting these books. Negative balances represent advances or credits. A named customer is required when a sale leaves an unpaid balance.

## 4. Record purchases and supplier documents

1. Open **Purchases → Record purchase** and select the supplier.
2. Enter the supplier invoice number, bill date, and place of supply.
3. Add products and verify quantities, units, prices, discounts, and whether prices include tax.
4. Review the input-GST option with the accountant. GST recorded separately remains pending accountant review; recording it does not establish input-tax-credit eligibility.
5. Enter the payment details and select **Post purchase**.
6. Select **View bill, print & attach files** and attach the original supplier PDF, JPEG, or PNG. Individual attachments are limited to 20 MB.

The purchase updates inventory, supplier balances, and accounting records. Open it later from the purchase register to view or attach supporting documents.

## 5. Create sales bills and returns

1. Open **Billing counter** and search by product name, SKU, or barcode.
2. Select products and review the quantity, unit, price, and tax details. Price and discount overrides require owner access.
3. Choose the customer where required, bill date, and place of supply.
4. Choose the payment method. Use split payment for two methods, or credit/partial payment for a named customer.
5. Review the total and select **Complete bill**.
6. Open the saved bill to download its PDF or print using the A4 or 80 mm layout.

| Shortcut | Action                                      |
| -------- | ------------------------------------------- |
| `/`      | Focus product search at the billing counter |
| `F10`    | Submit the current bill after validation    |

Use **Hold** to save an unfinished sale and **Held bills** to resume it. Held bills do not post sales or reduce stock. Stock is checked again when completing a bill.

Posting saves the bill, inventory movement, and accounting entries together. Printing happens afterwards. If printing fails, reopen the saved bill and print again. If posting confirmation is interrupted, reopen the counter and let the application check the previous attempt before retrying.

Posted bills cannot be edited. For returned goods, open the original bill in the sales or purchase register and select **Create return**. Retain only the returned items and enter the quantities. Returns use the original bill's prices and tax and cannot exceed its remaining returnable quantities.

## 6. Record payments, advances, and expenses

Open **Payments & expenses → Record transaction**, select the customer or supplier, and enter the transaction type, amount, method, date, and reference.

- Allocate receipts or payments to the relevant bills when settling outstanding balances.
- An unallocated amount remains available as an advance or credit. Use **Allocate** on the existing transaction to apply it later without recording money twice.
- Use **Add expense** for rent, transport, utilities, and other business costs. Expenses currently record gross amounts; expense input-tax-credit classification is handled by the accountant separately.
- Use **Reconcile cash** to compare physical cash with the cash book through a selected date. A recorded count retains the variance; it does not automatically adjust the accounts.

The transaction list shows the latest 100 entries. Export records for a complete reporting period.

## 7. Export sales to Excel

1. Open **Reports & exports → Sales & CA exports**.
2. Set **From date** and **To date**.
3. Apply optional customer, product, category, creator, or sales-document filters.
4. Choose **Excel workbook (.xlsx)** or **CSV registers (.zip)**.
5. Select **Export sales**, wait for **Export ready**, and select **Download file**.

The sales export includes the invoice register, item sales, daily totals, and product summaries. Stock cost and gross margin can be included in the invoice register where needed.

Read the figures as follows:

- Returns appear as negative values. Sales and collections are separate measures.
- Paid and outstanding amounts reflect the export snapshot, rather than historical period-end balances.
- Product and category filters select complete matching bills, including their other items, so invoice totals reconcile.
- Held bills are excluded.
- Excel preserves identifiers as text. When importing CSV into Excel, set SKU, GSTIN, and bill-number columns to **Text** to preserve leading zeros.

## 8. Prepare records for the CA

On the same reports screen, select the reporting period and **Prepare CA package**. Download the completed ZIP and send it to the accountant through the agreed channel.

The package contains sales, purchase, and return registers; item and tax details; generated bill PDFs; attached supplier originals; payment, expense, and journal CSVs; and a manifest with missing-file warnings and changes since the previous comparable package.

For a full-period reconciliation, clear all optional filters, including product and document type. A sales-document filter limits the package and may exclude purchases. Check missing-file warnings and attach the missing supplier documents before generating a replacement package.

After corrections or additional entries, export a fresh package and identify it as the replacement. Change tracking compares packages with the same reporting period and filters.

Exporting does not file GST returns or lock the period. The CA reviews and reconciles the records and completes filing outside ShopLedger.

## 9. Verify and back up records

Use **Shop settings → Checks & period lock → Verify records** to check stored records and accounting consistency. After the accountant completes a period review, the owner can set a lock-through date to restrict posting into that period. Record a reason when changing the lock.

For a manual backup:

1. Open **Shop settings → Backup & restore**.
2. Optionally enter a passphrase of at least eight characters to encrypt the backup.
3. Select **Create backup** and save the downloaded ZIP to a USB drive or another external location.
4. Keep the passphrase separately; it is required to restore an encrypted archive.

The application also creates an unencrypted local backup daily while open. A backup on the same disk does not protect against disk failure. Use the application's backup feature rather than copying an active database file.

To restore, select the backup ZIP, enter its passphrase if needed, and choose **Preview backup**. Verify the company and backup details, then type the displayed company name to confirm replacement. A safety backup is created first. Restoration signs out all sessions; sign in using the credentials stored in the restored backup.

On a replacement PC, create a temporary workspace and restore the saved backup. If damaged records prevent startup, preserve the entire original data folder before creating a fresh workspace. See [README.md](README.md#data-and-recovery) for recovery details.

## Pilot scope

This version supports one billing PC per shop and quantity-based inventory with fixed unit conversions. Direct GST filing, e-invoicing/e-way bills, direct Tally import, multi-PC synchronisation, cloud backup, and batch or serial tracking are outside its current scope.

Before entering live books, have a practising CA review sample bills and postings and test the shop's actual printer. Special tax workflows, including UTGST, cess, reverse charge, exports/SEZ, and mixed or exempt-supply billing, need further template validation. Backdated entries do not recalculate previously posted stock costs.

For developer reference, see [database design](docs/database.md), [accounting rules](docs/accounting.md), and [validation notes](docs/validation.md).

## Choosing an installer

Use the compact setup for most Windows PCs. If WebView2 is missing, keep the PC online during installation so setup can download it. Day-to-day ShopLedger use remains offline.

For a PC with no internet access, use the separate offline setup, which includes the complete WebView2 runtime and therefore takes substantially more space. Developers can build these variants with `npm run desktop:build` and `npm run desktop:build:offline`, respectively.
