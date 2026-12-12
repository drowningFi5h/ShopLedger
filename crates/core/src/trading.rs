use crate::{db, model::*};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::collections::HashMap;

pub fn calculate(conn: &Connection, user: &User, input: &InvoiceInput) -> Result<Invoice> {
    if !matches!(
        input.kind.as_str(),
        "SALE" | "PURCHASE" | "SALE_RETURN" | "PURCHASE_RETURN"
    ) {
        return invalid("Choose a valid document type");
    }
    user.permit(match input.kind.as_str() {
        "SALE" => "sale",
        "PURCHASE" => "purchase",
        _ => "return",
    })?;
    validate_date(&input.business_date)?;
    state(&input.place_of_supply)?;
    if input.lines.is_empty() || input.lines.len() > 500 {
        return invalid("A bill must contain 1–500 lines");
    }
    let company = db::company_on(conn, &input.business_date)?;
    let party = if let Some(pid) = &input.party_id {
        db::rows(conn, "SELECT * FROM parties WHERE id=?1", [pid])?
            .into_iter()
            .next()
            .ok_or_else(|| Error::Validation("Customer or supplier not found".into()))?
    } else {
        json!({"name":"Walk-in customer","gstin":"","address":"","state_code":company.state_code,"price_tier":"RETAIL"})
    };
    let purchase = matches!(input.kind.as_str(), "PURCHASE" | "PURCHASE_RETURN");
    if purchase && input.party_id.is_none() {
        return invalid("Select a supplier for this purchase");
    }
    if purchase && party["kind"] == "CUSTOMER" {
        return invalid("Select a supplier, or a party marked both");
    }
    if !purchase && party["kind"] == "SUPPLIER" {
        return invalid("Select a customer, or a party marked both");
    }
    if input.kind == "PURCHASE" {
        required(&input.supplier_number, "Supplier bill number")?;
    }
    let is_return = input.kind.ends_with("RETURN");
    let original = if is_return {
        let original = db::invoice(
            conn,
            input
                .original_id
                .as_deref()
                .ok_or_else(|| Error::Validation("Select the original bill for a return".into()))?,
        )?;
        if original.kind != if purchase { "PURCHASE" } else { "SALE" }
            || original.party_id != input.party_id
        {
            return invalid("Return type and party must match the original bill");
        }
        if input.business_date < original.business_date {
            return invalid("A return cannot be dated before its original bill");
        }
        Some(original)
    } else {
        None
    };
    let recoverable = if let Some(o) = &original {
        o.input_tax_recoverable
    } else {
        purchase && company.tax_regime == "REGULAR" && input.input_tax_recoverable
    };
    let mut result = Invoice {
        id: id(),
        number: String::new(),
        kind: input.kind.clone(),
        business_date: input.business_date.clone(),
        party_id: input.party_id.clone(),
        party,
        company,
        place_of_supply: input.place_of_supply.clone(),
        original_id: input.original_id.clone(),
        supplier_number: input.supplier_number.clone(),
        subtotal_paise: 0,
        discount_paise: 0,
        taxable_paise: 0,
        cgst_paise: 0,
        sgst_paise: 0,
        igst_paise: 0,
        total_paise: 0,
        allocated_paise: 0,
        returned_paise: 0,
        outstanding_paise: 0,
        input_tax_recoverable: recoverable,
        notes: input.notes.clone(),
        created_by: user.id.clone(),
        posted_at: String::new(),
        lines: Vec::new(),
    };
    let mut stock: HashMap<String, (i64, i64)> = HashMap::new();
    let mut returned_in_cart: HashMap<String, i64> = HashMap::new();
    for (position, item) in input.lines.iter().enumerate() {
        if item.qty <= 0
            || item.qty > 1_000_000_000_000
            || item.unit_price_paise < 0
            || item.unit_price_paise > 1_000_000_000_000
            || item.discount_paise < 0
        {
            return invalid("Quantity and price are outside the supported range");
        }
        let p = db::rows(
            conn,
            "SELECT * FROM products WHERE id=?1 AND active=1",
            [&item.product_id],
        )?
        .into_iter()
        .next()
        .ok_or_else(|| Error::Validation("Product not found or inactive".into()))?;
        let factor: i64 = if let Some(old) = original.as_ref().and_then(|o| {
            o.lines
                .iter()
                .find(|l| Some(l.id.as_str()) == item.original_line_id.as_deref())
        }) {
            old.unit_factor
        } else {
            conn.query_row(
                "SELECT factor FROM product_units WHERE product_id=?1 AND unit=?2",
                params![item.product_id, item.unit],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| Error::Validation("Unit is not configured for this product".into()))?
        };
        let raw = item.qty as i128 * factor as i128;
        if raw % 10000 != 0 {
            return invalid("Unit conversion produces more than four decimal places");
        }
        let base_qty = i64::try_from(raw / 10000)
            .map_err(|_| Error::Validation("Quantity is too large".into()))?;
        let precision = p["precision"].as_u64().unwrap_or(0) as u32;
        if base_qty <= 0
            || base_qty > 1_000_000_000_000
            || base_qty % 10_i64.pow(4 - precision) != 0
        {
            return invalid(format!(
                "{} allows {precision} decimal places in {}; the quantity must be within supported limits",
                p["name"].as_str().unwrap_or("Product"),
                p["base_unit"].as_str().unwrap_or("base units")
            ));
        }
        let (stock_qty, stock_value) = *stock.entry(item.product_id.clone()).or_insert_with(|| {
            conn.query_row(
                "SELECT qty,value_paise FROM stock_balances WHERE product_id=?1",
                [&item.product_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap_or((0, 0))
        });
        let outgoing = input.kind == "SALE" || input.kind == "PURCHASE_RETURN";
        if outgoing && base_qty > stock_qty {
            return invalid(format!(
                "Not enough stock for {}. Record the purchase or a stock correction first.",
                p["name"].as_str().unwrap_or("this item")
            ));
        }
        let mut line = Line {
            id: id(),
            product_id: item.product_id.clone(),
            original_line_id: item.original_line_id.clone(),
            position: position as i64,
            sku: p["sku"].as_str().unwrap_or("").into(),
            description: p["name"].as_str().unwrap_or("").into(),
            hsn: p["hsn"].as_str().unwrap_or("").into(),
            category: p["category"].as_str().unwrap_or("").into(),
            qty: item.qty,
            unit: item.unit.clone(),
            unit_factor: factor,
            base_qty,
            base_unit: p["base_unit"].as_str().unwrap_or("").into(),
            unit_price_paise: item.unit_price_paise,
            discount_paise: item.discount_paise,
            inclusive: item.inclusive.unwrap_or(p["inclusive"].as_i64() == Some(1)),
            gst_bps: p["gst_bps"].as_i64().unwrap_or(0),
            tax_category: p["tax_category"].as_str().unwrap_or("TAXABLE").into(),
            taxable_paise: 0,
            cgst_paise: 0,
            sgst_paise: 0,
            igst_paise: 0,
            total_paise: 0,
            cost_paise: 0,
        };
        if let Some(original) = &original {
            let oid = item.original_line_id.as_deref().ok_or_else(|| {
                Error::Validation("Each return line must reference the original line".into())
            })?;
            let old = original
                .lines
                .iter()
                .find(|l| l.id == oid && l.product_id == item.product_id)
                .ok_or_else(|| {
                    Error::Validation("Return line is not on the original bill".into())
                })?;
            if factor != old.unit_factor || item.unit != old.unit {
                return invalid("Return using the original bill's unit and conversion");
            }
            let earlier=db::rows(conn,"SELECT coalesce(sum(base_qty),0) qty,coalesce(sum(discount_paise),0) discount,coalesce(sum(taxable_paise),0) taxable,coalesce(sum(cgst_paise),0) cgst,coalesce(sum(sgst_paise),0) sgst,coalesce(sum(igst_paise),0) igst,coalesce(sum(cost_paise),0) cost FROM invoice_items WHERE original_line_id=?1",[oid])?.remove(0);
            let previous = earlier["qty"].as_i64().unwrap_or(0)
                + returned_in_cart.get(oid).copied().unwrap_or(0);
            if previous + base_qty > old.base_qty {
                return invalid("Returned quantity exceeds the remaining original quantity");
            }
            if returned_in_cart.contains_key(oid) {
                return invalid("Combine duplicate return lines before posting");
            }
            returned_in_cart.insert(oid.into(), base_qty);
            let last = previous + base_qty == old.base_qty;
            let portion = |amount: i64, key: &str| -> Result<i64> {
                if last {
                    Ok(amount - earlier[key].as_i64().unwrap_or(0))
                } else {
                    round_ratio(amount as i128 * base_qty as i128, old.base_qty as i128)
                }
            };
            line.sku = old.sku.clone();
            line.description = old.description.clone();
            line.hsn = old.hsn.clone();
            line.category = old.category.clone();
            line.base_unit = old.base_unit.clone();
            line.unit_price_paise = old.unit_price_paise;
            line.inclusive = old.inclusive;
            line.gst_bps = old.gst_bps;
            line.tax_category = old.tax_category.clone();
            line.discount_paise = portion(old.discount_paise, "discount")?;
            line.taxable_paise = portion(old.taxable_paise, "taxable")?;
            line.cgst_paise = portion(old.cgst_paise, "cgst")?;
            line.sgst_paise = portion(old.sgst_paise, "sgst")?;
            line.igst_paise = portion(old.igst_paise, "igst")?;
            line.total_paise =
                line.taxable_paise + line.cgst_paise + line.sgst_paise + line.igst_paise;
            line.cost_paise = if purchase {
                round_ratio(stock_value as i128 * base_qty as i128, stock_qty as i128)?
            } else {
                portion(old.cost_paise, "cost")?
            };
        } else {
            if input.kind == "SALE" && user.role == "CASHIER" {
                let key = if result.party["price_tier"] == "WHOLESALE" {
                    "wholesale_paise"
                } else {
                    "retail_paise"
                };
                let expected =
                    round_ratio(p[key].as_i64().unwrap_or(0) as i128 * factor as i128, 10000)?;
                if item.unit_price_paise != expected
                    || item.discount_paise != 0
                    || line.inclusive != (p["inclusive"].as_i64() == Some(1))
                {
                    return invalid("Ask the owner to apply a price or discount override");
                }
            }
            let gross = round_ratio(item.unit_price_paise as i128 * item.qty as i128, 10000)?;
            if gross > 9_000_000_000_000 {
                return invalid("Line value exceeds the supported range");
            }
            if line.discount_paise > gross {
                return invalid("Line discount exceeds its price");
            }
            let net = gross - line.discount_paise;
            let charge_tax = if purchase {
                result.party["tax_regime"] == "REGULAR"
            } else {
                result.company.tax_regime == "REGULAR"
            };
            let rate = if charge_tax && line.tax_category == "TAXABLE" {
                line.gst_bps
            } else {
                0
            };
            line.gst_bps = rate;
            let taxable = if line.inclusive && rate > 0 {
                round_ratio(net as i128 * 10000, 10000 + rate as i128)?
            } else {
                net
            };
            let tax = if line.inclusive {
                net - taxable
            } else {
                round_ratio(taxable as i128 * rate as i128, 10000)?
            };
            line.taxable_paise = taxable;
            let supplier_state = if purchase {
                result.party["state_code"]
                    .as_str()
                    .unwrap_or(&result.company.state_code)
            } else {
                &result.company.state_code
            };
            if supplier_state == input.place_of_supply {
                line.cgst_paise = tax / 2;
                line.sgst_paise = tax - line.cgst_paise;
            } else {
                line.igst_paise = tax;
            }
            line.total_paise = taxable + tax;
            line.cost_paise = if purchase {
                if recoverable {
                    taxable
                } else {
                    line.total_paise
                }
            } else {
                round_ratio(stock_value as i128 * base_qty as i128, stock_qty as i128)?
            };
        }
        let new_stock = if outgoing {
            (stock_qty - base_qty, stock_value - line.cost_paise)
        } else {
            (stock_qty + base_qty, stock_value + line.cost_paise)
        };
        if new_stock.0 > 9_000_000_000_000 || new_stock.1 > 9_000_000_000_000_000 {
            return invalid("Stock balance exceeds the supported range");
        }
        stock.insert(item.product_id.clone(), new_stock);
        result.subtotal_paise += line.taxable_paise + line.discount_paise;
        result.discount_paise += line.discount_paise;
        result.taxable_paise += line.taxable_paise;
        result.cgst_paise += line.cgst_paise;
        result.sgst_paise += line.sgst_paise;
        result.igst_paise += line.igst_paise;
        result.total_paise += line.total_paise;
        if result.total_paise > 9_000_000_000_000 {
            return invalid("Bill total exceeds the supported range");
        }
        result.lines.push(line);
    }
    let paid: i128 = input.tenders.iter().map(|t| t.amount_paise as i128).sum();
    if paid < 0
        || paid > result.total_paise as i128
        || input.tenders.iter().any(|t| t.amount_paise <= 0)
    {
        return invalid("Payment must be positive and cannot exceed this bill's total");
    }
    result.allocated_paise = paid as i64;
    result.outstanding_paise = result.total_paise - paid as i64;
    Ok(result)
}

pub fn post(conn: &Connection, user: &User, input: &InvoiceInput) -> Result<Value> {
    let mut inv = calculate(conn, user, input)?;
    let fy = db::financial_year(conn, &input.business_date)?;
    if inv.party_id.is_none() && inv.allocated_paise != inv.total_paise {
        return invalid("Select a named customer for a credit sale or an unpaid return");
    }
    inv.number = db::number(conn, &fy, &input.kind)?;
    inv.posted_at = now();
    conn.execute("INSERT INTO invoices(id,fy_id,kind,status,number,supplier_number,business_date,party_id,party_snapshot,company_snapshot,tax_regime,place_of_supply,original_id,subtotal_paise,discount_paise,taxable_paise,cgst_paise,sgst_paise,igst_paise,total_paise,input_tax_recoverable,notes,created_by,created_at) VALUES(?1,?2,?3,'DRAFT',?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23)",params![inv.id,fy,inv.kind,inv.number,inv.supplier_number,inv.business_date,inv.party_id,serde_json::to_string(&inv.party)?,serde_json::to_string(&inv.company)?,inv.company.tax_regime,inv.place_of_supply,inv.original_id,inv.subtotal_paise,inv.discount_paise,inv.taxable_paise,inv.cgst_paise,inv.sgst_paise,inv.igst_paise,inv.total_paise,inv.input_tax_recoverable,inv.notes,user.id,now()])?;
    let outgoing = matches!(inv.kind.as_str(), "SALE" | "PURCHASE_RETURN");
    let sign = if outgoing { -1 } else { 1 };
    for l in &inv.lines {
        conn.execute("INSERT INTO invoice_items VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25)",params![l.id,inv.id,l.product_id,l.original_line_id,l.position,l.sku,l.description,l.hsn,l.category,l.qty,l.unit,l.unit_factor,l.base_qty,l.base_unit,l.unit_price_paise,l.discount_paise,l.inclusive,l.gst_bps,l.tax_category,l.taxable_paise,l.cgst_paise,l.sgst_paise,l.igst_paise,l.total_paise,l.cost_paise])?;
        db::move_stock(
            conn,
            user,
            &l.product_id,
            sign * l.base_qty,
            sign * l.cost_paise,
            &inv.kind,
            &inv.id,
            Some(&l.id),
            &inv.notes,
        )?;
    }
    let p = inv.party_id.as_deref();
    let cost: i64 = inv.lines.iter().map(|l| l.cost_paise).sum();
    let mut j = Vec::new();
    match inv.kind.as_str() {
        "SALE" => {
            j.extend([
                ("AR", inv.total_paise, 0, p),
                ("SALES", 0, inv.taxable_paise, None),
                ("OUTPUT_CGST", 0, inv.cgst_paise, None),
                ("OUTPUT_SGST", 0, inv.sgst_paise, None),
                ("OUTPUT_IGST", 0, inv.igst_paise, None),
                ("COGS", cost, 0, None),
                ("INVENTORY", 0, cost, None),
            ]);
        }
        "SALE_RETURN" => {
            j.extend([
                ("AR", 0, inv.total_paise, p),
                ("SALES", inv.taxable_paise, 0, None),
                ("OUTPUT_CGST", inv.cgst_paise, 0, None),
                ("OUTPUT_SGST", inv.sgst_paise, 0, None),
                ("OUTPUT_IGST", inv.igst_paise, 0, None),
                ("INVENTORY", cost, 0, None),
                ("COGS", 0, cost, None),
            ]);
        }
        "PURCHASE" => {
            j.push(("AP", 0, inv.total_paise, p));
            j.push(("INVENTORY", cost, 0, None));
            if inv.input_tax_recoverable {
                j.extend([
                    ("INPUT_CGST", inv.cgst_paise, 0, None),
                    ("INPUT_SGST", inv.sgst_paise, 0, None),
                    ("INPUT_IGST", inv.igst_paise, 0, None),
                ]);
            }
        }
        _ => {
            j.push(("AP", inv.total_paise, 0, p));
            j.push(("INVENTORY", 0, cost, None));
            let expected = if inv.input_tax_recoverable {
                j.extend([
                    ("INPUT_CGST", 0, inv.cgst_paise, None),
                    ("INPUT_SGST", 0, inv.sgst_paise, None),
                    ("INPUT_IGST", 0, inv.igst_paise, None),
                ]);
                inv.taxable_paise
            } else {
                inv.total_paise
            };
            let diff = expected - cost;
            if diff > 0 {
                j.push(("PURCHASE_VARIANCE", 0, diff, None));
            } else if diff < 0 {
                j.push(("PURCHASE_VARIANCE", -diff, 0, None));
            }
        }
    }
    db::journal(
        conn,
        user,
        &inv.business_date,
        &inv.kind,
        &inv.id,
        &inv.number,
        j,
    )?;
    conn.execute(
        "UPDATE invoices SET status='POSTED',posted_at=?2 WHERE id=?1",
        params![inv.id, inv.posted_at],
    )?;
    for tender in &input.tenders {
        let kind = match inv.kind.as_str() {
            "SALE" => "RECEIPT",
            "PURCHASE" => "PAYMENT",
            "SALE_RETURN" => "REFUND_OUT",
            _ => "REFUND_IN",
        };
        payment(
            conn,
            user,
            &json!({"kind":kind,"party_id":inv.party_id,"business_date":inv.business_date,"amount_paise":tender.amount_paise,"mode":tender.mode,"reference":tender.reference,"notes":format!("Settlement for {}",inv.number),"allocations":[{"invoice_id":inv.id,"amount_paise":tender.amount_paise}]}),
            true,
        )?;
    }
    if let Some(draft) = &input.draft_id {
        conn.execute(
            "DELETE FROM drafts WHERE id=?1 AND created_by=?2",
            params![draft, user.id],
        )?;
    }
    db::audit(
        conn,
        user,
        "DOCUMENT_POSTED",
        &inv.id,
        &json!({"kind":inv.kind,"number":inv.number,"total_paise":inv.total_paise}),
    )?;
    Ok(serde_json::to_value(db::invoice(conn, &inv.id)?)?)
}

pub fn payment(conn: &Connection, user: &User, input: &Value, internal: bool) -> Result<Value> {
    let kind = input["kind"].as_str().unwrap_or("");
    let amount = input["amount_paise"].as_i64().unwrap_or(0);
    let mode = input["mode"].as_str().unwrap_or("");
    let date = input["business_date"].as_str().unwrap_or("");
    if !matches!(kind, "RECEIPT" | "PAYMENT" | "REFUND_OUT" | "REFUND_IN")
        || !matches!(mode, "CASH" | "UPI" | "CARD" | "BANK")
        || amount <= 0
        || amount > 9_000_000_000_000
    {
        return invalid("Enter a positive amount, payment type, and valid mode");
    }
    if !internal {
        user.permit(if kind == "RECEIPT" {
            "receipt"
        } else {
            "payment"
        })?;
    }
    db::financial_year(conn, date)?;
    let party = input["party_id"].as_str();
    if !internal && party.is_none() {
        return invalid("Select a customer or supplier for this payment");
    }
    if let Some(p) = party {
        let exists: i64 = conn.query_row("SELECT count(*) FROM parties WHERE id=?1", [p], |r| {
            r.get(0)
        })?;
        if exists == 0 {
            return invalid("Party not found");
        }
    }
    let allocations = input["allocations"].as_array().cloned().unwrap_or_default();
    let mut total = 0_i64;
    let mut seen = std::collections::HashSet::new();
    for a in &allocations {
        let iid = a["invoice_id"].as_str().unwrap_or("");
        let n = a["amount_paise"].as_i64().unwrap_or(0);
        if n <= 0 || !seen.insert(iid.to_string()) {
            return invalid("Payment allocations must be positive and unique");
        }
        let inv = db::invoice(conn, iid)?;
        let expected = match kind {
            "RECEIPT" => "SALE",
            "PAYMENT" => "PURCHASE",
            "REFUND_OUT" => "SALE_RETURN",
            _ => "PURCHASE_RETURN",
        };
        if inv.kind != expected || inv.party_id.as_deref() != party || n > inv.outstanding_paise {
            return invalid(
                "Payment allocation exceeds the open amount or belongs to another party/type",
            );
        }
        if date < inv.business_date.as_str() {
            return invalid("An allocated payment cannot precede its bill");
        }
        total = total
            .checked_add(n)
            .ok_or_else(|| Error::Validation("Allocation too large".into()))?;
    }
    if total > amount {
        return invalid("Allocated amounts exceed the payment");
    }
    let pid = id();
    let reference = input["reference"].as_str().unwrap_or("");
    let notes = input["notes"].as_str().unwrap_or("");
    conn.execute(
        "INSERT INTO payments VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        params![
            pid,
            kind,
            party,
            date,
            amount,
            mode,
            reference,
            notes,
            user.id,
            now()
        ],
    )?;
    for a in allocations {
        conn.execute(
            "INSERT INTO payment_allocations VALUES(?1,?2,?3,?4)",
            params![
                id(),
                pid,
                a["invoice_id"].as_str(),
                a["amount_paise"].as_i64()
            ],
        )?;
    }
    let bank = if mode == "CASH" { "CASH" } else { "BANK" };
    let control = if kind == "RECEIPT" || kind == "REFUND_OUT" {
        "AR"
    } else {
        "AP"
    };
    let incoming = kind == "RECEIPT" || kind == "REFUND_IN";
    let lines = if incoming {
        vec![(bank, amount, 0, None), (control, 0, amount, party)]
    } else {
        vec![(control, amount, 0, party), (bank, 0, amount, None)]
    };
    db::journal(conn, user, date, kind, &pid, notes, lines)?;
    db::audit(
        conn,
        user,
        "PAYMENT_RECORDED",
        &pid,
        &json!({"kind":kind,"amount_paise":amount}),
    )?;
    Ok(json!({"id":pid}))
}

pub fn apply_advance(conn: &Connection, user: &User, input: &Value) -> Result<Value> {
    let payment_id = input["payment_id"].as_str().unwrap_or("");
    let payment=db::rows(conn,"SELECT p.*,coalesce((SELECT sum(amount_paise) FROM payment_allocations WHERE payment_id=p.id),0) allocated_paise FROM payments p WHERE id=?1",[payment_id])?.into_iter().next().ok_or_else(||Error::Validation("Payment not found".into()))?;
    let kind = payment["kind"].as_str().unwrap_or("");
    user.permit(if kind == "RECEIPT" {
        "receipt"
    } else {
        "payment"
    })?;
    let expected = match kind {
        "RECEIPT" => "SALE",
        "PAYMENT" => "PURCHASE",
        "REFUND_OUT" => "SALE_RETURN",
        _ => "PURCHASE_RETURN",
    };
    let available = payment["amount_paise"].as_i64().unwrap_or(0)
        - payment["allocated_paise"].as_i64().unwrap_or(0);
    let allocations = input["allocations"]
        .as_array()
        .ok_or_else(|| Error::Validation("Select at least one bill to settle".into()))?;
    if allocations.is_empty() {
        return invalid("Select at least one bill to settle");
    }
    let mut sum = 0_i128;
    let mut seen = std::collections::HashSet::new();
    for a in allocations {
        let iid = a["invoice_id"].as_str().unwrap_or("");
        let amount = a["amount_paise"].as_i64().unwrap_or(0);
        if amount <= 0 || !seen.insert(iid) {
            return invalid("Allocation amounts must be positive and unique");
        }
        let inv = db::invoice(conn, iid)?;
        if inv.kind != expected
            || inv.party_id.as_deref() != payment["party_id"].as_str()
            || amount > inv.outstanding_paise
        {
            return invalid(
                "Allocation exceeds the open bill amount or belongs to another party/type",
            );
        }
        sum += amount as i128;
    }
    if sum > available as i128 {
        return invalid("Allocations exceed the unused advance");
    }
    for a in allocations {
        conn.execute(
            "INSERT INTO payment_allocations VALUES(?1,?2,?3,?4)",
            params![
                id(),
                payment_id,
                a["invoice_id"].as_str(),
                a["amount_paise"].as_i64()
            ],
        )?;
    }
    db::audit(
        conn,
        user,
        "ADVANCE_ALLOCATED",
        payment_id,
        &json!({"allocations":allocations}),
    )?;
    Ok(json!({"allocated_paise":sum as i64,"remaining_paise":available-sum as i64}))
}
