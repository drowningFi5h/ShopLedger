use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Validation(String),
    #[error("Please sign in again")]
    Unauthorized,
    #[error("Your role does not permit this action")]
    Forbidden,
    #[error("Database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("File: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid data: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Spreadsheet: {0}")]
    Excel(#[from] rust_xlsxwriter::XlsxError),
    #[error("Archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("CSV: {0}")]
    Csv(#[from] csv::Error),
}
pub type Result<T> = std::result::Result<T, Error>;
pub fn invalid<T>(message: impl Into<String>) -> Result<T> {
    Err(Error::Validation(message.into()))
}
pub fn id() -> String {
    uuid::Uuid::now_v7().to_string()
}
pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
pub fn hash(bytes: &[u8]) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(bytes))
}
pub fn round_ratio(n: i128, d: i128) -> Result<i64> {
    if n < 0 || d <= 0 {
        return invalid("Invalid amount or conversion");
    }
    i64::try_from((n + d / 2) / d)
        .map_err(|_| Error::Validation("Amount exceeds supported range".into()))
}
pub fn validate_date(value: &str) -> Result<chrono::NaiveDate> {
    if value.len() != 10 {
        return invalid("Use a valid YYYY-MM-DD date");
    }
    let date = chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| Error::Validation("Use a valid YYYY-MM-DD date".into()))?;
    if date.format("%Y-%m-%d").to_string() != value {
        return invalid("Use a valid YYYY-MM-DD date");
    }
    Ok(date)
}
pub fn required(value: &str, label: &str) -> Result<()> {
    if value.trim().is_empty() || value.len() > 500 {
        return invalid(format!("{label} is required (maximum 500 characters)"));
    }
    Ok(())
}
pub fn state(value: &str) -> Result<()> {
    if value.len() != 2 || !value.bytes().all(|v| v.is_ascii_digit()) || value == "00" {
        return invalid("State code must be two digits");
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub name: String,
    pub username: String,
    pub role: String,
}
impl User {
    pub fn permit(&self, permission: &str) -> Result<()> {
        let allowed = self.role == "OWNER"
            || match self.role.as_str() {
                "CASHIER" => matches!(
                    permission,
                    "read" | "sale" | "receipt" | "draft" | "print" | "party"
                ),
                "ACCOUNTANT" => matches!(
                    permission,
                    "read"
                        | "purchase"
                        | "receipt"
                        | "payment"
                        | "expense"
                        | "export"
                        | "cost"
                        | "return"
                        | "print"
                        | "attachment"
                        | "party"
                ),
                _ => false,
            };
        if allowed {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Company {
    pub id: String,
    pub name: String,
    pub gstin: Option<String>,
    pub state_code: String,
    pub address: String,
    pub phone: String,
    pub tax_regime: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductInput {
    pub sku: String,
    #[serde(default)]
    pub barcode: String,
    pub name: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub hsn: String,
    pub base_unit: String,
    #[serde(default)]
    pub precision: u32,
    #[serde(default)]
    pub gst_bps: i64,
    #[serde(default = "taxable")]
    pub tax_category: String,
    #[serde(default = "yes")]
    pub inclusive: bool,
    pub retail_paise: i64,
    #[serde(default)]
    pub wholesale_paise: i64,
    #[serde(default)]
    pub low_stock_qty: i64,
    #[serde(default)]
    pub secondary_unit: String,
    #[serde(default)]
    pub secondary_factor: i64,
}
fn taxable() -> String {
    "TAXABLE".into()
}
fn yes() -> bool {
    true
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartyInput {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub gstin: String,
    pub state_code: String,
    #[serde(default)]
    pub address: String,
    #[serde(default = "retail")]
    pub price_tier: String,
    #[serde(default = "unregistered")]
    pub tax_regime: String,
}
fn retail() -> String {
    "RETAIL".into()
}
fn unregistered() -> String {
    "UNREGISTERED".into()
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LineInput {
    pub product_id: String,
    pub qty: i64,
    pub unit: String,
    pub unit_price_paise: i64,
    #[serde(default)]
    pub discount_paise: i64,
    #[serde(default)]
    pub inclusive: Option<bool>,
    #[serde(default)]
    pub original_line_id: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tender {
    pub amount_paise: i64,
    pub mode: String,
    #[serde(default)]
    pub reference: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvoiceInput {
    pub kind: String,
    pub business_date: String,
    #[serde(default)]
    pub party_id: Option<String>,
    pub place_of_supply: String,
    #[serde(default)]
    pub supplier_number: String,
    #[serde(default)]
    pub original_id: Option<String>,
    #[serde(default)]
    pub notes: String,
    pub lines: Vec<LineInput>,
    #[serde(default)]
    pub tenders: Vec<Tender>,
    #[serde(default)]
    pub draft_id: Option<String>,
    #[serde(default)]
    pub input_tax_recoverable: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Line {
    pub id: String,
    pub product_id: String,
    pub original_line_id: Option<String>,
    pub position: i64,
    pub sku: String,
    pub description: String,
    pub hsn: String,
    pub category: String,
    pub qty: i64,
    pub unit: String,
    pub unit_factor: i64,
    pub base_qty: i64,
    pub base_unit: String,
    pub unit_price_paise: i64,
    pub discount_paise: i64,
    pub inclusive: bool,
    pub gst_bps: i64,
    pub tax_category: String,
    pub taxable_paise: i64,
    pub cgst_paise: i64,
    pub sgst_paise: i64,
    pub igst_paise: i64,
    pub total_paise: i64,
    pub cost_paise: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Invoice {
    pub id: String,
    pub number: String,
    pub kind: String,
    pub business_date: String,
    pub party_id: Option<String>,
    pub party: serde_json::Value,
    pub company: Company,
    pub place_of_supply: String,
    pub original_id: Option<String>,
    pub supplier_number: String,
    pub subtotal_paise: i64,
    pub discount_paise: i64,
    pub taxable_paise: i64,
    pub cgst_paise: i64,
    pub sgst_paise: i64,
    pub igst_paise: i64,
    pub total_paise: i64,
    pub allocated_paise: i64,
    pub returned_paise: i64,
    pub outstanding_paise: i64,
    pub input_tax_recoverable: bool,
    pub notes: String,
    pub created_by: String,
    pub posted_at: String,
    pub lines: Vec<Line>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Filters {
    pub from_date: String,
    pub to_date: String,
    #[serde(default)]
    pub party_id: String,
    #[serde(default)]
    pub product_id: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub cashier_id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub include_cost: bool,
}
impl Filters {
    pub fn validate(&self) -> Result<()> {
        validate_date(&self.from_date)?;
        validate_date(&self.to_date)?;
        if self.from_date > self.to_date {
            return invalid("Start date must not follow end date");
        }
        Ok(())
    }
}
