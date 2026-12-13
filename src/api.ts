import { invoke, isTauri } from "@tauri-apps/api/core";

export type Role = "OWNER" | "CASHIER" | "ACCOUNTANT";
export interface User {
  id: string;
  name: string;
  username: string;
  role: Role;
}
export interface Company {
  id: string;
  name: string;
  gstin: string | null;
  state_code: string;
  address: string;
  phone: string;
  tax_regime: "REGULAR" | "COMPOSITION" | "UNREGISTERED";
}
export interface Unit {
  unit: string;
  factor: number;
}
export interface Product {
  id: string;
  sku: string;
  name: string;
  category: string;
  barcode: string;
  tax_category: string;
  hsn: string;
  base_unit: string;
  precision: number;
  gst_bps: number;
  inclusive: number;
  retail_paise: number;
  wholesale_paise: number;
  stock_qty: number;
  stock_value_paise?: number;
  low_stock_qty: number;
  units: Unit[];
}
export interface Party {
  id: string;
  name: string;
  kind: string;
  phone: string;
  gstin: string;
  state_code: string;
  address: string;
  tax_regime: string;
  price_tier: string;
  receivable_paise: number;
  payable_paise: number;
}
export type Kind = "SALE" | "PURCHASE" | "SALE_RETURN" | "PURCHASE_RETURN";
export interface LineInput {
  product_id: string;
  qty: number;
  unit: string;
  unit_price_paise: number;
  discount_paise: number;
  inclusive?: boolean;
  original_line_id?: string;
}
export interface Line extends LineInput {
  id: string;
  sku: string;
  description: string;
  hsn: string;
  category: string;
  unit_factor: number;
  base_qty: number;
  base_unit: string;
  gst_bps: number;
  taxable_paise: number;
  cgst_paise: number;
  sgst_paise: number;
  igst_paise: number;
  total_paise: number;
  cost_paise?: number;
  returnable_base_qty?: number;
}
export interface Invoice {
  id: string;
  number: string;
  kind: Kind;
  business_date: string;
  party_id: string | null;
  party: Party;
  company: Company;
  supplier_number: string;
  original_id: string | null;
  place_of_supply: string;
  subtotal_paise: number;
  discount_paise: number;
  taxable_paise: number;
  cgst_paise: number;
  sgst_paise: number;
  igst_paise: number;
  total_paise: number;
  allocated_paise: number;
  returned_paise: number;
  outstanding_paise: number;
  notes: string;
  lines: Line[];
  attachments?: Attachment[];
}
export interface Attachment {
  id: string;
  original_name: string;
  mime: string;
  size: number;
}
export interface InvoiceRow {
  id: string;
  number: string;
  kind: Kind;
  business_date: string;
  supplier_number: string;
  party_name: string;
  party_id: string | null;
  taxable_paise: number;
  total_paise: number;
  allocated_paise: number;
  returned_paise: number;
  attachment_count: number;
  cgst_paise: number;
  sgst_paise: number;
  igst_paise: number;
}
export interface Page<T> {
  rows: T[];
  total: number;
  page: number;
}
export interface ExportRun {
  id: string;
  kind: string;
  from_date: string;
  to_date: string;
  created_at: string;
  status: string;
  file_name: string | null;
}
export interface Job {
  id: string;
  state: "running" | "complete" | "cancelled" | "failed";
  progress?: number;
  message?: string;
  error?: string;
  file_name?: string;
}
export interface Filters {
  from_date: string;
  to_date: string;
  party_id: string;
  product_id: string;
  category: string;
  cashier_id: string;
  kind: string;
  include_cost: boolean;
}
export interface FileData {
  filename: string;
  mime: string;
  data_base64: string;
}
let token = "";
let actor = "";
export function setToken(value: string, userId = "") {
  token = value;
  actor = userId;
}
export async function request<T>(
  command: string,
  payload: unknown = {},
): Promise<T> {
  if (isTauri()) return invoke<T>("request", { command, payload, token });
  const response = await fetch("/api/command", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ command, payload, token }),
  });
  if (!response.ok)
    throw new Error(
      `The local engine is unavailable (${response.status}). Your saved records remain on this PC.`,
    );
  const result = await response.json();
  if (!result.ok) throw new Error(result.error);
  return result.data as T;
}
export async function mutate<T>(
  command: string,
  payload: Record<string, unknown>,
  key?: string,
) {
  const fingerprint = { ...payload };
  if (command === "create_user") delete fingerprint.password;
  const sorted = (value: unknown): unknown =>
    Array.isArray(value)
      ? value.map(sorted)
      : value && typeof value === "object"
        ? Object.fromEntries(
            Object.entries(value)
              .sort(([a], [b]) => a.localeCompare(b))
              .map(([k, v]) => [k, sorted(v)]),
          )
        : value;
  const digest = await crypto.subtle.digest(
    "SHA-256",
    new TextEncoder().encode(JSON.stringify(sorted(fingerprint))),
  );
  const hash = Array.from(new Uint8Array(digest), (b) =>
    b.toString(16).padStart(2, "0"),
  ).join("");
  const cache = `shopledger-request-v1:${actor}:${command}:${hash}`;
  const requestKey = key ?? localStorage.getItem(cache) ?? crypto.randomUUID();
  localStorage.setItem(cache, requestKey);
  const result = await request<T>(command, { ...payload, key: requestKey });
  localStorage.removeItem(cache);
  return result;
}
export function forgetPendingKey(key: string) {
  const remove: string[] = [];
  for (let i = 0; i < localStorage.length; i++) {
    const name = localStorage.key(i);
    if (
      name?.startsWith(`shopledger-request-v1:${actor}:`) &&
      localStorage.getItem(name) === key
    )
      remove.push(name);
  }
  remove.forEach((name) => localStorage.removeItem(name));
}
export function localDate() {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}
export const money = (paise: number) =>
  new Intl.NumberFormat("en-IN", {
    style: "currency",
    currency: "INR",
    maximumFractionDigits: 2,
  }).format(paise / 100);
