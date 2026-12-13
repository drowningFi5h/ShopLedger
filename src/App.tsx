import { useCallback, useEffect, useState } from "react";
import {
  LayoutDashboard,
  ShoppingCart,
  Package,
  Users,
  Wallet,
  FileSpreadsheet,
  Settings,
  LogOut,
  CircleCheck,
  ChevronRight,
  ReceiptText,
  PanelLeftClose,
  PanelLeftOpen,
  BookOpen,
  ArrowDownToLine,
} from "lucide-react";
import {
  request,
  setToken,
  message,
  localDate,
  money,
  quantity,
  type Company,
  type User,
  type InvoiceRow,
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
import Billing from "./Billing";
import {
  Stock,
  Parties,
  Documents,
  Money,
  SettingsPage,
  InvoiceDetail,
} from "./Records";
import Reports from "./Reports";

export type Screen =
  | "overview"
  | "billing"
  | "purchases"
  | "sales"
  | "stock"
  | "parties"
  | "money"
  | "reports"
  | "settings";
export interface Context {
  company: Company;
  user: User;
  revision: number;
  refresh: () => void;
  notify: (text: string) => void;
  navigate: (screen: Screen) => void;
  openInvoice: (id: string) => void;
}
export default function App() {
  const [boot, setBoot] = useState<{
    configured: boolean;
    company: Company | null;
  }>();
  const [user, setUser] = useState<User>();
  const [error, setError] = useState("");
  const [screen, setScreen] = useState<Screen>("overview");
  const [revision, setRevision] = useState(0);
  const [toast, setToast] = useState("");
  const [detail, setDetail] = useState("");
  const [collapsed, setCollapsed] = useState(false);
  const load = useCallback(
    () =>
      request<{ configured: boolean; company: Company | null }>("bootstrap")
        .then(setBoot)
        .catch((e) => setError(message(e))),
    [],
  );
  useEffect(() => {
    void load();
  }, [load, revision]);
  useEffect(() => {
    if (!toast) return;
    const timer = setTimeout(() => setToast(""), 6000);
    return () => clearTimeout(timer);
  }, [toast]);
  function signedIn(result: { token: string; user: User }) {
    setToken(result.token, result.user.id);
    setUser(result.user);
    setRevision((v) => v + 1);
  }
  async function logout() {
    try {
      await request("logout");
    } finally {
      setToken("");
      setUser(undefined);
      setScreen("overview");
    }
  }
  if (error)
    return (
      <div className="connection">
        <BookOpen size={38} />
        <h1>Workspace unavailable</h1>
        <ErrorNote text={error} />
        <p>
          Start the desktop app, or run <code>npm run dev</code> for the local
          browser workspace.
        </p>
        <button
          onClick={() => {
            setError("");
            void load();
          }}
        >
          Try again
        </button>
      </div>
    );
  if (!boot) return <Loading />;
  if (!user)
    return (
      <Auth
        configured={boot.configured}
        company={boot.company}
        signedIn={signedIn}
      />
    );
  if (!boot.company) return <Loading />;
  const ctx: Context = {
    company: boot.company,
    user,
    revision,
    refresh: () => setRevision((v) => v + 1),
    notify: setToast,
    navigate: setScreen,
    openInvoice: setDetail,
  };
  const accountant = user.role !== "CASHIER";
  const owner = user.role === "OWNER";
  const nav = [
    { id: "overview", label: "Overview", icon: LayoutDashboard, show: true },
    {
      id: "billing",
      label: "Billing counter",
      icon: ShoppingCart,
      show: user.role !== "ACCOUNTANT",
    },
    { id: "sales", label: "Sales register", icon: ReceiptText, show: true },
    {
      id: "purchases",
      label: "Purchases",
      icon: ArrowDownToLine,
      show: accountant,
    },
    { id: "stock", label: "Stock & products", icon: Package, show: true },
    { id: "parties", label: "Customers & suppliers", icon: Users, show: true },
    {
      id: "money",
      label: "Payments & expenses",
      icon: Wallet,
      show: accountant,
    },
    {
      id: "reports",
      label: "Reports & exports",
      icon: FileSpreadsheet,
      show: accountant,
    },
    { id: "settings", label: "Shop settings", icon: Settings, show: owner },
  ].filter((n) => n.show);
  const current = nav.find((n) => n.id === screen);
  return (
    <div className={`app ${collapsed ? "nav-collapsed" : ""}`}>
      <aside className="sidebar">
        <div className="brand">
          <div className="brand-mark">
            <BookOpen size={23} />
          </div>
          <div>
            <strong>ShopLedger</strong>
            <span>Retail business management</span>
          </div>
        </div>
        <div className="shop-label">
          <span className="shop-initial">{boot.company.name[0]}</span>
          <div>
            <strong>{boot.company.name}</strong>
            <span>
              {boot.company.tax_regime === "REGULAR"
                ? "Regular GST"
                : boot.company.tax_regime === "COMPOSITION"
                  ? "Composition"
                  : "Unregistered"}{" "}
              shop
            </span>
          </div>
        </div>
        <nav>
          {nav.map((n) => (
            <button
              key={n.id}
              className={screen === n.id ? "nav-item active" : "nav-item"}
              onClick={() => setScreen(n.id as Screen)}
              title={n.label}
            >
              <n.icon size={19} />
              <span>{n.label}</span>
              {screen === n.id && (
                <ChevronRight className="nav-arrow" size={15} />
              )}
            </button>
          ))}
        </nav>
        <div className="sidebar-bottom">
          <div className="local-status">
            <span />
            Local workspace
          </div>
          <p>Offline billing available.</p>
          <button
            className="user-menu"
            onClick={() => void logout()}
            title="Sign out"
          >
            <span className="avatar">{user.name[0]}</span>
            <span>
              <strong>{user.name}</strong>
              <small>{user.role.toLowerCase()}</small>
            </span>
            <LogOut size={16} />
          </button>
        </div>
      </aside>
      <div className="app-main">
        <header className="topbar">
          <div>
            <button
              className="icon-button"
              aria-label="Toggle navigation"
              onClick={() => setCollapsed(!collapsed)}
            >
              {collapsed ? (
                <PanelLeftOpen size={20} />
              ) : (
                <PanelLeftClose size={20} />
              )}
            </button>
            <span className="breadcrumb">
              Workspace <ChevronRight size={13} />{" "}
              <strong>{current?.label}</strong>
            </span>
          </div>
          <div className="topbar-right">
            <Badge tone="green">
              <CircleCheck size={12} />
              Offline access
            </Badge>
            <span>
              {new Date().toLocaleDateString("en-IN", {
                day: "numeric",
                month: "short",
                year: "numeric",
              })}
            </span>
          </div>
        </header>
        <main className={`workspace screen-${screen}`}>
          {screen === "overview" && <Overview ctx={ctx} />}
          {screen === "billing" && <Billing ctx={ctx} kind="SALE" />}
          {screen === "purchases" && <Documents ctx={ctx} purchases />}
          {screen === "sales" && <Documents ctx={ctx} />}
          {screen === "stock" && <Stock ctx={ctx} />}
          {screen === "parties" && <Parties ctx={ctx} />}
          {screen === "money" && <Money ctx={ctx} />}
          {screen === "reports" && <Reports ctx={ctx} />}
          {screen === "settings" && (
            <SettingsPage
              ctx={ctx}
              signedOut={() => {
                setToken("");
                setUser(undefined);
                ctx.refresh();
              }}
            />
          )}
        </main>
        <footer className="app-footer">
          <span>ShopLedger · Pilot 0.1</span>
          <span>
            Local records · INR · {boot.company.gstin || "No GST registration"}
          </span>
        </footer>
      </div>
      {toast && (
        <div className="toast" role="status">
          <CircleCheck size={18} />
          {toast}
          <button
            className="icon-button"
            aria-label="Dismiss notification"
            onClick={() => setToast("")}
          >
            ×
          </button>
        </div>
      )}
      {detail && (
        <InvoiceDetail ctx={ctx} id={detail} close={() => setDetail("")} />
      )}
    </div>
  );
}
function Auth({
  configured,
  company,
  signedIn,
}: {
  configured: boolean;
  company: Company | null;
  signedIn: (r: { token: string; user: User }) => void;
}) {
  const [regime, setRegime] = useState("REGULAR");
  return (
    <div className="auth-layout">
      <section className="auth-story">
        <div className="brand">
          <div className="brand-mark">
            <BookOpen />
          </div>
          <strong>ShopLedger</strong>
        </div>
        <div>
          <p className="auth-kicker">Retail business management</p>
          <h1>
            Billing, inventory
            <br />
            and accounts.
          </h1>
          <p>
            Manage sales, stock, and financial records in one local workspace.
            Prepare digital bills and registers for accountant review.
          </p>
          <ul>
            <li>
              <CircleCheck size={18} />
              Process sales without an internet connection
            </li>
            <li>
              <CircleCheck size={18} />
              Track inventory and outstanding balances
            </li>
            <li>
              <CircleCheck size={18} />
              Export sales to Excel and supporting documents
            </li>
          </ul>
        </div>
        <span>Local records for daily retail operations.</span>
      </section>
      <section className="auth-panel">
        <div className="auth-form">
          <Badge tone="blue">Local workspace</Badge>
          <h2>
            {configured
              ? `Sign in${company ? ` to ${company.name}` : ""}`
              : "Business setup"}
          </h2>
          <p>
            {configured
              ? "Enter your credentials to access this workspace."
              : "Enter the business details and create an owner account."}
          </p>
          <ActionForm
            label={configured ? "Sign in" : "Create workspace"}
            submit={async (data) => {
              const payload = configured
                ? {
                    username: val(data, "username"),
                    password: val(data, "password"),
                  }
                : {
                    company: {
                      id: "",
                      name: val(data, "shop_name"),
                      gstin: val(data, "gstin") || null,
                      state_code: val(data, "state_code"),
                      address: val(data, "address"),
                      phone: val(data, "phone"),
                      tax_regime: regime,
                    },
                    name: val(data, "name"),
                    username: val(data, "username"),
                    password: val(data, "password"),
                  };
              signedIn(await request(configured ? "login" : "setup", payload));
            }}
          >
            {!configured && (
              <>
                <Field label="Legal business name">
                  <input
                    name="shop_name"
                    required
                    placeholder="e.g. Sharma Hardware & Supply"
                  />
                </Field>
                <div className="form-grid">
                  <Field label="Tax registration">
                    <select
                      value={regime}
                      onChange={(e) => setRegime(e.target.value)}
                    >
                      {regimeOptions}
                    </select>
                  </Field>
                  <Field label="State code">
                    <input
                      name="state_code"
                      required
                      pattern="[0-9]{2}"
                      maxLength={2}
                      placeholder="27"
                    />
                  </Field>
                </div>
                <Field label="GSTIN">
                  <input
                    name="gstin"
                    required={regime !== "UNREGISTERED"}
                    maxLength={15}
                    placeholder="15-character GSTIN"
                  />
                </Field>
                <Field label="Business address">
                  <input name="address" required />
                </Field>
                <div className="form-grid">
                  <Field label="Phone">
                    <input name="phone" type="tel" />
                  </Field>
                  <Field label="Owner’s name">
                    <input name="name" required />
                  </Field>
                </div>
              </>
            )}
            <Field label="Username">
              <input
                name="username"
                required
                autoComplete="username"
                autoFocus={configured}
              />
            </Field>
            <Field
              label="Password"
              hint={
                !configured
                  ? "Use at least 8 characters. This password is required for local sign-in."
                  : undefined
              }
            >
              <input
                name="password"
                type="password"
                required
                minLength={configured ? 1 : 8}
                autoComplete={configured ? "current-password" : "new-password"}
              />
            </Field>
          </ActionForm>
          <p className="auth-footnote">
            Records are stored on this PC. Save an external backup to protect
            against data loss.
          </p>
        </div>
      </section>
    </div>
  );
}
function Overview({ ctx }: { ctx: Context }) {
  interface Dashboard {
    trade: { net_sales_paise: number; bills: number };
    money?: { received_paise: number; paid_paise: number };
    expenses_paise?: number;
    cash_paise?: number;
    stock_value_paise?: number;
    receivable_paise?: number;
    payable_paise?: number;
    low_stock: { id: string; name: string; qty: number; base_unit: string }[];
    recent: InvoiceRow[];
  }
  const [data, setData] = useState<Dashboard>();
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    request<Dashboard>("dashboard", { date: localDate() })
      .then((r) => {
        if (active) setData(r);
      })
      .catch((e) => setError(message(e)));
    return () => {
      active = false;
    };
  }, [ctx.revision]);
  if (error) return <ErrorNote text={error} />;
  if (!data) return <Loading />;
  return (
    <>
      <div className="page-heading">
        <div>
          <h1>Business overview</h1>
          <p>Daily sales, receipts, payments, and inventory balances.</p>
        </div>
        {ctx.user.role !== "ACCOUNTANT" && (
          <button className="primary" onClick={() => ctx.navigate("billing")}>
            <ShoppingCart size={17} />
            New sale <kbd>F10</kbd>
          </button>
        )}
      </div>
      <section className="day-strip">
        <div className="day-main">
          <span>Net sales today</span>
          <strong>{money(data.trade.net_sales_paise)}</strong>
          <small>{data.trade.bills} sales bills · returns included</small>
        </div>
        {data.money && (
          <>
            <div>
              <span>Total receipts</span>
              <strong>{money(data.money.received_paise)}</strong>
              <small>Receipts and supplier refunds</small>
            </div>
            <div>
              <span>Total payments</span>
              <strong>
                {money(data.money.paid_paise + (data.expenses_paise ?? 0))}
              </strong>
              <small>Payments, refunds, and expenses</small>
            </div>
            <div>
              <span>Cash book balance</span>
              <strong>{money(data.cash_paise ?? 0)}</strong>
              <small>Reconcile against physical cash</small>
            </div>
          </>
        )}
      </section>
      <div className="overview-columns">
        <section className="paper">
          <div className="section-heading">
            <h2>Recent bills</h2>
            <button
              className="text-button"
              onClick={() => ctx.navigate("sales")}
            >
              Open sales register <ChevronRight size={15} />
            </button>
          </div>
          {data.recent.length ? (
            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>Bill</th>
                    <th>Customer / supplier</th>
                    <th>Type</th>
                    <th className="num">Amount</th>
                  </tr>
                </thead>
                <tbody>
                  {data.recent.map((row) => (
                    <tr
                      key={row.id}
                      onClick={() => ctx.openInvoice(row.id)}
                      className="clickable"
                    >
                      <td>
                        <strong className="linkish">{row.number}</strong>
                        <small>{row.business_date}</small>
                      </td>
                      <td>{row.party_name}</td>
                      <td>
                        <Badge>
                          {row.kind.toLowerCase().replace("_", " ")}
                        </Badge>
                      </td>
                      <td className="num">{money(row.total_paise)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : (
            <div className="overview-empty">
              <ReceiptText size={25} />
              <h3>No transactions recorded</h3>
              <p>Add products and opening stock to begin billing.</p>
              <button onClick={() => ctx.navigate("stock")}>
                Set up stock
              </button>
            </div>
          )}
        </section>
        <div className="overview-side">
          {data.receivable_paise !== undefined && (
            <section className="paper dues">
              <h2>Outstanding balances</h2>
              <button onClick={() => ctx.navigate("parties")}>
                <span>Customer receivables</span>
                <strong>{money(data.receivable_paise)}</strong>
                <ChevronRight size={16} />
              </button>
              <button onClick={() => ctx.navigate("parties")}>
                <span>Supplier payables</span>
                <strong>{money(data.payable_paise ?? 0)}</strong>
                <ChevronRight size={16} />
              </button>
              <p>Balances include advances and returns.</p>
            </section>
          )}
          <section className="paper low-stock">
            <div className="section-heading">
              <h2>Low stock alerts</h2>
              <Package size={18} />
            </div>
            {data.low_stock.length ? (
              data.low_stock.map((p) => (
                <div className="stock-alert" key={p.id}>
                  <span>{p.name}</span>
                  <Badge tone={p.qty === 0 ? "red" : "amber"}>
                    {quantity(p.qty)} {p.base_unit}
                  </Badge>
                </div>
              ))
            ) : (
              <p className="muted">
                No items are below their stock alert level.
              </p>
            )}
            <button
              className="text-button"
              onClick={() => ctx.navigate("stock")}
            >
              Review inventory <ChevronRight size={15} />
            </button>
          </section>
        </div>
      </div>
      <section className="handoff-strip">
        <div className="handoff-icon">
          <FileSpreadsheet size={26} />
        </div>
        <div>
          <h3>Accountant records package</h3>
          <p>
            Sales and purchase registers, bill PDFs, and original supplier
            documents in one package.
          </p>
        </div>
        <button
          onClick={() => ctx.navigate("reports")}
          disabled={ctx.user.role === "CASHIER"}
        >
          Prepare records <ChevronRight size={16} />
        </button>
      </section>
    </>
  );
}
