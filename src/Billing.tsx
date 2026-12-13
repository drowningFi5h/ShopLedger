import { useEffect, useRef, useState } from "react";
import {
  Search,
  Plus,
  Minus,
  Trash2,
  ShoppingCart,
  Pause,
  RotateCcw,
  Check,
  LoaderCircle,
  ReceiptText,
} from "lucide-react";
import type { Context } from "./App";
import {
  request,
  mutate,
  forgetPendingKey,
  message,
  localDate,
  money,
  plain,
  scaled,
  quantity,
  type Product,
  type Party,
  type Invoice,
  type Page,
  type Kind,
  type LineInput,
} from "./api";
import {
  Field,
  ErrorNote,
  Empty,
  Loading,
  Pager,
  Modal,
  Badge,
  modeOptions,
} from "./components";

interface CartLine extends LineInput {
  name: string;
  sku: string;
  units: { unit: string; factor: number }[];
  base_unit: string;
  stock_qty: number;
  retail_paise: number;
  wholesale_paise: number;
}
interface CartSnapshot {
  lines?: CartLine[];
  party_id?: string;
  business_date?: string;
  place_of_supply?: string;
  supplier_number?: string;
  notes?: string;
  recoverable?: boolean;
  draft_id?: string;
  ui?: {
    paymentMode?: string;
    payAmount?: string;
    splitAmount?: string;
    splitMode?: string;
  };
  attempt?: { signature: string; key: string };
}
export default function Billing({
  ctx,
  kind,
  original,
  onComplete,
}: {
  ctx: Context;
  kind: Kind;
  original?: Invoice;
  onComplete?: () => void;
}) {
  const storageKey = `shopledger-cart-v1:${ctx.company.id}:${ctx.user.id}:${kind}:${original?.id ?? ""}`;
  const [restoredCart] = useState<CartSnapshot>(() => {
    try {
      return JSON.parse(localStorage.getItem(storageKey) ?? "{}");
    } catch {
      return {};
    }
  });
  const [lines, setLines] = useState<CartLine[]>(() => {
    if (Array.isArray(restoredCart.lines) && restoredCart.lines.length)
      return restoredCart.lines;
    if (original)
      return original.lines
        .filter((l) => (l.returnable_base_qty ?? l.base_qty) > 0)
        .map((l) => ({
          ...l,
          product_id: l.product_id,
          qty: Math.round(
            ((l.returnable_base_qty ?? l.base_qty) * 10000) / l.unit_factor,
          ),
          original_line_id: l.id,
          name: l.description,
          units: [{ unit: l.unit, factor: l.unit_factor }],
          stock_qty: 0,
          retail_paise: l.unit_price_paise,
          wholesale_paise: l.unit_price_paise,
        }));
    return [];
  });
  const [partyId, setPartyId] = useState(
    original?.party_id ?? restoredCart.party_id ?? "",
  );
  const [date, setDate] = useState(restoredCart.business_date ?? localDate());
  const [place, setPlace] = useState(
    original?.place_of_supply ??
      restoredCart.place_of_supply ??
      ctx.company.state_code,
  );
  const [supplierNumber, setSupplierNumber] = useState(
    restoredCart.supplier_number ?? "",
  );
  const [notes, setNotes] = useState(restoredCart.notes ?? "");
  const [recoverable, setRecoverable] = useState(
    restoredCart.recoverable ?? false,
  );
  const [parties, setParties] = useState<Party[]>([]);
  const [query, setQuery] = useState("");
  const [page, setPage] = useState(0);
  const [products, setProducts] = useState<Page<Product>>();
  const [quote, setQuote] = useState<Invoice>();
  const [quoteError, setQuoteError] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [paymentMode, setPaymentMode] = useState(
    restoredCart.ui?.paymentMode ?? "CASH",
  );
  const [payAmount, setPayAmount] = useState(restoredCart.ui?.payAmount ?? "");
  const [splitAmount, setSplitAmount] = useState(
    restoredCart.ui?.splitAmount ?? "",
  );
  const [splitMode, setSplitMode] = useState(
    restoredCart.ui?.splitMode ?? "UPI",
  );
  const [saved, setSaved] = useState<Invoice>();
  const [draftId, setDraftId] = useState(restoredCart.draft_id ?? "");
  const [drafts, setDrafts] = useState<
    { id: string; payload: string; updated_at: string }[] | null
  >(null);
  const search = useRef<HTMLInputElement>(null);
  const complete = useRef<HTMLButtonElement>(null);
  const postAttempt = useRef(
    restoredCart.attempt ?? { signature: "", key: "" },
  );
  const purchase = kind.startsWith("PURCHASE");
  const isReturn = kind.endsWith("RETURN");
  const cashier = ctx.user.role === "CASHIER";
  useEffect(() => {
    let active = true;
    request<Party[]>("parties")
      .then((p) => {
        if (active) setParties(p);
      })
      .catch((e) => setError(message(e)));
    return () => {
      active = false;
    };
  }, [ctx.revision]);
  useEffect(() => {
    let active = true;
    const timer = setTimeout(
      () =>
        request<Page<Product>>("products", { query, page })
          .then((p) => {
            if (active) setProducts(p);
          })
          .catch((e) => setError(message(e))),
      120,
    );
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [query, page, ctx.revision]);
  function cacheCart() {
    const snapshot: CartSnapshot = {
      lines,
      party_id: partyId,
      business_date: date,
      place_of_supply: place,
      supplier_number: supplierNumber,
      notes,
      recoverable,
      draft_id: draftId,
      ui: { paymentMode, payAmount, splitAmount, splitMode },
      attempt: postAttempt.current,
    };
    localStorage.setItem(storageKey, JSON.stringify(snapshot));
  }
  useEffect(() => {
    try {
      cacheCart();
    } catch {
      /* Explicit posting below requires its recovery snapshot to be saved. */
    }
  }, [
    lines,
    partyId,
    date,
    place,
    supplierNumber,
    notes,
    recoverable,
    draftId,
    paymentMode,
    payAmount,
    splitAmount,
    splitMode,
    storageKey,
  ]);
  useEffect(() => {
    if (!restoredCart.attempt?.key) return;
    let active = true;
    request<{ found: boolean; response: Invoice }>("request_status", {
      key: restoredCart.attempt.key,
    })
      .then((r) => {
        if (active && r.found) acceptPosted(r.response, true);
      })
      .catch((e) => {
        if (active) setError(message(e));
      });
    return () => {
      active = false;
    };
  }, [storageKey]);
  function acceptPosted(result: Invoice, recovered = false) {
    forgetPendingKey(postAttempt.current.key);
    postAttempt.current = { signature: "", key: "" };
    setSaved(result);
    setLines([]);
    setPartyId("");
    setDraftId("");
    setPayAmount("");
    setSplitAmount("");
    setSupplierNumber("");
    setNotes("");
    setPlace(ctx.company.state_code);
    setDate(localDate());
    setPaymentMode("CASH");
    localStorage.removeItem(storageKey);
    ctx.refresh();
    ctx.notify(
      recovered
        ? `${result.number} was already saved. Recovered its confirmation.`
        : `${result.number} posted. Stock and accounts are updated.`,
    );
  }
  const payload = {
    kind,
    business_date: date,
    party_id: partyId || null,
    place_of_supply: place,
    supplier_number: supplierNumber,
    original_id: original?.id ?? null,
    notes,
    lines: lines.map(
      ({
        product_id,
        qty,
        unit,
        unit_price_paise,
        discount_paise,
        inclusive,
        original_line_id,
      }) => ({
        product_id,
        qty,
        unit,
        unit_price_paise,
        discount_paise,
        inclusive,
        original_line_id,
      }),
    ),
    tenders: [],
    input_tax_recoverable: recoverable,
    draft_id: draftId || null,
  };
  const signature = JSON.stringify(payload);
  useEffect(() => {
    setQuote(undefined);
    setQuoteError("");
    if (!lines.length) return;
    let active = true;
    const timer = setTimeout(
      () =>
        request<Invoice>("quote", JSON.parse(signature))
          .then((r) => {
            if (active) setQuote(r);
          })
          .catch((e) => {
            if (active) setQuoteError(message(e));
          }),
      160,
    );
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [signature, lines.length]);
  useEffect(() => {
    const listener = (e: KeyboardEvent) => {
      if (e.key === "F10") {
        e.preventDefault();
        complete.current?.click();
      }
      if (
        e.key === "/" &&
        !(
          e.target instanceof HTMLInputElement ||
          e.target instanceof HTMLTextAreaElement
        )
      ) {
        e.preventDefault();
        search.current?.focus();
      }
    };
    window.addEventListener("keydown", listener);
    return () => window.removeEventListener("keydown", listener);
  }, []);
  function update(index: number, changes: Partial<CartLine>) {
    setLines((old) =>
      old.map((l, i) => (i === index ? { ...l, ...changes } : l)),
    );
  }
  function chooseParty(id: string) {
    setPartyId(id);
    const party = parties.find((p) => p.id === id);
    if (!purchase) {
      setPlace(party?.state_code ?? ctx.company.state_code);
      setLines((old) =>
        old.map((l) => ({
          ...l,
          unit_price_paise: Math.round(
            ((party?.price_tier === "WHOLESALE"
              ? l.wholesale_paise
              : l.retail_paise) *
              (l.units.find((u) => u.unit === l.unit)?.factor ?? 10000)) /
              10000,
          ),
        })),
      );
    }
  }
  function add(product: Product) {
    const index = lines.findIndex(
      (l) => l.product_id === product.id && l.unit === product.base_unit,
    );
    if (index >= 0) update(index, { qty: lines[index].qty + 10000 });
    else
      setLines((old) => [
        ...old,
        {
          product_id: product.id,
          name: product.name,
          sku: product.sku,
          qty: 10000,
          unit: product.base_unit,
          unit_price_paise:
            parties.find((p) => p.id === partyId)?.price_tier === "WHOLESALE" &&
            !purchase
              ? product.wholesale_paise
              : product.retail_paise,
          discount_paise: 0,
          inclusive: product.inclusive === 1,
          units: product.units,
          base_unit: product.base_unit,
          stock_qty: product.stock_qty,
          retail_paise: product.retail_paise,
          wholesale_paise: product.wholesale_paise,
        },
      ]);
  }
  async function submit() {
    if (!quote || busy) return;
    setBusy(true);
    setError("");
    try {
      const amount =
        paymentMode === "CREDIT"
          ? 0
          : payAmount.trim()
            ? scaled(payAmount, 2)
            : quote.total_paise;
      const tenders =
        amount > 0
          ? [
              {
                amount_paise: amount,
                mode: paymentMode === "SPLIT" ? "CASH" : paymentMode,
                reference: "",
              },
            ]
          : [];
      if (paymentMode === "SPLIT" && splitAmount.trim())
        tenders.push({
          amount_paise: scaled(splitAmount, 2),
          mode: splitMode,
          reference: "",
        });
      if (postAttempt.current.key) {
        const previous = await request<{ found: boolean; response: Invoice }>(
          "request_status",
          { key: postAttempt.current.key },
        );
        if (previous.found) {
          acceptPosted(previous.response, true);
          return;
        }
      }
      const input = { ...payload, tenders };
      const keySignature = JSON.stringify(input);
      if (postAttempt.current.signature !== keySignature)
        postAttempt.current = {
          signature: keySignature,
          key: crypto.randomUUID(),
        };
      cacheCart();
      const result = await mutate<Invoice>(
        "post_invoice",
        input,
        postAttempt.current.key,
      );
      acceptPosted(result);
    } catch (e) {
      if (postAttempt.current.key) {
        try {
          const previous = await request<{ found: boolean; response: Invoice }>(
            "request_status",
            { key: postAttempt.current.key },
          );
          if (previous.found) {
            acceptPosted(previous.response, true);
            return;
          }
        } catch {
          /* The original key remains saved for the next attempt. */
        }
      }
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }
  async function hold() {
    setError("");
    try {
      const r = await mutate<{ id: string }>("save_draft", {
        draft_id: draftId || null,
        invoice: payload,
      });
      setDraftId(r.id);
      setLines([]);
      setPartyId("");
      setDraftId("");
      ctx.notify("Bill held. Resume it from Held bills.");
    } catch (e) {
      setError(message(e));
    }
  }
  return (
    <>
      <div className="page-heading billing-heading">
        <div>
          <h1>
            {isReturn
              ? purchase
                ? "Purchase return"
                : "Sales return"
              : purchase
                ? "Purchase entry"
                : "Billing counter"}
          </h1>
          <p>
            {original
              ? `Linked to ${original.number}. Returns use the original bill’s prices and tax.`
              : purchase
                ? "Record supplier invoices, stock receipts, and supporting documents."
                : "Select products, review charges, and complete the sale."}
          </p>
        </div>
        {!purchase && !isReturn && (
          <button
            onClick={() =>
              request<typeof drafts>("drafts")
                .then(setDrafts)
                .catch((e) => setError(message(e)))
            }
          >
            <Pause size={16} />
            Held bills
          </button>
        )}
      </div>
      {error && <ErrorNote text={error} />}
      <div className={`billing-layout ${isReturn ? "return-layout" : ""}`}>
        <section className="catalogue paper">
          {isReturn ? (
            <div className="return-info">
              <RotateCcw size={35} />
              <h2>Return against the original bill</h2>
              <p>
                Keep only the items being returned and enter their quantities.
                You can refund now or leave a named party’s credit on account.
              </p>
              <dl>
                <dt>Original bill</dt>
                <dd>{original?.number}</dd>
                <dt>Party</dt>
                <dd>{original?.party.name}</dd>
                <dt>Original amount</dt>
                <dd>{money(original?.total_paise ?? 0)}</dd>
              </dl>
              <p className="note">
                Purchase returns remove current weighted-average stock value.
                Any difference from the original purchase cost is posted to the
                valuation difference account.
              </p>
            </div>
          ) : (
            <>
              <div className="catalogue-search">
                <Search size={19} />
                <input
                  ref={search}
                  aria-label="Search catalogue"
                  placeholder="Search by name, SKU, or barcode"
                  value={query}
                  onChange={(e) => {
                    setQuery(e.target.value);
                    setPage(0);
                  }}
                  autoFocus
                />
                <kbd>/</kbd>
              </div>
              <div className="catalogue-caption">
                <strong>Product catalogue</strong>
                <span>{products?.total ?? 0} products</span>
              </div>
              {!products ? (
                <Loading />
              ) : products.rows.length ? (
                <div className="product-list">
                  {products.rows.map((p) => (
                    <button
                      className="product-row"
                      key={p.id}
                      onClick={() => add(p)}
                      disabled={!purchase && p.stock_qty <= 0}
                    >
                      <div className="product-monogram">
                        {p.category ? p.category[0] : p.name[0]}
                      </div>
                      <div className="product-name">
                        <strong>{p.name}</strong>
                        <span>
                          {p.sku}
                          {p.category && ` · ${p.category}`}
                        </span>
                      </div>
                      <div className="product-stock">
                        <span
                          className={
                            p.stock_qty <= p.low_stock_qty ? "stock-low" : ""
                          }
                        >
                          {quantity(p.stock_qty)} {p.base_unit}
                        </span>
                        <small>in stock</small>
                      </div>
                      <div className="product-rate">
                        <strong>{money(p.retail_paise)}</strong>
                        <small>per {p.base_unit}</small>
                      </div>
                      <span className="add-product">
                        <Plus size={17} />
                      </span>
                    </button>
                  ))}
                </div>
              ) : (
                <Empty
                  title="No products found"
                  description={
                    query
                      ? "Try a different name, SKU, or barcode."
                      : "Add products and opening stock to start billing."
                  }
                  action={
                    !query && (
                      <button onClick={() => ctx.navigate("stock")}>
                        Open stock & products
                      </button>
                    )
                  }
                />
              )}
              <Pager
                page={page}
                total={products?.total ?? 0}
                onPage={setPage}
              />
            </>
          )}
        </section>
        <section className="cart paper">
          <div className="cart-heading">
            <div>
              <ShoppingCart size={19} />
              <h2>
                {purchase
                  ? "Supplier bill"
                  : isReturn
                    ? "Return items"
                    : "Current bill"}
              </h2>
              <Badge>{lines.length}</Badge>
            </div>
            {lines.length > 0 && (
              <button
                className="icon-button"
                title="Clear current cart"
                onClick={() => {
                  if (window.confirm("Clear this unposted cart?")) {
                    setLines([]);
                    setDraftId("");
                  }
                }}
              >
                <Trash2 size={16} />
              </button>
            )}
          </div>
          <div className="cart-meta">
            <Field label={purchase ? "Supplier" : "Customer"}>
              <select
                value={partyId}
                disabled={isReturn}
                onChange={(e) => chooseParty(e.target.value)}
              >
                <option value="">
                  {purchase ? "Select supplier" : "Walk-in customer"}
                </option>
                {parties
                  .filter(
                    (p) =>
                      p.kind === "BOTH" ||
                      p.kind === (purchase ? "SUPPLIER" : "CUSTOMER"),
                  )
                  .map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name}
                      {p.price_tier === "WHOLESALE" ? " · trade price" : ""}
                    </option>
                  ))}
              </select>
            </Field>
            <div className="form-grid">
              <Field label="Bill date">
                <input
                  type="date"
                  value={date}
                  onChange={(e) => setDate(e.target.value)}
                />
              </Field>
              <Field label="Place of supply">
                <input
                  aria-label="Place of supply state code"
                  maxLength={2}
                  value={place}
                  disabled={isReturn}
                  onChange={(e) => setPlace(e.target.value)}
                />
              </Field>
            </div>
            {purchase && !isReturn && (
              <>
                <Field label="Supplier bill number">
                  <input
                    value={supplierNumber}
                    onChange={(e) => setSupplierNumber(e.target.value)}
                    placeholder="Supplier invoice reference"
                  />
                </Field>
                {ctx.company.tax_regime === "REGULAR" && (
                  <label className="check-field">
                    <input
                      type="checkbox"
                      checked={recoverable}
                      onChange={(e) => setRecoverable(e.target.checked)}
                    />
                    Record input GST separately, pending CA review
                  </label>
                )}
              </>
            )}
          </div>
          <div className="cart-lines">
            {lines.length ? (
              lines.map((l, i) => (
                <article className="cart-line" key={`${l.product_id}-${i}`}>
                  <div className="cart-line-name">
                    <div>
                      <strong>{l.name}</strong>
                      <small>{l.sku}</small>
                    </div>
                    <button
                      className="icon-button"
                      aria-label={`Remove ${l.name}`}
                      onClick={() =>
                        setLines((old) => old.filter((_, n) => n !== i))
                      }
                    >
                      <XIcon />
                    </button>
                  </div>
                  <div className="cart-line-inputs">
                    <div className="qty-stepper">
                      <button
                        aria-label={`Decrease ${l.name}`}
                        disabled={l.qty <= 10000}
                        onClick={() =>
                          update(i, { qty: Math.max(1, l.qty - 10000) })
                        }
                      >
                        <Minus size={12} />
                      </button>
                      <input
                        key={`${l.qty}-q`}
                        aria-label={`Quantity for ${l.name}`}
                        defaultValue={plain(l.qty, 4)}
                        inputMode="decimal"
                        onBlur={(e) => {
                          try {
                            const n = scaled(e.target.value, 4);
                            if (n <= 0)
                              throw new Error("Quantity must be positive.");
                            update(i, { qty: n });
                          } catch (err) {
                            setError(message(err));
                            e.target.value = plain(l.qty, 4);
                          }
                        }}
                      />
                      <button
                        aria-label={`Increase ${l.name}`}
                        onClick={() => update(i, { qty: l.qty + 10000 })}
                      >
                        <Plus size={12} />
                      </button>
                    </div>
                    <select
                      aria-label={`Unit for ${l.name}`}
                      value={l.unit}
                      disabled={isReturn}
                      onChange={(e) => {
                        const factor =
                          l.units.find((u) => u.unit === e.target.value)
                            ?.factor ?? 10000;
                        const oldFactor =
                          l.units.find((u) => u.unit === l.unit)?.factor ??
                          10000;
                        update(i, {
                          unit: e.target.value,
                          unit_price_paise: Math.round(
                            (l.unit_price_paise * factor) / oldFactor,
                          ),
                        });
                      }}
                    >
                      {l.units.map((u) => (
                        <option key={u.unit}>{u.unit}</option>
                      ))}
                    </select>
                    <label className="rate-input">
                      <span>₹</span>
                      <input
                        key={`${l.unit_price_paise}-p`}
                        aria-label={`Price for ${l.name}`}
                        defaultValue={plain(l.unit_price_paise)}
                        inputMode="decimal"
                        disabled={cashier || isReturn}
                        onBlur={(e) => {
                          try {
                            update(i, {
                              unit_price_paise: scaled(e.target.value, 2),
                            });
                          } catch (err) {
                            setError(message(err));
                            e.target.value = plain(l.unit_price_paise);
                          }
                        }}
                      />
                    </label>
                  </div>
                  <div className="line-extra">
                    <label>
                      Discount ₹{" "}
                      <input
                        key={`${l.discount_paise}-d`}
                        aria-label={`Discount for ${l.name}`}
                        defaultValue={plain(l.discount_paise)}
                        disabled={cashier || isReturn}
                        onBlur={(e) => {
                          try {
                            update(i, {
                              discount_paise: scaled(e.target.value, 2),
                            });
                          } catch (err) {
                            setError(message(err));
                          }
                        }}
                      />
                    </label>
                    <strong>
                      {quote?.lines[i]
                        ? money(quote.lines[i].total_paise)
                        : "—"}
                    </strong>
                  </div>
                  {purchase && !isReturn && (
                    <label className="check-field">
                      <input
                        type="checkbox"
                        checked={l.inclusive ?? true}
                        onChange={(e) =>
                          update(i, { inclusive: e.target.checked })
                        }
                      />
                      Price includes tax
                    </label>
                  )}
                </article>
              ))
            ) : (
              <div className="cart-empty">
                <ReceiptText size={33} />
                <h3>No items selected</h3>
                <p>Select a product from the catalogue to begin.</p>
              </div>
            )}
          </div>
          <div className="cart-bottom">
            {quoteError && <ErrorNote text={quoteError} />}
            <div className="bill-totals">
              <div>
                <span>Taxable value</span>
                <span>{money(quote?.taxable_paise ?? 0)}</span>
              </div>
              <div>
                <span>CGST / SGST</span>
                <span>
                  {money(quote?.cgst_paise ?? 0)} /{" "}
                  {money(quote?.sgst_paise ?? 0)}
                </span>
              </div>
              {!!quote?.igst_paise && (
                <div>
                  <span>IGST</span>
                  <span>{money(quote.igst_paise)}</span>
                </div>
              )}
              <div className="grand-total">
                <strong>{isReturn ? "Return total" : "Bill total"}</strong>
                <strong>{money(quote?.total_paise ?? 0)}</strong>
              </div>
            </div>
            <div className="form-grid">
              <Field label={isReturn ? "Refund method" : "Payment method"}>
                <select
                  value={paymentMode}
                  onChange={(e) => {
                    setPaymentMode(e.target.value);
                    setPayAmount("");
                  }}
                >
                  {modeOptions}
                  <option value="CREDIT">
                    {isReturn ? "Keep on account" : "Credit / pay later"}
                  </option>
                  <option value="SPLIT">Cash + another mode</option>
                </select>
              </Field>
              <Field
                label={
                  paymentMode === "SPLIT"
                    ? "Cash amount ₹"
                    : isReturn
                      ? "Refund now ₹"
                      : "Paid now ₹"
                }
              >
                <input
                  key={paymentMode}
                  placeholder={plain(quote?.total_paise ?? 0)}
                  value={payAmount}
                  disabled={paymentMode === "CREDIT"}
                  onChange={(e) => setPayAmount(e.target.value)}
                  inputMode="decimal"
                />
              </Field>
            </div>
            {paymentMode === "SPLIT" && (
              <div className="form-grid">
                <Field label="Additional payment method">
                  <select
                    value={splitMode}
                    onChange={(e) => setSplitMode(e.target.value)}
                  >
                    <option value="UPI">UPI</option>
                    <option value="CARD">Card</option>
                    <option value="BANK">Bank</option>
                  </select>
                </Field>
                <Field label="Additional payment amount ₹">
                  <input
                    value={splitAmount}
                    onChange={(e) => setSplitAmount(e.target.value)}
                    inputMode="decimal"
                  />
                </Field>
              </div>
            )}
            <input
              className="notes-input"
              aria-label="Bill notes"
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
              placeholder={
                isReturn ? "Reason for return" : "Add a note (optional)"
              }
            />
            <div className="checkout-actions">
              {!purchase && !isReturn && (
                <button
                  disabled={!lines.length || busy}
                  onClick={() => void hold()}
                >
                  <Pause size={16} />
                  Hold
                </button>
              )}
              <button
                ref={complete}
                className="primary checkout"
                disabled={!quote || busy || !!quoteError}
                onClick={() => void submit()}
              >
                {busy ? (
                  <LoaderCircle className="spin" size={17} />
                ) : (
                  <Check size={17} />
                )}
                {busy
                  ? "Posting…"
                  : isReturn
                    ? "Post return"
                    : purchase
                      ? "Post purchase"
                      : "Complete bill"}
                <kbd>F10</kbd>
              </button>
            </div>
            <p className="save-note">
              The bill, inventory, and accounting entries are saved together.
            </p>
          </div>
        </section>
      </div>
      {saved && (
        <Modal
          title={`${saved.number} is saved`}
          close={() => {
            setSaved(undefined);
            onComplete?.();
          }}
        >
          <div className="posted-success">
            <span>
              <Check size={30} />
            </span>
            <h3>{money(saved.total_paise)}</h3>
            <p>
              {purchase
                ? "Stock has been received and the supplier balance updated."
                : isReturn
                  ? "The return, stock, and accounts have been recorded."
                  : "Bill posted successfully. Printing is available without reposting the sale."}
            </p>
            <div className="button-row">
              <button
                onClick={() => {
                  ctx.openInvoice(saved.id);
                  setSaved(undefined);
                  onComplete?.();
                }}
              >
                View bill, print & attach files
              </button>
              <button
                className="primary"
                onClick={() => {
                  setSaved(undefined);
                  onComplete?.();
                  search.current?.focus();
                }}
              >
                Next bill
              </button>
            </div>
          </div>
        </Modal>
      )}
      {drafts && (
        <Modal title="Held bills" close={() => setDrafts(null)}>
          {drafts.length ? (
            drafts.map((d) => {
              const p = JSON.parse(d.payload);
              return (
                <button
                  key={d.id}
                  className="draft-row"
                  onClick={() => {
                    const raw = p.lines as LineInput[];
                    (async () => {
                      const restored: CartLine[] = [];
                      for (const l of raw) {
                        const product = await request<Product>("product", {
                          id: l.product_id,
                        });
                        restored.push({
                          ...l,
                          name: product.name,
                          sku: product.sku,
                          units: product.units,
                          base_unit: product.base_unit,
                          stock_qty: product.stock_qty,
                          retail_paise: product.retail_paise,
                          wholesale_paise: product.wholesale_paise,
                        });
                      }
                      setLines(restored);
                      setPartyId(p.party_id ?? "");
                      setPlace(p.place_of_supply);
                      setDate(p.business_date);
                      setNotes(p.notes ?? "");
                      setDraftId(d.id);
                      setDrafts(null);
                    })().catch((e) => setError(message(e)));
                  }}
                >
                  <div>
                    <strong>{p.lines.length} items</strong>
                    <span>{d.updated_at.slice(0, 16).replace("T", " ")}</span>
                  </div>
                  <span>Resume bill</span>
                </button>
              );
            })
          ) : (
            <Empty
              title="No held bills"
              description="Hold a cart at the counter and resume it here."
            />
          )}
        </Modal>
      )}
    </>
  );
}
function XIcon() {
  return (
    <span aria-hidden="true" style={{ fontSize: 18 }}>
      ×
    </span>
  );
}