export const quantity = (scaled: number) =>
  new Intl.NumberFormat("en-IN", { maximumFractionDigits: 4 }).format(
    scaled / 10000,
  );
export const plain = (scaled: number, places = 2) =>
  (scaled / 10 ** places).toFixed(places).replace(/\.?0+$/, "") || "0";
export function scaled(text: string, places: number): number {
  text = text.trim();
  if (!new RegExp(`^-?\\d+(?:\\.\\d{0,${places}})?$`).test(text.trim()))
    throw new Error(
      `Enter a plain number with at most ${places} decimal places.`,
    );
  const negative = text.startsWith("-");
  const [whole, fraction = ""] = text.replace("-", "").split(".");
  const n =
    BigInt(whole) * 10n ** BigInt(places) +
    BigInt(fraction.padEnd(places, "0"));
  const value = Number(negative ? -n : n);
  if (!Number.isSafeInteger(value)) throw new Error("Number is too large.");
  return value;
}
export async function encodeFile(file: File) {
  if (file.size > 256 * 1024 * 1024)
    throw new Error("Choose a file smaller than 256 MB.");
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",")[1]);
    reader.onerror = () => reject(new Error("Could not read this file."));
    reader.readAsDataURL(file);
  });
}
export async function download(
  kind: string,
  id: string,
  options: Record<string, unknown> = {},
) {
  const spec = { kind, id, ...options };
  if (isTauri()) {
    const file = await request<{ filename: string }>("file_info", spec);
    const { save } = await import("@tauri-apps/plugin-dialog");
    const destination = await save({ defaultPath: file.filename });
    if (destination) await request("file_save", { ...spec, destination });
    return;
  }
  const file = await request<FileData>("file_read", spec);
  const bytes = Uint8Array.from(atob(file.data_base64), (c) => c.charCodeAt(0));
  const url = URL.createObjectURL(new Blob([bytes], { type: file.mime }));
  const a = document.createElement("a");
  a.href = url;
  a.download = file.filename;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
}
export function message(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}
export async function openInvoiceForPrint(id: string, thermal = false) {
  if (isTauri()) {
    await invoke("open_invoice", { id, thermal, token });
    return;
  }
  const file = await request<FileData>("file_read", {
    kind: "invoice",
    id,
    thermal,
  });
  const bytes = Uint8Array.from(atob(file.data_base64), (c) => c.charCodeAt(0));
  const url = URL.createObjectURL(
    new Blob([bytes], { type: "application/pdf" }),
  );
  if (!window.open(url, "_blank")) {
    URL.revokeObjectURL(url);
    throw new Error(
      "The PDF window was blocked. Save the PDF, then open it to print.",
    );
  }
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}
