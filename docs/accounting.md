# Worked bookkeeping examples

Amounts below are INR; storage is integer paise. The examples describe the implemented journals, not certification of a shop's statutory treatment. A practising CA must review the pilot's account mapping and document templates.

## Regular GST purchase with input tax recorded separately

Receive 10 pieces at 100 each, tax exclusive, with 18% intra-state GST. Mark input GST as separately recorded, pending review.

| Account                   | Debit | Credit |
| ------------------------- | ----: | -----: |
| Inventory                 | 1,000 |        |
| Input CGST pending review |    90 |        |
| Input SGST pending review |    90 |        |
| Supplier payable          |       |  1,180 |

Stock becomes 10 pieces, value 1,000. Paying 500 cash posts Dr Supplier payable 500 / Cr Cash 500. The remainder is due.

For a composition or unregistered buyer, or when input tax is not separately recorded, the full 1,180 is inventory cost. Supplier registration is distinct from buyer registration; a regular supplier may charge GST to a composition buyer.

## Credit sale with a partial collection

Sell two pieces at 118 each, tax inclusive. Current weighted-average cost is 100 per piece.

| Account             | Debit | Credit |
| ------------------- | ----: | -----: |
| Customer receivable |   236 |        |
| Sales               |       |    200 |
| Output CGST         |       |     18 |
| Output SGST         |       |     18 |
| Cost of goods sold  |   200 |        |
| Inventory           |       |    200 |

Collecting 100 cash additionally posts Dr Cash 100 / Cr Customer receivable 100, allocated to this invoice. Invoice due is 136. Sales are 236 billed, while collections are 100.

## Advance then later allocation

Receive 100 before a bill exists: Dr Cash 100 / Cr Customer receivable 100. This is an advance. After posting a later bill, append an allocation from that payment. No second cash or ledger entry is created merely by allocating it.

## Partial sales return

Return one piece from the sale above: Dr Sales 100, Dr Output CGST 9, Dr Output SGST 9 / Cr Customer receivable 118. Also Dr Inventory 100 / Cr COGS 100. A cash refund, when actually made, posts Dr Customer receivable 118 / Cr Cash 118.

The return is linked to its original line. Repeated partial returns cannot exceed the original quantity, and the final return carries any remaining paise rounding difference.

## Purchase return after costs change

An original piece cost 100 plus 18 GST, but current weighted-average cost is 150. Returning it to the supplier with separately recorded input GST posts Dr Supplier payable 118, Dr Purchase return valuation difference 50 / Cr Inventory 150, Cr Input CGST 9, Cr Input SGST 9.

This keeps physical stock value and the original supplier adjustment distinct instead of forcing inventory below its ledger value.

## Expenses, opening balances, and stock corrections

- Paid expense: Dr Operating expenses / Cr Cash or Bank. The pilot records the gross expense; expense ITC classification is external CA work.
- Opening cash/customer dues: Dr Cash or Receivable / Cr Opening balance equity. Supplier opening payable reverses that direction.
- Added stock correction: Dr Inventory / Cr Stock adjustment (or Opening equity for opening stock).
- Lost/damaged stock: Dr Stock adjustment expense / Cr Inventory using current weighted-average value.
- Cash count: retain the physical count and variance as an audit event. It does not automatically adjust the books.

Every journal must balance before commit. The integrity check also reconciles inventory-asset ledger value with the stock projection and verifies movement totals.
