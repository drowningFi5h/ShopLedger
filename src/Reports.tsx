import { useEffect, useState } from "react";
import {
  FileSpreadsheet,
  FolderArchive,
  Download,
  Check,
  LoaderCircle,
  X,
  CalendarDays,
  ArrowRight,
  ShieldCheck,
} from "lucide-react";
import type { Context } from "./App";
import {
  request,
  message,
  localDate,
  download,
  money,
  type Filters,
  type Party,
  type ExportRun,
  type Job,
  type Product,
  type Page,
} from "./api";
import { Field, ErrorNote, Empty, Badge } from "./components";
import { useLoad } from "./Records";

export default function Reports({ ctx }: { ctx: Context }) {
  const today = localDate();
  const [filters, setFilters] = useState<Filters>({
    from_date: `${today.slice(0, 8)}01`,
    to_date: today,
    party_id: "",
    product_id: "",
    category: "",
    cashier_id: "",
    kind: "",
    include_cost: false,
  });
  const [format, setFormat] = useState("SALES_XLSX");
  const [error, setError] = useState("");
  const [job, setJob] = useState<Job>();
  const [starting, setStarting] = useState(false);
  const [tab, setTab] = useState("exports");
  const [productQuery, setProductQuery] = useState("");
  const products = useLoad<Page<Product>>(
    "products",
    { query: productQuery, page: 0 },
    ctx.revision,
  );
  const parties = useLoad<Party[]>("parties", {}, ctx.revision);
  const categories = useLoad<{ category: string }[]>(
    "categories",
    {},
    ctx.revision,
  );
  const users = useLoad<{ id: string; name: string }[]>(
    "users",
    {},
    ctx.revision,
  );
  const history = useLoad<ExportRun[]>("export_history", {}, ctx.revision);
  const trial = useLoad<
    {
      code: string;
      name: string;
      kind: string;
      debit_paise: number;
      credit_paise: number;
    }[]
  >("trial_balance", {}, ctx.revision);
  useEffect(() => {
    if (job?.state !== "running") return;
    let disposed = false;
    const timer = setInterval(() => {
      request<Job>("export_status", { id: job.id })
        .then((r) => {
          if (disposed) return;
          setJob(r);
          if (r.state !== "running") {
            clearInterval(timer);
            ctx.refresh();
            if (r.state === "complete")
              ctx.notify(
                "Export ready. Download it to keep or share with your CA.",
              );
          }
        })
        .catch((e) => {
          if (!disposed) setError(message(e));
        });
    }, 350);
    return () => {
      disposed = true;
      clearInterval(timer);
    };
  }, [job?.id, job?.state, ctx]);
  function change<K extends keyof Filters>(key: K, value: Filters[K]) {
    setFilters((old) => ({ ...old, [key]: value }));
  }
  async function start(kind: string) {
    setStarting(true);
    setError("");
    try {
      const r = await request<{ id: string }>("export_start", {
        kind,
        filters,
      });
      setJob({ id: r.id, state: "running", progress: 0 });
    } catch (e) {
      setError(message(e));
    } finally {
      setStarting(false);
    }
  }
  return (
    <>
      <div className="page-heading">
        <div>
          <h1>Reports & exports</h1>
          <p>
            Export sales registers and supporting records for accountant review.
          </p>
        </div>
        <Badge tone="blue">
          <ShieldCheck size={13} />
          Exports preserve original records
        </Badge>
      </div>
      <div className="tabs standalone">
        <button
          className={tab === "exports" ? "selected" : ""}
          onClick={() => setTab("exports")}
        >
          Sales & CA exports
        </button>
        <button
          className={tab === "trial" ? "selected" : ""}
          onClick={() => setTab("trial")}
        >
          Trial balance
        </button>
      </div>
      {error && <ErrorNote text={error} />}
      {tab === "exports" ? (
        <>
          <div className="export-layout">
            <section className="paper export-main">
              <div className="section-heading">
                <div>
                  <h2>Export criteria</h2>
                  <p>Select a reporting period and apply optional filters.</p>
                </div>
                <CalendarDays size={21} />
              </div>
              <div className="form-grid">
                <Field label="From date">
                  <input
                    type="date"
                    value={filters.from_date}
                    onChange={(e) => change("from_date", e.target.value)}
                  />
                </Field>
                <Field label="To date">
                  <input
                    type="date"
                    value={filters.to_date}
                    onChange={(e) => change("to_date", e.target.value)}
                  />
                </Field>
                <Field label="Customer / supplier">
                  <select
                    value={filters.party_id}
                    onChange={(e) => change("party_id", e.target.value)}
                  >
                    <option value="">All parties</option>
                    {parties.data?.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name}
                      </option>
                    ))}
                  </select>
                </Field>
                <Field
                  label="Find product for export"
                  hint="Search a name or SKU, then choose the product below."
                >
                  <input
                    value={productQuery}
                    onChange={(e) => setProductQuery(e.target.value)}
                    placeholder="Search products…"
                  />
                </Field>
                <Field label="Product">
                  <select
                    value={filters.product_id}
                    onChange={(e) => change("product_id", e.target.value)}
                  >
                    <option value="">All products</option>
                    {products.data?.rows.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name} · {p.sku}
                      </option>
                    ))}
                  </select>
                </Field>
                <Field label="Product category">
                  <select
                    value={filters.category}
                    onChange={(e) => change("category", e.target.value)}
                  >
                    <option value="">All categories</option>
                    {categories.data?.map((c) => (
                      <option key={c.category}>{c.category}</option>
                    ))}
                  </select>
                </Field>
                <Field label="Created by">
                  <select
                    value={filters.cashier_id}
                    onChange={(e) => change("cashier_id", e.target.value)}
                  >
                    <option value="">All users</option>
                    {users.data?.map((u) => (
                      <option key={u.id} value={u.id}>
                        {u.name}
                      </option>
                    ))}
                  </select>
                </Field>
                <Field label="Sales document type">
                  <select
                    value={filters.kind}
                    onChange={(e) => change("kind", e.target.value)}
                  >
                    <option value="">Sales and returns</option>
                    <option value="SALE">Sales only</option>
                    <option value="SALE_RETURN">Returns only</option>
                  </select>
                </Field>
              </div>
              <p className="note">
                Product/category filters select complete bills, including every
                line, so invoice totals stay reconciled. Drafts are excluded. A
                CA package also includes purchases unless a document-type filter
                is set.
              </p>
              <label className="check-field">
                <input
                  type="checkbox"
                  checked={filters.include_cost}
                  onChange={(e) => change("include_cost", e.target.checked)}
                />
                Include stock cost and gross margin in the invoice register
              </label>
              <div className="export-choice">
                <div className="export-icon">
                  <FileSpreadsheet size={25} />
                </div>
                <div>
                  <h3>Sales data for Excel</h3>
                  <p>
                    Invoice register, item sales, daily totals, and product
                    summaries. Returns are clearly identified.
                  </p>
                </div>
              </div>
              <div className="export-actions">
                <select
                  aria-label="Sales export format"
                  value={format}
                  onChange={(e) => setFormat(e.target.value)}
                >
                  <option value="SALES_XLSX">Excel workbook (.xlsx)</option>
                  <option value="SALES_CSV">CSV registers (.zip)</option>
                </select>
                <button
                  className="primary"
                  disabled={starting || job?.state === "running"}
                  onClick={() => void start(format)}
                >
                  {starting ? (
                    <LoaderCircle size={16} className="spin" />
                  ) : (
                    <Download size={16} />
                  )}
                  Export sales
                </button>
              </div>
            </section>
            <aside className="ca-panel">
              <div className="ca-panel-heading">
                <FolderArchive size={28} />
                <Badge>Accountant review</Badge>
              </div>
              <h2>Accountant records package</h2>
              <p>
                Export the selected period’s registers and supporting documents
                in a single ZIP archive.
              </p>
              <ul>
                <li>
                  <Check size={16} />
                  Sales, purchases, and return registers
                </li>
                <li>
                  <Check size={16} />
                  Item detail and tax breakdowns
                </li>
                <li>
                  <Check size={16} />
                  Bill PDFs and supplier originals
                </li>
                <li>
                  <Check size={16} />
                  Payments, expenses, and journal CSVs
                </li>
                <li>
                  <Check size={16} />
                  Missing-file warnings and changes
                </li>
              </ul>
              <p className="ca-note">
                Uses the selected period and filters. For a full reconciliation,
                clear party, product, category, user, and document filters.
                Exporting does not mark GST as filed.
              </p>
              <button
                disabled={starting || job?.state === "running"}
                onClick={() => void start("CA_PACKAGE")}
              >
                Prepare CA package <ArrowRight size={17} />
              </button>
            </aside>
          </div>
          {job && (
            <section className={`export-job ${job.state}`} role="status">
              <div>
                {job.state === "running" ? (
                  <LoaderCircle className="spin" size={22} />
                ) : job.state === "complete" ? (
                  <Check size={22} />
                ) : (
                  <X size={22} />
                )}
                <div>
                  <strong>
                    {job.state === "running"
                      ? "Preparing export"
                      : job.state === "complete"
                        ? "Export ready"
                        : job.state === "cancelled"
                          ? "Export cancelled"
                          : "Export failed"}
                  </strong>
                  <p>
                    {job.message ||
                      job.file_name ||
                      job.error ||
                      "Your posted records remain unchanged."}
                  </p>
                </div>
              </div>
              {job.state === "running" && (
                <>
                  <progress max={100} value={job.progress ?? 0} />
                  <button
                    onClick={() =>
                      request("export_cancel", { id: job.id }).catch((e) =>
                        setError(message(e)),
                      )
                    }
                  >
                    Cancel
                  </button>
                </>
              )}
              {job.state === "complete" && (
                <button
                  className="primary"
                  onClick={() =>
                    download("export", job.id).catch((e) =>
                      setError(message(e)),
                    )
                  }
                >
                  <Download size={16} />
                  Download file
                </button>
              )}
            </section>
          )}
          <section className="paper export-history">
            <div className="section-heading">
              <h2>Export history</h2>
              <span className="muted">
                Generate a fresh package after corrections.
              </span>
            </div>
            {!history.data?.length ? (
              <Empty
                title="No exports recorded"
                description="The app records what was included, so subsequent CA packages can identify changes."
              />
            ) : (
              <div className="table-wrap">
                <table>
                  <thead>
                    <tr>
                      <th>Export</th>
                      <th>Period</th>
                      <th>Created</th>
                      <th>Status</th>
                      <th />
                    </tr>
                  </thead>
                  <tbody>
                    {history.data.map((e) => (
                      <tr key={e.id}>
                        <td>
                          <strong>
                            {e.kind === "CA_PACKAGE"
                              ? "CA records package"
                              : e.kind === "SALES_XLSX"
                                ? "Sales Excel workbook"
                                : "Sales CSV registers"}
                          </strong>
                          <small>{e.file_name}</small>
                        </td>
                        <td>
                          {e.from_date} to {e.to_date}
                        </td>
                        <td>
                          {new Date(e.created_at).toLocaleString("en-IN")}
                        </td>
                        <td>
                          <Badge
                            tone={
                              e.status === "COMPLETE"
                                ? "green"
                                : e.status === "FAILED"
                                  ? "red"
                                  : ""
                            }
                          >
                            {e.status.toLowerCase()}
                          </Badge>
                        </td>
                        <td>
                          {e.status === "COMPLETE" && (
                            <button
                              className="small"
                              onClick={() =>
                                download("export", e.id).catch((err) =>
                                  setError(message(err)),
                                )
                              }
                            >
                              <Download size={14} />
                              Download
                            </button>
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </section>
          <p className="report-footnote">
            Excel files contain numeric amounts and dates, and text identifiers.
            When importing CSVs into Excel, set SKU, GSTIN, and bill-number
            columns to text to preserve leading zeros. Paid/outstanding columns
            describe the export snapshot.
          </p>
        </>
      ) : (
        <section className="paper">
          <div className="section-heading">
            <h2>Trial balance</h2>
            <p>
              All posted entries. Input GST remains pending accountant review.
            </p>
          </div>
          {trial.error && <ErrorNote text={trial.error} />}
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Account</th>
                  <th>Type</th>
                  <th className="num">Total debits</th>
                  <th className="num">Total credits</th>
                  <th className="num">Net debit / (credit)</th>
                </tr>
              </thead>
              <tbody>
                {trial.data?.map((a) => (
                  <tr key={a.code}>
                    <td>
                      {a.name}
                      <small>{a.code}</small>
                    </td>
                    <td>{a.kind.toLowerCase()}</td>
                    <td className="num">{money(a.debit_paise)}</td>
                    <td className="num">{money(a.credit_paise)}</td>
                    <td className="num">
                      {money(a.debit_paise - a.credit_paise)}
                    </td>
                  </tr>
                ))}
              </tbody>
              <tfoot>
                <tr>
                  <th>Total</th>
                  <th />
                  <th className="num">
                    {money(
                      trial.data?.reduce((n, a) => n + a.debit_paise, 0) ?? 0,
                    )}
                  </th>
                  <th className="num">
                    {money(
                      trial.data?.reduce((n, a) => n + a.credit_paise, 0) ?? 0,
                    )}
                  </th>
                  <th />
                </tr>
              </tfoot>
            </table>
          </div>
        </section>
      )}
    </>
  );
}
