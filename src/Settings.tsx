import { useState } from "react";
import {
  Download,
  ShieldCheck,
  DatabaseBackup,
  Upload,
  Users,
  LockKeyhole,
  FileSpreadsheet,
  Check,
  LoaderCircle,
} from "lucide-react";
import type { Context } from "./App";
import {
  request,
  mutate,
  message,
  localDate,
  encodeFile,
  download,
  scaled,
  type Company,
  type User,
} from "./api";
import {
  ActionForm,
  Field,
  ErrorNote,
  Loading,
  Badge,
  regimeOptions,
  val,
} from "./components";
import { useLoad } from "./Records";

interface SettingsData {
  company: Company;
  lock_date: string | null;
  backups: { id: string; size: number; modified: string }[];
}
export default function SettingsPage({
  ctx,
  signedOut,
}: {
  ctx: Context;
  signedOut: () => void;
}) {
  const [tab, setTab] = useState("shop");
  const [error, setError] = useState("");
  const [integrity, setIntegrity] = useState<{
    ok: boolean;
    audit_events: number;
    note: string;
    [key: string]: unknown;
  }>();
  const [checking, setChecking] = useState(false);
  const { data, error: loadError } = useLoad<SettingsData>(
    "settings",
    {},
    ctx.revision,
  );
  const users = useLoad<User[]>("users", {}, ctx.revision);
  if (loadError) return <ErrorNote text={loadError} />;
  if (!data) return <Loading />;
  return (
    <>
      <div className="page-heading">
        <div>
          <h1>Shop settings</h1>
          <p>
            Manage business details, data imports, user access, and backups.
          </p>
        </div>
      </div>
      <div className="tabs standalone">
        {[
          ["shop", "Business details"],
          ["opening", "Opening cash & bank"],
          ["import", "Import data"],
          ["backup", "Backup & restore"],
          ["users", "Team access"],
          ["integrity", "Checks & period lock"],
        ].map(([id, label]) => (
          <button
            key={id}
            className={tab === id ? "selected" : ""}
            onClick={() => setTab(id)}
          >
            {label}
          </button>
        ))}
      </div>
      {error && <ErrorNote text={error} />}
      {tab === "shop" && (
        <section className="paper settings-form">
          <h2>Business details</h2>
          <p>
            Posted bills retain the business details and tax treatment used when
            they were issued.
          </p>
          <ActionForm
            label="Save business details"
            submit={async (form) => {
              await mutate("update_company", {
                company: {
                  ...data.company,
                  name: val(form, "name"),
                  gstin: val(form, "gstin") || null,
                  state_code: val(form, "state_code"),
                  address: val(form, "address"),
                  phone: val(form, "phone"),
                  tax_regime: val(form, "tax_regime"),
                },
                effective_from: val(form, "effective"),
              });
              ctx.refresh();
              ctx.notify(
                "Business details saved; historical bills are preserved.",
              );
            }}
          >
            <div className="form-grid">
              <Field label="Business name">
                <input name="name" required defaultValue={data.company.name} />
              </Field>
              <Field label="GSTIN">
                <input
                  name="gstin"
                  maxLength={15}
                  defaultValue={data.company.gstin ?? ""}
                />
              </Field>
              <Field label="Tax profile">
                <select
                  name="tax_regime"
                  defaultValue={data.company.tax_regime}
                >
                  {regimeOptions}
                </select>
              </Field>
              <Field label="State code">
                <input
                  name="state_code"
                  required
                  maxLength={2}
                  defaultValue={data.company.state_code}
                />
              </Field>
              <Field label="Phone">
                <input name="phone" defaultValue={data.company.phone} />
              </Field>
              <Field label="Change effective from">
                <input
                  name="effective"
                  type="date"
                  required
                  defaultValue={localDate()}
                />
              </Field>
            </div>
            <Field label="Business address">
              <textarea name="address" defaultValue={data.company.address} />
            </Field>
            <p className="note">
              Changes to registration, GSTIN, or state must take effect after
              existing bills. Ask your CA to review a change in tax regime.
            </p>
          </ActionForm>
        </section>
      )}
      {tab === "opening" && (
        <section className="paper settings-form">
          <h2>Opening cash and bank balances</h2>
          <p>
            Record the money your business already had when starting its books
            here. Each entry adds to the ledger; it does not replace an existing
            balance.
          </p>
          <ActionForm
            label="Record opening balance"
            submit={async (form) => {
              await mutate("opening_balance", {
                account: val(form, "account"),
                amount_paise: scaled(val(form, "amount"), 2),
                business_date: val(form, "date"),
              });
              ctx.refresh();
              ctx.notify("Opening balance posted to the ledger.");
            }}
          >
            <div className="form-grid">
              <Field label="Account">
                <select name="account">
                  <option value="CASH">Cash drawer</option>
                  <option value="BANK">Bank / UPI balance</option>
                </select>
              </Field>
              <Field label="Opening amount ₹">
                <input name="amount" required inputMode="decimal" />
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
          </ActionForm>
        </section>
      )}
      {tab === "import" && <ImportPanel ctx={ctx} />}
      {tab === "backup" && (
        <BackupPanel ctx={ctx} data={data} signedOut={signedOut} />
      )}
      {tab === "users" && (
        <div className="settings-columns">
          <section className="paper settings-form">
            <h2>Team access</h2>
            <p>Each person signs in locally with their own password.</p>
            <div className="team-list">
              {users.data?.map((u) => (
                <div key={u.id}>
                  <span className="avatar">{u.name[0]}</span>
                  <span>
                    <strong>{u.name}</strong>
                    <small>{u.username}</small>
                  </span>
                  <Badge>{u.role.toLowerCase()}</Badge>
                </div>
              ))}
            </div>
            <p className="note">
              Cashiers can create bills and record receipts. Stock costs,
              exports, and price changes are restricted. Accountants can record
              purchases, payments, and returns, and export records. Owners also
              manage business settings and user access.
            </p>
          </section>
          <section className="paper settings-form">
            <h2>
              <Users size={19} />
              Add user account
            </h2>
            <ActionForm
              label="Create local user"
              submit={async (form) => {
                await mutate("create_user", {
                  name: val(form, "name"),
                  username: val(form, "username"),
                  password: val(form, "password"),
                  role: val(form, "role"),
                });
                ctx.refresh();
                ctx.notify("User account created.");
              }}
            >
              <Field label="Name">
                <input name="name" required />
              </Field>
              <Field label="Username">
                <input name="username" required autoComplete="off" />
              </Field>
              <Field label="Password">
                <input
                  name="password"
                  type="password"
                  required
                  minLength={8}
                  autoComplete="new-password"
                />
              </Field>
              <Field label="Role">
                <select name="role">
                  <option value="CASHIER">Cashier</option>
                  <option value="ACCOUNTANT">Accountant</option>
                  <option value="OWNER">Owner</option>
                </select>
              </Field>
            </ActionForm>
          </section>
        </div>
      )}
      {tab === "integrity" && (
        <div className="settings-columns">
          <section className="paper settings-form">
            <h2>
              <ShieldCheck size={20} />
              Check local records
            </h2>
            <p>
              Verify database structure, journal balance, stock reconciliation,
              attachment checksums, and the local audit chain.
            </p>
            <button
              className="primary"
              disabled={checking}
              onClick={async () => {
                setChecking(true);
                setError("");
                try {
                  setIntegrity(await request("integrity"));
                } catch (e) {
                  setError(message(e));
                } finally {
                  setChecking(false);
                }
              }}
            >
              {checking ? (
                <LoaderCircle className="spin" size={17} />
              ) : (
                <Check size={17} />
              )}
              Verify records
            </button>
            {integrity && (
              <div className={integrity.ok ? "integrity-pass" : "error-note"}>
                <strong>
                  {integrity.ok
                    ? "Checks passed"
                    : "Some records need investigation"}
                </strong>
                <p>{integrity.audit_events} audit events checked.</p>
                <details>
                  <summary>Details</summary>
                  <pre>{JSON.stringify(integrity, null, 2)}</pre>
                </details>
                <p>{integrity.note}</p>
              </div>
            )}
          </section>
          <section className="paper settings-form">
            <h2>
              <LockKeyhole size={19} />
              Period lock
            </h2>
            <p>
              Prevent posting on or before a date once records have been
              reviewed.
            </p>
            <Badge tone={data.lock_date ? "blue" : ""}>
              {data.lock_date
                ? `Locked through ${data.lock_date}`
                : "No period lock"}
            </Badge>
            <ActionForm
              label="Update period lock"
              submit={async (form) => {
                await mutate("lock_period", {
                  date: val(form, "date"),
                  reason: val(form, "reason"),
                });
                ctx.refresh();
                ctx.notify(
                  "Period lock updated and recorded in the audit log.",
                );
              }}
            >
              <Field label="Lock through date">
                <input
                  name="date"
                  type="date"
                  required
                  defaultValue={data.lock_date ?? localDate()}
                />
              </Field>
              <Field label="Reason for setting or changing lock">
                <input name="reason" required />
              </Field>
            </ActionForm>
          </section>
        </div>
      )}
    </>
  );
}
function BackupPanel({
  ctx,
  data,
  signedOut,
}: {
  ctx: Context;
  data: SettingsData;
  signedOut: () => void;
}) {
  const [error, setError] = useState("");
  const [restore, setRestore] = useState<{
    data_base64: string;
    password: string;
  }>();
  const [preview, setPreview] = useState<{
    company: Company;
    documents: number;
    created_at: string;
    verified: boolean;
    backup_sha256: string;
  }>();
  return (
    <>
      {error && <ErrorNote text={error} />}
      <div className="settings-columns">
        <section className="paper settings-form">
          <h2>
            <DatabaseBackup size={21} />
            Create a verified backup
          </h2>
          <p>
            Back up the database and every original supplier attachment
            together.
          </p>
          <ActionForm
            label="Create backup"
            submit={async (form) => {
              const result = await request<{ id: string; encrypted: boolean }>(
                "backup_create",
                { password: val(form, "password") },
              );
              ctx.refresh();
              ctx.notify(
                result.encrypted
                  ? "Encrypted backup created and verified."
                  : "Local backup created and verified.",
              );
              await download("backup", result.id);
            }}
          >
            <Field
              label="Backup passphrase (optional)"
              hint="Use at least 8 characters to encrypt the archive. Keep the passphrase separately; it is needed on a replacement PC."
            >
              <input
                name="password"
                type="password"
                autoComplete="new-password"
              />
            </Field>
          </ActionForm>
          <p className="note">
            The app makes an unencrypted local backup daily while open. A backup
            on this same disk cannot protect against disk failure; save a copy
            to a USB drive or another safe location.
          </p>
          <div className="backup-list">
            {data.backups.length ? (
              data.backups.map((b) => (
                <button
                  key={b.id}
                  onClick={() =>
                    download("backup", b.id).catch((e) => setError(message(e)))
                  }
                >
                  <DatabaseBackup size={17} />
                  <span>
                    {new Date(b.modified).toLocaleString("en-IN")}
                    <small>{(b.size / 1024 / 1024).toFixed(2)} MB</small>
                  </span>
                  <Download size={16} />
                </button>
              ))
            ) : (
              <p className="muted">No verified backups available.</p>
            )}
          </div>
        </section>
        <section className="paper settings-form">
          <h2>
            <Upload size={21} />
            Restore from a backup
          </h2>
          <p>
            Preview and verify the backup before replacing the current records.
            A safety copy is created first.
          </p>
          <ActionForm
            label="Preview backup"
            submit={async (form) => {
              const file = form.get("file") as File;
              if (!file?.size) throw new Error("Choose a backup ZIP.");
              const input = {
                data_base64: await encodeFile(file),
                password: val(form, "password"),
              };
              const result = await request<typeof preview>(
                "backup_preview",
                input,
              );
              setRestore(input);
              setPreview(result);
            }}
          >
            <Field label="ShopLedger backup ZIP">
              <input
                name="file"
                type="file"
                accept=".zip"
                required
                onChange={() => {
                  setPreview(undefined);
                  setRestore(undefined);
                }}
              />
            </Field>
            <Field label="Backup passphrase">
              <input name="password" type="password" autoComplete="off" />
            </Field>
          </ActionForm>
          {preview && restore && (
            <div className="restore-preview">
              <Badge tone="green">Verified archive</Badge>
              <h3>{preview.company.name}</h3>
              <p>
                {preview.documents} posted bills ·{" "}
                {new Date(preview.created_at).toLocaleString("en-IN")}
              </p>
              <ActionForm
                label="Restore these records"
                submit={async (form) => {
                  await request("backup_restore", {
                    ...restore,
                    verified_sha256: preview.backup_sha256,
                    confirm_company_name: val(form, "confirm"),
                    allow_different_company: form.has("different"),
                  });
                  ctx.notify(
                    "Backup restored. Sign in with the credentials from the restored shop.",
                  );
                  signedOut();
                }}
              >
                <Field label={`Type “${preview.company.name}” to restore`}>
                  <input name="confirm" required />
                </Field>
                {preview.company.id !== ctx.company.id && (
                  <label className="check-field">
                    <input name="different" type="checkbox" required />
                    Replace this workspace with the other shop’s records
                  </label>
                )}
              </ActionForm>
            </div>
          )}
        </section>
      </div>
    </>
  );
}
function ImportPanel({ ctx }: { ctx: Context }) {
  const [kind, setKind] = useState("PRODUCTS");
  const [date, setDate] = useState(localDate());
  const [file, setFile] = useState<File>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [prepared, setPrepared] = useState<Record<string, unknown>>();
  const [preview, setPreview] = useState<{
    valid: boolean;
    count: number;
    rows: { row: number; data: Record<string, string>; error: string | null }[];
  }>();
  function template() {
    const header =
      kind === "PRODUCTS"
        ? "sku,name,barcode,category,hsn,base_unit,precision,gst_percent,tax_category,tax_inclusive,retail_rupees,wholesale_rupees,low_stock_qty,secondary_unit,secondary_factor,opening_qty,opening_value_rupees\r\n"
        : "name,kind,phone,gstin,state_code,address,tax_regime,price_tier,opening_receivable_rupees,opening_payable_rupees\r\n";
    const url = URL.createObjectURL(
      new Blob([header], { type: "text/csv;charset=utf-8" }),
    );
    const a = document.createElement("a");
    a.href = url;
    a.download = `${kind.toLowerCase()}-template.csv`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 10000);
  }
  async function inspect() {
    if (!file) {
      setError("Choose an Excel or CSV file.");
      return;
    }
    setBusy(true);
    setError("");
    try {
      const input = {
        kind,
        name: file.name,
        business_date: date,
        data_base64: await encodeFile(file),
      };
      const result = await request<typeof preview>("import_preview", input);
      setPrepared(input);
      setPreview(result);
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }
  async function commit() {
    if (!prepared) return;
    setBusy(true);
    setError("");
    try {
      const result = await mutate<{ imported: number }>(
        "import_commit",
        prepared,
      );
      setPreview(undefined);
      setPrepared(undefined);
      ctx.refresh();
      ctx.notify(
        `Imported ${result.imported} records with their opening balances.`,
      );
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="paper settings-form import-panel">
      <div className="section-heading">
        <div>
          <h2>
            <FileSpreadsheet size={20} />
            Import business records
          </h2>
          <p>
            Preview and validate all rows before importing. Records are saved
            only when the entire import passes validation.
          </p>
        </div>
        <button onClick={template}>
          <Download size={16} />
          Download template
        </button>
      </div>
      <div className="form-grid">
        <Field label="Import type">
          <select
            value={kind}
            onChange={(e) => {
              setKind(e.target.value);
              setPreview(undefined);
              setPrepared(undefined);
            }}
          >
            <option value="PRODUCTS">Products & opening stock</option>
            <option value="PARTIES">Parties & opening dues</option>
          </select>
        </Field>
        <Field label="Opening date">
          <input
            type="date"
            value={date}
            onChange={(e) => {
              setDate(e.target.value);
              setPreview(undefined);
            }}
          />
        </Field>
      </div>
      <Field label="Excel (.xlsx) or UTF-8 CSV file">
        <input
          type="file"
          accept=".xlsx,.csv"
          onChange={(e) => {
            setFile(e.target.files?.[0]);
            setPreview(undefined);
            setPrepared(undefined);
          }}
        />
      </Field>
      <p className="note">
        Use the template’s column names. Currency columns use rupees with up to
        2 decimal places; quantities and conversion factors allow up to 4.
        Product tax categories: TAXABLE, NIL, EXEMPT, NON_GST. Party kinds:
        CUSTOMER, SUPPLIER, BOTH. Tax regimes: REGULAR, COMPOSITION,
        UNREGISTERED. Import up to 10,000 rows per file; the first worksheet is
        used.
      </p>
      {error && <ErrorNote text={error} />}
      <button
        className="primary"
        disabled={busy}
        onClick={() => void inspect()}
      >
        {busy ? (
          <LoaderCircle className="spin" size={16} />
        ) : (
          <Upload size={16} />
        )}
        Preview import
      </button>
      {preview && (
        <div className="import-preview">
          <div className="section-heading">
            <h3>{preview.count} rows reviewed</h3>
            <Badge tone={preview.valid ? "green" : "red"}>
              {preview.valid
                ? "Ready to import"
                : "Fix errors and preview again"}
            </Badge>
          </div>
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Row</th>
                  <th>Record</th>
                  <th>Result</th>
                </tr>
              </thead>
              <tbody>
                {preview.rows.slice(0, 100).map((r) => (
                  <tr key={r.row}>
                    <td>{r.row}</td>
                    <td>
                      {r.data.name || r.data.sku || "—"}
                      <small>{r.data.sku}</small>
                    </td>
                    <td>
                      {r.error ? (
                        <span className="text-red">{r.error}</span>
                      ) : (
                        <Badge tone="green">Valid</Badge>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {preview.count > 100 && (
            <p>
              Preview shows the first 100 rows. Validation includes every row.
            </p>
          )}
          <button
            className="primary"
            disabled={!preview.valid || busy}
            onClick={() => void commit()}
          >
            Import {preview.count} records
          </button>
        </div>
      )}
    </section>
  );
}
