import { useEffect, useState } from "react";
import {
  Plus,
  Search,
  Download,
  Paperclip,
  RotateCcw,
  Printer,
  ArrowDownLeft,
  ArrowUpRight,
  FileText,
  Wallet,
  SlidersHorizontal,
} from "lucide-react";
import type { Context } from "./App";
import {
  request,
  mutate,
  money,
  quantity,
  localDate,
  scaled,
  plain,
  message,
  download,
  encodeFile,
  type Product,
  type Page,
  type Party,
  type Invoice,
  type InvoiceRow,
  openInvoiceForPrint,
} from "./api";
import {
  ActionForm,
  Field,
  ErrorNote,
  Empty,
  Loading,
  Modal,
  Pager,
  Badge,
  val,
  regimeOptions,
  modeOptions,
} from "./components";
import Billing from "./Billing";
export { default as SettingsPage } from "./Settings";

export function useLoad<T>(
  command: string,
  payload: unknown,
  revision: number,
) {
  const [data, setData] = useState<T>();
  const [error, setError] = useState("");
  const signature = JSON.stringify(payload);
  useEffect(() => {
    let active = true;
    setError("");
    request<T>(command, JSON.parse(signature))
      .then((value) => {
        if (active) setData(value);
      })
      .catch((e) => {
        if (active) setError(message(e));
      });
    return () => {
      active = false;
    };
  }, [command, signature, revision]);
  return { data, error };
}
export function Stock({ ctx }: { ctx: Context }) {
  const [query, setQuery] = useState("");
  const [page, setPage] = useState(0);
  const [add, setAdd] = useState(false);
  const [edit, setEdit] = useState<Product>();
  const [adjust, setAdjust] = useState<Product>();
  const { data, error } = useLoad<Page<Product>>(
    "products",
    { query, page },
    ctx.revision,
  );
  return (
    <>
      <div className="page-heading">
        <div>
          <h1>Stock & products</h1>
          <p>
            Manage product details, stock quantities, and inventory valuation.
          </p>
        </div>
        {ctx.user.role === "OWNER" && (
          <button className="primary" onClick={() => setAdd(true)}>
            <Plus size={17} />
            Add product
          </button>
        )}
      </div>
      <section className="paper">
        <div className="table-toolbar">
          <div className="search-control">
            <Search size={17} />
            <input
              aria-label="Search products"
              placeholder="Search name, SKU, barcode…"
              value={query}
              onChange={(e) => {
                setQuery(e.target.value);
                setPage(0);
              }}
            />
          </div>
          <span className="muted">Quantities shown in base stock units</span>
        </div>
        {error && <ErrorNote text={error} />}
        {!data ? (
          <Loading />
        ) : !data.rows.length ? (
          <Empty
            title="No products recorded"
            description="Add products individually, or import products and opening stock from Shop settings."
            action={
              ctx.user.role === "OWNER" && (
                <button onClick={() => setAdd(true)}>Add product</button>
              )
            }
          />
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Product</th>
                  <th>Category / HSN</th>
                  <th className="num">On hand</th>
                  <th className="num">Retail rate</th>
                  <th>Units</th>
                  {ctx.user.role !== "CASHIER" && (
                    <th className="num">Stock value</th>
                  )}
                  {ctx.user.role === "OWNER" && <th />}
                </tr>
              </thead>
              <tbody>
                {data.rows.map((p) => (
                  <tr key={p.id}>
                    <td>
                      {ctx.user.role === "OWNER" ? (
                        <button
                          className="text-button"
                          onClick={() => setEdit(p)}
                        >
                          {p.name}
                        </button>
                      ) : (
                        <strong>{p.name}</strong>
                      )}
                      <small>{p.sku}</small>
                    </td>
                    <td>
                      {p.category || "—"}
                      <small>{p.hsn || "No HSN"}</small>
                    </td>
                    <td className="num">
                      <Badge
                        tone={
                          p.stock_qty <= p.low_stock_qty ? "amber" : "green"
                        }
                      >
                        {quantity(p.stock_qty)} {p.base_unit}
                      </Badge>
                    </td>
                    <td className="num">
                      {money(p.retail_paise)}
                      <small>
                        {p.gst_bps / 100}% GST ·{" "}
                        {p.inclusive ? "inclusive" : "exclusive"}
                      </small>
                    </td>
                    <td>
                      {p.units
                        .filter((u) => u.unit !== p.base_unit)
                        .map((u) => (
                          <small key={u.unit}>
                            1 {u.unit} = {quantity(u.factor)} {p.base_unit}
                          </small>
                        ))}
                      {p.units.length === 1 && (
                        <small>
                          {p.precision
                            ? `Up to ${p.precision} decimal places`
                            : "Whole units"}
                        </small>
                      )}
                    </td>
                    {ctx.user.role !== "CASHIER" && (
                      <td className="num">{money(p.stock_value_paise ?? 0)}</td>
                    )}
                    {ctx.user.role === "OWNER" && (
                      <td>
                        <button className="small" onClick={() => setAdjust(p)}>
                          <SlidersHorizontal size={14} />
                          Adjust
                        </button>
                      </td>
                    )}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
        <Pager page={page} total={data?.total ?? 0} onPage={setPage} />
      </section>
      {add && <ProductForm ctx={ctx} close={() => setAdd(false)} />}
      {edit && (
        <ProductForm
          ctx={ctx}
          product={edit}
          close={() => setEdit(undefined)}
        />
      )}
      {adjust && (
        <StockAdjustment
          ctx={ctx}
          product={adjust}
          close={() => setAdjust(undefined)}
        />
      )}
    </>
  );
}
function ProductForm({
  ctx,
  close,
  product,
}: {
  ctx: Context;
  close: () => void;
  product?: Product;
}) {
  const pack = product?.units.find((u) => u.unit !== product.base_unit);
  return (
    <Modal title={product ? "Edit product" : "Add product"} close={close}>
      <ActionForm
        label={
          product ? "Save product changes" : "Save product & opening stock"
        }
        submit={async (data) => {
          await mutate(product ? "update_product" : "create_product", {
            id: product?.id,
            sku: val(data, "sku"),
            name: val(data, "name"),
            barcode: val(data, "barcode"),
            category: val(data, "category"),
            hsn: val(data, "hsn"),
            base_unit: val(data, "base_unit").toUpperCase(),
            precision: Number(val(data, "precision")),
            gst_bps: scaled(val(data, "gst") || "0", 2),
            tax_category: val(data, "tax_category"),
            inclusive: data.has("inclusive"),
            retail_paise: scaled(val(data, "retail"), 2),
            wholesale_paise: scaled(
              val(data, "wholesale") || val(data, "retail"),
              2,
            ),
            low_stock_qty: scaled(val(data, "low_stock") || "0", 4),
            secondary_unit: val(data, "secondary_unit").toUpperCase(),
            secondary_factor: scaled(val(data, "factor") || "0", 4),
            opening_qty: scaled(val(data, "opening_qty") || "0", 4),
            opening_value_paise: scaled(val(data, "opening_value") || "0", 2),
            business_date: val(data, "date"),
          });
          ctx.refresh();
          ctx.notify(
            product
              ? "Product updated; historical bills are preserved."
              : "Product and opening stock saved.",
          );
          close();
        }}
      >
        <div className="form-grid">
          <Field label="Product name">
            <input
              name="name"
              required
              autoFocus
              defaultValue={product?.name}
            />
          </Field>
          <Field label="SKU">
            <input
              name="sku"
              required
              placeholder="Unique product code"
              defaultValue={product?.sku}
            />
          </Field>
          <Field label="Category">
            <input name="category" defaultValue={product?.category} />
          </Field>
          <Field label="Barcode (optional)">
            <input name="barcode" defaultValue={product?.barcode} />
          </Field>
          <Field label="Base stock unit">
            <input
              name="base_unit"
              required
              defaultValue={product?.base_unit ?? "PCS"}
            />
          </Field>
          <Field label="Quantity precision">
            <select name="precision" defaultValue={product?.precision ?? 0}>
              <option value="0">Whole units only</option>
              <option value="1">1 decimal place</option>
              <option value="2">2 decimal places</option>
              <option value="3">3 decimal places</option>
              <option value="4">4 decimal places</option>
            </select>
          </Field>
          <Field label="Retail price ₹">
            <input
              name="retail"
              required
              inputMode="decimal"
              defaultValue={product ? plain(product.retail_paise) : undefined}
            />
          </Field>
          <Field label="Wholesale price ₹">
            <input
              name="wholesale"
              inputMode="decimal"
              placeholder="Defaults to retail price"
              defaultValue={
                product ? plain(product.wholesale_paise) : undefined
              }
            />
          </Field>
          <Field label="HSN">
            <input name="hsn" defaultValue={product?.hsn} />
          </Field>
          <Field label="GST %">
            <input
              name="gst"
              defaultValue={product ? plain(product.gst_bps) : "18"}
              inputMode="decimal"
            />
          </Field>
          <Field label="Tax category">
            <select
              name="tax_category"
              defaultValue={product?.tax_category ?? "TAXABLE"}
            >
              <option value="TAXABLE">Taxable</option>
              <option value="NIL">Nil rated</option>
              <option value="EXEMPT">Exempt</option>
              <option value="NON_GST">Non GST</option>
            </select>
          </Field>
          <Field label="Low stock alert quantity">
            <input
              name="low_stock"
              defaultValue={product ? plain(product.low_stock_qty, 4) : "0"}
              inputMode="decimal"
            />
          </Field>
        </div>
        <label className="check-field">
          <input
            name="inclusive"
            type="checkbox"
            defaultChecked={product ? !!product.inclusive : true}
          />
          Selling prices include GST where applicable
        </label>
        <div className="form-section">
          <h3>Optional pack conversion</h3>
          <p>Stock always stays in the base unit.</p>
          <div className="form-grid">
            <Field label="Pack unit">
              <input
                name="secondary_unit"
                placeholder="BOX"
                defaultValue={pack?.unit}
              />
            </Field>
            <Field label="Base units in one pack">
              <input
                name="factor"
                placeholder="12"
                inputMode="decimal"
                defaultValue={pack ? plain(pack.factor, 4) : undefined}
              />
            </Field>
          </div>
        </div>
        {!product && (
          <div className="form-section">
            <h3>Opening stock</h3>
            <div className="form-grid">
              <Field label="Quantity in base units">
                <input
                  name="opening_qty"
                  defaultValue="0"
                  inputMode="decimal"
                />
              </Field>
              <Field label="Total opening stock cost ₹">
                <input
                  name="opening_value"
                  defaultValue="0"
                  inputMode="decimal"
                />
              </Field>
              <Field label="Opening date">
                <input
                  name="date"
                  type="date"
                  required
                  defaultValue={localDate()}
                />
              </Field>
            </div>
            <p>This is the total stock value, not the price per unit.</p>
          </div>
        )}
      </ActionForm>
    </Modal>
  );
}
function StockAdjustment({
  ctx,
  product,
  close,
}: {
  ctx: Context;
  product: Product;
  close: () => void;
}) {
  const [direction, setDirection] = useState("ADD");
  return (
    <Modal title={`Adjust ${product.name}`} close={close}>
      <p>
        Recorded stock:{" "}
        <strong>
          {quantity(product.stock_qty)} {product.base_unit}
        </strong>
      </p>
      <ActionForm
        label="Record stock adjustment"
        submit={async (data) => {
          const qty = scaled(val(data, "qty"), 4);
          if (qty <= 0) throw new Error("Enter a positive quantity.");
          await mutate("adjust_stock", {
            product_id: product.id,
            qty_delta: direction === "ADD" ? qty : -qty,
            value_paise: scaled(val(data, "value") || "0", 2),
            business_date: val(data, "date"),
            reason: val(data, "reason"),
            opening: false,
          });
          ctx.refresh();
          ctx.notify("Stock correction and accounting entry recorded.");
          close();
        }}
      >
        <div className="form-grid">
          <Field label="Correction">
            <select
              value={direction}
              onChange={(e) => setDirection(e.target.value)}
            >
              <option value="ADD">Add stock</option>
              <option value="REMOVE">Remove stock</option>
            </select>
          </Field>
          <Field label={`Quantity (${product.base_unit})`}>
            <input name="qty" required inputMode="decimal" />
          </Field>
          {direction === "ADD" && (
            <Field label="Total cost of added stock ₹">
              <input name="value" required inputMode="decimal" />
            </Field>
          )}
          <Field label="Date">
            <input
              name="date"
              type="date"
              required
              defaultValue={localDate()}
            />
          </Field>
        </div>
        <Field label="Reason">
          <textarea
            name="reason"
            required
            placeholder="Physical count correction, damage, loss…"
          />
        </Field>
        <p className="note">
          Removed stock uses current weighted-average cost. Corrections remain
          in the stock and audit ledgers.
        </p>
      </ActionForm>
    </Modal>
  );
}
export function Parties({ ctx }: { ctx: Context }) {
  const [add, setAdd] = useState(false);
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<Party>();
  const [payment, setPayment] = useState<Party>();
  const { data, error } = useLoad<Party[]>("parties", {}, ctx.revision);
  const rows = data?.filter((p) =>
    `${p.name} ${p.phone} ${p.gstin}`
      .toLowerCase()
      .includes(query.toLowerCase()),
  );
  return (
    <>
      <div className="page-heading">
        <div>
          <h1>Customers & suppliers</h1>
          <p>Manage contact details, credit terms, and outstanding balances.</p>
        </div>
        <button className="primary" onClick={() => setAdd(true)}>
          <Plus size={17} />
          Add party
        </button>
      </div>
      <section className="paper">
        <div className="table-toolbar">
          <div className="search-control">
            <Search size={17} />
            <input
              aria-label="Search parties"
              placeholder="Find a name, phone, or GSTIN"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
          </div>
          <span className="muted">
            Negative balances indicate an advance or credit.
          </span>
        </div>
        {error && <ErrorNote text={error} />}
        {!rows ? (
          <Loading />
        ) : !rows.length ? (
          <Empty
            title="No customers or suppliers recorded"
            description="Add customers for credit sales and suppliers for purchase bills."
            action={
              <button onClick={() => setAdd(true)}>
                Add a customer or supplier
              </button>
            }
          />
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Name</th>
                  <th>Type</th>
                  <th>Contact / GSTIN</th>
                  <th className="num">Receivable</th>
                  <th className="num">Payable</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {rows.map((p) => (
                  <tr key={p.id}>
                    <td>
                      <button
                        className="text-button"
                        onClick={() => setSelected(p)}
                      >
                        {p.name}
                      </button>
                      <small>
                        {p.price_tier === "WHOLESALE"
                          ? "Trade price"
                          : "Retail price"}
                      </small>
                    </td>
                    <td>
                      <Badge>{p.kind.toLowerCase()}</Badge>
                    </td>
                    <td>
                      {p.phone || "—"}
                      <small>{p.gstin || "No GSTIN"}</small>
                    </td>
                    <td className="num">{money(p.receivable_paise)}</td>
                    <td className="num">{money(p.payable_paise)}</td>
                    <td>
                      <button className="small" onClick={() => setPayment(p)}>
                        {p.kind === "SUPPLIER"
                          ? "Pay supplier"
                          : "Record transaction"}
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
        <div className="table-note">
          Balances come from the accounting ledger, including opening balances.
        </div>
      </section>
      {add && <PartyForm ctx={ctx} close={() => setAdd(false)} />}
      {payment && (
        <PaymentForm
          ctx={ctx}
          party={payment}
          close={() => setPayment(undefined)}
        />
      )}
      {selected && (
        <PartyDetail
          ctx={ctx}
          party={selected}
          close={() => setSelected(undefined)}
        />
      )}
    </>
  );
}
function PartyForm({ ctx, close }: { ctx: Context; close: () => void }) {
  const [regime, setRegime] = useState("UNREGISTERED");
  return (
    <Modal title="Add customer or supplier" close={close}>
      <ActionForm
        label="Save party"
        submit={async (data) => {
          await mutate("create_party", {
            name: val(data, "name"),
            kind: val(data, "kind"),
            phone: val(data, "phone"),
            gstin: val(data, "gstin"),
            state_code: val(data, "state_code"),
            address: val(data, "address"),
            tax_regime: regime,
            price_tier: val(data, "price_tier"),
            opening_receivable_paise: scaled(val(data, "receivable") || "0", 2),
            opening_payable_paise: scaled(val(data, "payable") || "0", 2),
            business_date: val(data, "date"),
          });
          ctx.refresh();
          ctx.notify("Party saved.");
          close();
        }}
      >
        <Field label="Name">
          <input name="name" required autoFocus />
        </Field>
        <div className="form-grid">
          <Field label="Party type">
            <select name="kind">
              <option value="CUSTOMER">Customer</option>
              <option value="SUPPLIER">Supplier</option>
              <option value="BOTH">Both</option>
            </select>
          </Field>
          <Field label="Default price tier">
            <select name="price_tier">
              <option value="RETAIL">Retail</option>
              <option value="WHOLESALE">Wholesale / trade</option>
            </select>
          </Field>
          <Field label="Tax registration">
            <select value={regime} onChange={(e) => setRegime(e.target.value)}>
              {regimeOptions}
            </select>
          </Field>
          <Field label="State code">
            <input
              name="state_code"
              required
              maxLength={2}
              defaultValue={ctx.company.state_code}
            />
          </Field>
          <Field label="GSTIN">
            <input
              name="gstin"
              maxLength={15}
              required={regime !== "UNREGISTERED"}
            />
          </Field>
          <Field label="Phone">
            <input name="phone" type="tel" />
          </Field>
        </div>
        <Field label="Address">
          <textarea name="address" />
        </Field>
        {ctx.user.role === "OWNER" && (
          <div className="form-section">
            <h3>Opening balances (optional)</h3>
            <div className="form-grid">
              <Field label="Customer opening receivable ₹">
                <input name="receivable" defaultValue="0" />
              </Field>
              <Field label="Supplier opening payable ₹">
                <input name="payable" defaultValue="0" />
              </Field>
              <Field label="Opening date">
                <input type="date" name="date" defaultValue={localDate()} />
              </Field>
            </div>
          </div>
        )}
      </ActionForm>
    </Modal>
  );
}
function PartyDetail({
  ctx,
  party,
  close,
}: {
  ctx: Context;
  party: Party;
  close: () => void;
}) {
  const { data, error } = useLoad<
    {
      business_date: string;
      ref_kind: string;
      narration: string;
      account_code: string;
      debit_paise: number;
      credit_paise: number;
    }[]
  >("ledger", { party_id: party.id }, ctx.revision);
  return (
    <Modal title={party.name} close={close} wide>
      <div className="detail-meta">
        <div>
          <span>Customer receivable</span>
          <strong>{money(party.receivable_paise)}</strong>
        </div>
        <div>
          <span>Supplier payable</span>
          <strong>{money(party.payable_paise)}</strong>
        </div>
        <div>
          <span>GSTIN</span>
          <strong>{party.gstin || "Unregistered"}</strong>
        </div>
      </div>
      {ctx.user.role === "CASHIER" ? (
        <p>Ask the owner or accountant to review the ledger.</p>
      ) : error ? (
        <ErrorNote text={error} />
      ) : !data ? (
        <Loading />
      ) : (
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Date</th>
                <th>Transaction</th>
                <th>Account</th>
                <th className="num">Debit</th>
                <th className="num">Credit</th>
              </tr>
            </thead>
            <tbody>
              {data.map((l, i) => (
                <tr key={i}>
                  <td>{l.business_date}</td>
                  <td>
                    {l.ref_kind}
                    <small>{l.narration}</small>
                  </td>
                  <td>{l.account_code}</td>
                  <td className="num">{money(l.debit_paise)}</td>
                  <td className="num">{money(l.credit_paise)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Modal>
  );
}
export function PaymentForm({
  ctx,
  party,
  close,
}: {
  ctx: Context;
  party: Party;
  close: () => void;
}) {
  const [kind, setKind] = useState(
    party.kind === "SUPPLIER" ? "PAYMENT" : "RECEIPT",
  );
  const [allocations, setAllocations] = useState<Record<string, string>>({});
  const expected = {
    RECEIPT: "SALE",
    PAYMENT: "PURCHASE",
    REFUND_OUT: "SALE_RETURN",
    REFUND_IN: "PURCHASE_RETURN",
  }[kind];
  const { data } = useLoad<Page<InvoiceRow>>(
    "invoices",
    { party_id: party.id, kind: expected, page: 0 },
    ctx.revision,
  );
  return (
    <Modal title={`Record transaction · ${party.name}`} close={close}>
      <ActionForm
        label="Record payment"
        submit={async (form) => {
          await mutate("record_payment", {
            party_id: party.id,
            kind,
            amount_paise: scaled(val(form, "amount"), 2),
            mode: val(form, "mode"),
            business_date: val(form, "date"),
            reference: val(form, "reference"),
            notes: val(form, "notes"),
            allocations: Object.entries(allocations)
              .filter(([, value]) => value && scaled(value, 2) > 0)
              .map(([invoice_id, value]) => ({
                invoice_id,
                amount_paise: scaled(value, 2),
              })),
          });
          ctx.refresh();
          ctx.notify("Transaction recorded and party balance updated.");
          close();
        }}
      >
        <div className="form-grid">
          <Field label="Transaction type">
            <select
              value={kind}
              onChange={(e) => {
                setKind(e.target.value);
                setAllocations({});
              }}
            >
              <option value="RECEIPT">Receive from customer</option>
              {ctx.user.role !== "CASHIER" && (
                <>
                  <option value="PAYMENT">Pay supplier</option>
                  <option value="REFUND_OUT">Refund to customer</option>
                  <option value="REFUND_IN">Refund from supplier</option>
                </>
              )}
            </select>
          </Field>
          <Field label="Amount ₹">
            <input name="amount" required inputMode="decimal" />
          </Field>
          <Field label="Method">
            <select name="mode">{modeOptions}</select>
          </Field>
          <Field label="Date">
            <input
              name="date"
              type="date"
              defaultValue={localDate()}
              required
            />
          </Field>
        </div>
        <Field label="Reference">
          <input name="reference" placeholder="UPI / bank reference, if any" />
        </Field>
        <div className="form-section">
          <h3>Settle bills (optional)</h3>
          <p>
            Leave unallocated to record an advance. Up to 50 recent matching
            bills appear below.
          </p>
          {data?.rows
            .filter(
              (i) => i.total_paise - i.allocated_paise - i.returned_paise > 0,
            )
            .map((i) => (
              <div key={i.id} className="allocation-row">
                <span>
                  {i.number}
                  <small>
                    Open:{" "}
                    {money(
                      i.total_paise - i.allocated_paise - i.returned_paise,
                    )}
                  </small>
                </span>
                <input
                  aria-label={`Allocate to ${i.number}`}
                  placeholder="0.00"
                  inputMode="decimal"
                  value={allocations[i.id] ?? ""}
                  onChange={(e) =>
                    setAllocations((old) => ({
                      ...old,
                      [i.id]: e.target.value,
                    }))
                  }
                />
              </div>
            ))}
        </div>
        <Field label="Notes">
          <input name="notes" />
        </Field>
      </ActionForm>
    </Modal>
  );
}
export function Documents({
  ctx,
  purchases = false,
}: {
  ctx: Context;
  purchases?: boolean;
}) {
  const [query, setQuery] = useState("");
  const [page, setPage] = useState(0);
  const [create, setCreate] = useState(false);
  const [kind, setKind] = useState(purchases ? "PURCHASE" : "SALE");
  const { data, error } = useLoad<Page<InvoiceRow>>(
    "invoices",
    { kind, query, page },
    ctx.revision,
  );
  if (create)
    return (
      <>
        <button
          className="text-button back-link"
          onClick={() => setCreate(false)}
        >
          Back to purchase register
        </button>
        <Billing
          ctx={ctx}
          kind="PURCHASE"
          onComplete={() => setCreate(false)}
        />
      </>
    );
  return (
    <>
      <div className="page-heading">
        <div>
          <h1>{purchases ? "Purchases" : "Sales register"}</h1>
          <p>
            {purchases
              ? "Review supplier invoices, stock receipts, and supporting documents."
              : "Review posted sales and returns with their original transaction details."}
          </p>
        </div>
        <button
          className="primary"
          onClick={() =>
            purchases ? setCreate(true) : ctx.navigate("billing")
          }
          disabled={!purchases && ctx.user.role === "ACCOUNTANT"}
        >
          <Plus size={17} />
          {purchases ? "Record purchase" : "New sale"}
        </button>
      </div>
      <section className="paper">
        <div className="table-toolbar">
          <div className="search-control">
            <Search size={17} />
            <input
              aria-label="Search bills"
              placeholder="Search bill number or party"
              value={query}
              onChange={(e) => {
                setQuery(e.target.value);
                setPage(0);
              }}
            />
          </div>
          <select
            aria-label="Document type"
            value={kind}
            onChange={(e) => {
              setKind(e.target.value);
              setPage(0);
            }}
          >
            <option value={purchases ? "PURCHASE" : "SALE"}>
              {purchases ? "Purchases" : "Sales"}
            </option>
            <option value={purchases ? "PURCHASE_RETURN" : "SALE_RETURN"}>
              Returns
            </option>
          </select>
        </div>
        {error && <ErrorNote text={error} />}
        {!data ? (
          <Loading />
        ) : !data.rows.length ? (
          <Empty
            title={purchases ? "No purchase bills yet" : "No sales bills yet"}
            description={
              purchases
                ? "Record a supplier invoice to update stock and supplier balances."
                : "Completed sales and returns appear in this register."
            }
          />
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Bill</th>
                  <th>{purchases ? "Supplier" : "Customer"}</th>
                  <th className="num">Taxable value</th>
                  <th className="num">GST</th>
                  <th className="num">Total</th>
                  <th className="num">Open amount</th>
                  <th>{purchases ? "Original bill" : "Status"}</th>
                </tr>
              </thead>
              <tbody>
                {data.rows.map((i) => (
                  <tr
                    className="clickable"
                    key={i.id}
                    onClick={() => ctx.openInvoice(i.id)}
                  >
                    <td>
                      <strong className="linkish">{i.number}</strong>
                      <small>
                        {i.business_date}
                        {i.supplier_number && ` · ${i.supplier_number}`}
                      </small>
                    </td>
                    <td>{i.party_name}</td>
                    <td className="num">{money(i.taxable_paise)}</td>
                    <td className="num">
                      {money(i.cgst_paise + i.sgst_paise + i.igst_paise)}
                    </td>
                    <td className="num">
                      <strong>{money(i.total_paise)}</strong>
                    </td>
                    <td className="num">
                      {money(
                        Math.max(
                          0,
                          i.total_paise - i.allocated_paise - i.returned_paise,
                        ),
                      )}
                    </td>
                    <td>
                      {purchases ? (
                        i.attachment_count ? (
                          <Badge tone="green">
                            <Paperclip size={12} />
                            {i.attachment_count} attached
                          </Badge>
                        ) : (
                          <Badge tone="amber">Needs attachment</Badge>
                        )
                      ) : (
                        <Badge tone="green">Posted</Badge>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
        <Pager page={page} total={data?.total ?? 0} onPage={setPage} />
      </section>
    </>
  );
}
export function InvoiceDetail({
  ctx,
  id,
  close,
}: {
  ctx: Context;
  id: string;
  close: () => void;
}) {
  const { data, error } = useLoad<Invoice>("invoice", { id }, ctx.revision);
  const [returning, setReturning] = useState(false);
  const [failure, setFailure] = useState("");
  const [thermal, setThermal] = useState(false);
  async function print() {
    try {
      await openInvoiceForPrint(id, thermal);
      ctx.notify(
        "PDF opened in your PDF reader. Use its print command; the posted bill stays saved.",
      );
    } catch (e) {
      setFailure(message(e));
    }
  }
  if (returning && data)
    return (
      <Modal
        title={`Return against ${data.number}`}
        close={() => setReturning(false)}
        wide
      >
        <Billing
          ctx={ctx}
          kind={data.kind === "SALE" ? "SALE_RETURN" : "PURCHASE_RETURN"}
          original={data}
          onComplete={() => {
            setReturning(false);
            close();
          }}
        />
      </Modal>
    );
  return (
    <Modal title={data?.number ?? "Bill details"} close={close} wide>
      {error && <ErrorNote text={error} />}
      {failure && <ErrorNote text={failure} />}
      {!data ? (
        <Loading />
      ) : (
        <>
          <div className="detail-toolbar">
            <Badge tone="green">
              Posted · {data.kind.toLowerCase().replace("_", " ")}
            </Badge>
            <div className="button-row">
              <label className="check-field">
                <input
                  type="checkbox"
                  checked={thermal}
                  onChange={(e) => setThermal(e.target.checked)}
                />
                80 mm
              </label>
              <button onClick={() => void print()}>
                <Printer size={15} />
                Open to print
              </button>
              <button
                onClick={() =>
                  download("invoice", id, { thermal }).catch((e) =>
                    setFailure(message(e)),
                  )
                }
              >
                <Download size={15} />
                Save PDF
              </button>
              {!data.kind.endsWith("RETURN") && ctx.user.role !== "CASHIER" && (
                <button onClick={() => setReturning(true)}>
                  <RotateCcw size={15} />
                  Create return
                </button>
              )}
            </div>
          </div>
          <div className="invoice-preview">
            <div className="invoice-business">
              <div>
                <h2>{data.company.name}</h2>
                <p>{data.company.address}</p>
                <p>
                  {data.company.gstin
                    ? `GSTIN ${data.company.gstin}`
                    : "Unregistered business"}
                </p>
              </div>
              <div>
                <strong>
                  {data.kind.endsWith("RETURN")
                    ? "Return document"
                    : data.company.tax_regime === "REGULAR"
                      ? "Tax invoice"
                      : data.company.tax_regime === "COMPOSITION"
                        ? "Bill of supply"
                        : "Sale bill"}
                </strong>
                <span>{data.number}</span>
                <span>{data.business_date}</span>
              </div>
            </div>
            <div className="invoice-party">
              <strong>{data.party.name}</strong>
              <p>{data.party.address}</p>
              <p>
                {data.party.gstin
                  ? `GSTIN ${data.party.gstin}`
                  : "Walk-in / unregistered recipient"}
              </p>
              {data.supplier_number && (
                <p>Supplier bill: {data.supplier_number}</p>
              )}
            </div>
            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>Item / HSN</th>
                    <th className="num">Qty</th>
                    <th className="num">Rate</th>
                    <th className="num">Taxable</th>
                    <th className="num">GST</th>
                    <th className="num">Total</th>
                  </tr>
                </thead>
                <tbody>
                  {data.lines.map((l) => (
                    <tr key={l.id}>
                      <td>
                        {l.description}
                        <small>
                          {l.hsn || "—"} · {l.sku}
                        </small>
                      </td>
                      <td className="num">
                        {quantity(l.qty)} {l.unit}
                      </td>
                      <td className="num">{money(l.unit_price_paise)}</td>
                      <td className="num">{money(l.taxable_paise)}</td>
                      <td className="num">
                        {money(l.cgst_paise + l.sgst_paise + l.igst_paise)}
                        <small>{l.gst_bps / 100}%</small>
                      </td>
                      <td className="num">{money(l.total_paise)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <div className="invoice-summary">
              <div>
                <span>Taxable value</span>
                <strong>{money(data.taxable_paise)}</strong>
              </div>
              <div>
                <span>CGST / SGST / IGST</span>
                <strong>
                  {money(data.cgst_paise)} / {money(data.sgst_paise)} /{" "}
                  {money(data.igst_paise)}
                </strong>
              </div>
              <div className="invoice-total">
                <span>Total</span>
                <strong>{money(data.total_paise)}</strong>
              </div>
              <div>
                <span>Paid / settled</span>
                <strong>{money(data.allocated_paise)}</strong>
              </div>
              <div>
                <span>Outstanding after linked returns</span>
                <strong>{money(data.outstanding_paise)}</strong>
              </div>
            </div>
            {data.notes && <p>Notes: {data.notes}</p>}
            <p className="note">
              Posted details are preserved. Paid and outstanding amounts reflect
              the current record.
            </p>
          </div>
          <section className="attachments">
            <div className="section-heading">
              <h3>Original supporting documents</h3>
              {ctx.user.role !== "CASHIER" && (
                <label className="button-file">
                  <Paperclip size={15} />
                  Attach PDF / photo
                  <input
                    type="file"
                    accept="application/pdf,image/png,image/jpeg"
                    onChange={async (e) => {
                      const file = e.target.files?.[0];
                      if (!file) return;
                      try {
                        await mutate("add_attachment", {
                          invoice_id: id,
                          name: file.name,
                          data_base64: await encodeFile(file),
                        });
                        ctx.refresh();
                        ctx.notify("Original file attached.");
                      } catch (err) {
                        setFailure(message(err));
                      }
                      e.target.value = "";
                    }}
                  />
                </label>
              )}
            </div>
            {data.attachments?.length ? (
              data.attachments.map((a) => (
                <button
                  className="attachment-row"
                  key={a.id}
                  onClick={() =>
                    download("attachment", a.id).catch((e) =>
                      setFailure(message(e)),
                    )
                  }
                >
                  <FileText size={18} />
                  <span>
                    {a.original_name}
                    <small>
                      {(a.size / 1024).toFixed(1)} KB · original retained
                    </small>
                  </span>
                  <Download size={16} />
                </button>
              ))
            ) : (
              <p className="muted">
                No original files attached. Supplier bills can be PDFs, JPEGs,
                or PNGs up to 20 MB each.
              </p>
            )}
          </section>
        </>
      )}
    </Modal>
  );
}
export function Money({ ctx }: { ctx: Context }) {
  interface PaymentRow {
    id: string;
    kind: string;
    business_date: string;
    party_name: string;
    amount_paise: number;
    mode: string;
    reference: string;
    party_id: string | null;
    allocated_paise: number;
  }
  interface ExpenseRow {
    id: string;
    business_date: string;
    description: string;
    category: string;
    amount_paise: number;
    mode: string;
  }
  const [expense, setExpense] = useState(false);
  const [tab, setTab] = useState("payments");
  const [chooseParty, setChooseParty] = useState(false);
  const [party, setParty] = useState<Party>();
  const [advance, setAdvance] = useState<PaymentRow>();
  const [cashDate, setCashDate] = useState(localDate());
  const cash = useLoad<{
    expected_paise: number;
    counts: { id: string; created_at: string; payload: string }[];
  }>("cash_book", { date: cashDate }, ctx.revision);
  const { data, error } = useLoad<{
    payments: PaymentRow[];
    expenses: ExpenseRow[];
  }>("money", {}, ctx.revision);
  const parties = useLoad<Party[]>("parties", {}, ctx.revision);
  return (
    <>
      <div className="page-heading">
        <div>
          <h1>Payments & expenses</h1>
          <p>
            Record receipts, supplier payments, advances, refunds, and business
            expenses.
          </p>
        </div>
        <div className="button-row">
          <button onClick={() => setExpense(true)}>
            <Plus size={16} />
            Add expense
          </button>
          <button className="primary" onClick={() => setChooseParty(true)}>
            <Wallet size={16} />
            Record transaction
          </button>
        </div>
      </div>
      <section className="paper">
        <div className="tabs">
          <button
            className={tab === "payments" ? "selected" : ""}
            onClick={() => setTab("payments")}
          >
            Receipts & payments
          </button>
          <button
            className={tab === "expenses" ? "selected" : ""}
            onClick={() => setTab("expenses")}
          >
            Expenses
          </button>
        </div>
        {error && <ErrorNote text={error} />}
        <div className="button-row" style={{ padding: "12px 20px" }}>
          <button
            className="small"
            onClick={() => setTab(tab === "cash" ? "payments" : "cash")}
          >
            {tab === "cash" ? "Back to transactions" : "Reconcile cash"}
          </button>
        </div>
        {tab === "cash" ? (
          <div className="settings-form">
            <h2>Cash reconciliation</h2>
            <p>
              Compare physical cash with the book balance through the selected
              business date. Recording a count does not create a cash
              adjustment.
            </p>
            <Field label="Count date">
              <input
                type="date"
                value={cashDate}
                onChange={(e) => setCashDate(e.target.value)}
              />
            </Field>
            <div className="detail-meta">
              <div>
                <span>Expected cash book balance</span>
                <strong>{money(cash.data?.expected_paise ?? 0)}</strong>
              </div>
            </div>
            <ActionForm
              label="Record cash count"
              submit={async (form) => {
                await mutate("record_cash_count", {
                  business_date: cashDate,
                  declared_paise: scaled(val(form, "declared"), 2),
                  notes: val(form, "notes"),
                });
                ctx.refresh();
                ctx.notify("Cash count and variance recorded.");
              }}
            >
              <Field label="Cash counted INR">
                <input name="declared" required inputMode="decimal" />
              </Field>
              <Field label="Count notes">
                <input name="notes" placeholder="Explain any difference" />
              </Field>
            </ActionForm>
            {cash.data?.counts.map((c) => {
              const p = JSON.parse(c.payload);
              return (
                <div className="cash-count-row" key={c.id}>
                  <strong>{money(p.declared_paise)}</strong>
                  <span>Expected {money(p.expected_paise)}</span>
                  <Badge tone={p.variance_paise === 0 ? "green" : "amber"}>
                    Difference {money(p.variance_paise)}
                  </Badge>
                  <small>
                    {new Date(c.created_at).toLocaleString("en-IN")}
                  </small>
                </div>
              );
            })}
          </div>
        ) : !data ? (
          <Loading />
        ) : tab === "payments" ? (
          data.payments.length ? (
            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>Date</th>
                    <th>Customer / supplier</th>
                    <th>Type</th>
                    <th>Method / reference</th>
                    <th className="num">Amount</th>
                  </tr>
                </thead>
                <tbody>
                  {data.payments.map((p) => (
                    <tr key={p.id}>
                      <td>{p.business_date}</td>
                      <td>{p.party_name}</td>
                      <td>
                        <Badge
                          tone={
                            p.kind === "RECEIPT" || p.kind === "REFUND_IN"
                              ? "green"
                              : "blue"
                          }
                        >
                          {p.kind === "RECEIPT" || p.kind === "REFUND_IN" ? (
                            <ArrowDownLeft size={12} />
                          ) : (
                            <ArrowUpRight size={12} />
                          )}
                          {p.kind.toLowerCase().replace("_", " ")}
                        </Badge>
                      </td>
                      <td>
                        {p.mode}
                        <small>{p.reference}</small>
                      </td>
                      <td className="num">
                        {money(p.amount_paise)}
                        {p.party_id && p.amount_paise > p.allocated_paise && (
                          <small>
                            <button
                              className="small"
                              onClick={() => setAdvance(p)}
                            >
                              Allocate{" "}
                              {money(p.amount_paise - p.allocated_paise)}
                            </button>
                          </small>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : (
            <Empty
              title="No payment transactions recorded"
              description="Record a receipt, supplier payment, or an advance."
            />
          )
        ) : data.expenses.length ? (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Date</th>
                  <th>Expense</th>
                  <th>Category</th>
                  <th>Method</th>
                  <th className="num">Amount</th>
                </tr>
              </thead>
              <tbody>
                {data.expenses.map((e) => (
                  <tr key={e.id}>
                    <td>{e.business_date}</td>
                    <td>{e.description}</td>
                    <td>{e.category}</td>
                    <td>{e.mode}</td>
                    <td className="num">{money(e.amount_paise)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : (
          <Empty
            title="No expenses recorded"
            description="Record rent, transport, utilities, and other business expenses."
          />
        )}
        <div className="table-note">
          Latest 100 entries. Export a full period’s records from Reports &
          exports.
        </div>
      </section>
      {expense && (
        <Modal title="Record shop expense" close={() => setExpense(false)}>
          <ActionForm
            label="Record expense"
            submit={async (form) => {
              await mutate("record_expense", {
                description: val(form, "description"),
                category: val(form, "category"),
                business_date: val(form, "date"),
                amount_paise: scaled(val(form, "amount"), 2),
                mode: val(form, "mode"),
              });
              ctx.refresh();
              ctx.notify("Expense recorded.");
              setExpense(false);
            }}
          >
            <Field label="Description">
              <input name="description" required autoFocus />
            </Field>
            <div className="form-grid">
              <Field label="Category">
                <input
                  name="category"
                  required
                  placeholder="Rent, transport, utilities…"
                />
              </Field>
              <Field label="Amount ₹">
                <input name="amount" required inputMode="decimal" />
              </Field>
              <Field label="Date">
                <input
                  name="date"
                  type="date"
                  defaultValue={localDate()}
                  required
                />
              </Field>
              <Field label="Payment method">
                <select name="mode">{modeOptions}</select>
              </Field>
            </div>
          </ActionForm>
        </Modal>
      )}
      {chooseParty && (
        <Modal
          title="Choose a customer or supplier"
          close={() => setChooseParty(false)}
        >
          {parties.data?.length ? (
            parties.data.map((p) => (
              <button
                className="draft-row"
                key={p.id}
                onClick={() => {
                  setParty(p);
                  setChooseParty(false);
                }}
              >
                <strong>{p.name}</strong>
                <Badge>{p.kind.toLowerCase()}</Badge>
              </button>
            ))
          ) : (
            <p>Add a customer or supplier first.</p>
          )}
        </Modal>
      )}
      {party && (
        <PaymentForm
          ctx={ctx}
          party={party}
          close={() => setParty(undefined)}
        />
      )}
      {advance && (
        <AdvanceForm
          ctx={ctx}
          payment={advance}
          close={() => setAdvance(undefined)}
        />
      )}
    </>
  );
}

function AdvanceForm({
  ctx,
  payment,
  close,
}: {
  ctx: Context;
  payment: {
    id: string;
    kind: string;
    party_name: string;
    party_id: string | null;
    amount_paise: number;
    allocated_paise: number;
  };
  close: () => void;
}) {
  const expected = {
    RECEIPT: "SALE",
    PAYMENT: "PURCHASE",
    REFUND_OUT: "SALE_RETURN",
    REFUND_IN: "PURCHASE_RETURN",
  }[payment.kind];
  const { data } = useLoad<Page<InvoiceRow>>(
    "invoices",
    { party_id: payment.party_id, kind: expected, page: 0 },
    ctx.revision,
  );
  return (
    <Modal title={`Apply advance · ${payment.party_name}`} close={close}>
      <p>
        Unused payment:{" "}
        <strong>{money(payment.amount_paise - payment.allocated_paise)}</strong>
        . Applying it settles a bill without recording money a second time.
      </p>
      <ActionForm
        label="Apply advance"
        submit={async (form) => {
          await mutate("apply_advance", {
            payment_id: payment.id,
            allocations: [
              {
                invoice_id: val(form, "invoice"),
                amount_paise: scaled(val(form, "amount"), 2),
              },
            ],
          });
          ctx.refresh();
          ctx.notify("Existing payment allocated to the bill.");
          close();
        }}
      >
        <Field label="Bill to settle">
          <select name="invoice" required>
            <option value="">Choose a bill</option>
            {data?.rows
              .filter(
                (i) => i.total_paise - i.allocated_paise - i.returned_paise > 0,
              )
              .map((i) => (
                <option key={i.id} value={i.id}>
                  {i.number} · open{" "}
                  {money(i.total_paise - i.allocated_paise - i.returned_paise)}
                </option>
              ))}
          </select>
        </Field>
        <Field label="Amount to allocate ₹">
          <input
            name="amount"
            required
            defaultValue={plain(payment.amount_paise - payment.allocated_paise)}
          />
        </Field>
      </ActionForm>
    </Modal>
  );
}
