//! Small deterministic PDF renderer with an embedded OFL TrueType font.
//! Documents use Unicode glyph IDs and ToUnicode mappings, never platform fonts.
use crate::model::*;
use std::collections::BTreeMap;

const FONT: &[u8] = include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf");
pub fn invoice(inv: &Invoice, thermal: bool) -> Result<Vec<u8>> {
    let width = if thermal { 227.0 } else { 595.0 };
    let height = if thermal { 900.0 } else { 842.0 };
    let columns = if thermal { 31 } else { 84 };
    let mut text = Vec::<(String, f32)>::new();
    let heading = match inv.kind.as_str() {
        "SALE_RETURN" => "Sales return / Credit note",
        "PURCHASE_RETURN" => "Purchase return / Debit note",
        "PURCHASE" => "Purchase record",
        _ => {
            if inv.company.tax_regime == "REGULAR" {
                "Tax invoice"
            } else if inv.company.tax_regime == "COMPOSITION" {
                "Bill of supply"
            } else {
                "Sale bill"
            }
        }
    };
    text.push((inv.company.name.clone(), 16.0));
    for s in [&inv.company.address, &inv.company.phone] {
        wrap(&mut text, s, columns, 9.0);
    }
    if let Some(gstin) = &inv.company.gstin {
        text.push((format!("GSTIN: {gstin}"), 9.0));
    }
    text.push((heading.into(), 13.0));
    text.push((format!("{}  |  {}", inv.number, inv.business_date), 10.0));
    if inv.company.tax_regime == "COMPOSITION" {
        wrap(
            &mut text,
            "Composition taxable person, not eligible to collect tax on supplies",
            columns,
            8.0,
        );
    }
    wrap(
        &mut text,
        &format!(
            "Party: {}",
            inv.party["name"].as_str().unwrap_or("Walk-in customer")
        ),
        columns,
        10.0,
    );
    for key in ["gstin", "address"] {
        if let Some(s) = inv.party[key].as_str().filter(|s| !s.is_empty()) {
            wrap(
                &mut text,
                &format!("{}: {s}", key.to_uppercase()),
                columns,
                9.0,
            );
        }
    }
    text.push((format!("Place of supply: {}", inv.place_of_supply), 9.0));
    if !inv.supplier_number.is_empty() {
        wrap(
            &mut text,
            &format!("Supplier bill: {}", inv.supplier_number),
            columns,
            9.0,
        );
    }
    text.push(("─".repeat(columns), 8.0));
    for (i, l) in inv.lines.iter().enumerate() {
        wrap(
            &mut text,
            &format!("{}. {} [{}]", i + 1, l.description, l.sku),
            columns,
            10.0,
        );
        wrap(
            &mut text,
            &format!(
                "{} {} × INR {}  =  INR {}",
                quantity(l.qty),
                l.unit,
                money(l.unit_price_paise),
                money(l.total_paise)
            ),
            columns,
            9.0,
        );
        wrap(
            &mut text,
            &format!(
                "HSN {} | GST {}% | taxable {} | tax {}",
                l.hsn,
                l.gst_bps as f64 / 100.0,
                money(l.taxable_paise),
                money(l.cgst_paise + l.sgst_paise + l.igst_paise)
            ),
            columns,
            8.0,
        );
    }
    text.push(("─".repeat(columns), 8.0));
    for (label, n) in [
        ("Discount", inv.discount_paise),
        ("Taxable value", inv.taxable_paise),
        ("CGST", inv.cgst_paise),
        ("SGST", inv.sgst_paise),
        ("IGST", inv.igst_paise),
    ] {
        text.push((format!("{label}: INR {}", money(n)), 10.0));
    }
    text.push((format!("Total: INR {}", money(inv.total_paise)), 14.0));
    text.push((
        format!("Paid at export: INR {}", money(inv.allocated_paise)),
        9.0,
    ));
    text.push((
        format!(
            "Outstanding at export: INR {}",
            money(inv.outstanding_paise)
        ),
        9.0,
    ));
    if !inv.notes.is_empty() {
        wrap(&mut text, &format!("Notes: {}", inv.notes), columns, 9.0);
    }
    text.push(("Amounts in INR. Issued using ShopLedger.".into(), 8.0));
    render(&text, width, height)
}
fn money(n: i64) -> String {
    format!("{}.{:02}", n / 100, n.abs() % 100)
}
fn quantity(n: i64) -> String {
    format!("{:.4}", n as f64 / 10000.0)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .into()
}
fn wrap(lines: &mut Vec<(String, f32)>, value: &str, columns: usize, size: f32) {
    for original in value.lines() {
        let mut line = String::new();
        for word in original.split_whitespace() {
            if line.chars().count() + word.chars().count() + 1 > columns && !line.is_empty() {
                lines.push((line.clone(), size));
                line.clear();
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        if !line.is_empty() {
            lines.push((line, size));
        }
    }
}
fn stream(dictionary: &str, data: &[u8]) -> Vec<u8> {
    let mut v = format!("<< {dictionary} /Length {} >>\nstream\n", data.len()).into_bytes();
    v.extend(data);
    v.extend(b"\nendstream");
    v
}
fn render(lines: &[(String, f32)], width: f32, height: f32) -> Result<Vec<u8>> {
    let font = ttf_parser::Face::parse(FONT, 0)
        .map_err(|_| Error::Validation("Embedded invoice font is invalid".into()))?;
    let mut mapping = BTreeMap::<u16, char>::new();
    let mut remapper = subsetter::GlyphRemapper::new();
    let mut pages = Vec::<Vec<u8>>::new();
    let mut commands = String::new();
    let mut y = height - 38.0;
    for (line, size) in lines {
        if y < 45.0 {
            pages.push(commands.into_bytes());
            commands = String::new();
            y = height - 38.0;
        }
        if !line.is_empty() && line.chars().all(|c| c == '─') {
            commands.push_str(&format!(
                "q 0.75 G 0.6 w 24 {y} m {} {y} l S Q\n",
                width - 24.0
            ));
            y -= size + 7.0;
            continue;
        }
        let mut encoded = String::new();
        for ch in line.chars() {
            let glyph = font
                .glyph_index(ch)
                .unwrap_or_else(|| font.glyph_index('?').unwrap());
            let code = remapper.remap(glyph.0);
            mapping.insert(code, ch);
            encoded.push_str(&format!("{code:04X}"));
        }
        commands.push_str(&format!(
            "BT /F1 {size} Tf 1 0 0 1 24 {y} Tm <{encoded}> Tj ET\n"
        ));
        y -= size + 7.0;
    }
    pages.push(commands.into_bytes());
    let mut cmap="/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def /CMapName /ShopLedgerUnicode def /CMapType 2 def 1 begincodespacerange <0000> <FFFF> endcodespacerange\n".to_string();
    let mappings: Vec<_> = mapping.into_iter().collect();
    for chunk in mappings.chunks(90) {
        cmap.push_str(&format!("{} beginbfchar\n", chunk.len()));
        for (glyph, ch) in chunk {
            let utf16 = ch
                .to_string()
                .encode_utf16()
                .map(|c| format!("{c:04X}"))
                .collect::<String>();
            cmap.push_str(&format!("<{glyph:04X}> <{utf16}>\n"));
        }
        cmap.push_str("endbfchar\n");
    }
    cmap.push_str("endcmap CMapName currentdict /CMap defineresource pop end end");
    let scale = 1000.0 / font.units_per_em() as f32;
    let mut widths = String::new();
    for (i, old) in remapper.remapped_gids().enumerate() {
        if let Some(advance) = font.glyph_hor_advance(ttf_parser::GlyphId(old)) {
            widths.push_str(&format!(
                "{i} [{}] ",
                (advance as f32 * scale).round() as i32
            ));
        }
    }
    let subset = subsetter::subset(FONT, 0, &remapper)
        .map_err(|_| Error::Validation("Could not embed the invoice font".into()))?;
    let mut objects=vec![b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),Vec::new(),b"<< /Type /Font /Subtype /Type0 /BaseFont /SLDGRT+NotoSans /Encoding /Identity-H /DescendantFonts [4 0 R] /ToUnicode 7 0 R >>".to_vec(),format!("<< /Type /Font /Subtype /CIDFontType2 /BaseFont /SLDGRT+NotoSans /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor 5 0 R /CIDToGIDMap /Identity /DW 600 /W [{widths}] >>").into_bytes(),b"<< /Type /FontDescriptor /FontName /SLDGRT+NotoSans /Flags 32 /FontBBox [-700 -400 2800 1300] /ItalicAngle 0 /Ascent 1069 /Descent -293 /CapHeight 714 /StemV 80 /FontFile2 6 0 R >>".to_vec(),stream(&format!("/Length1 {}",subset.len()),&subset),stream("",cmap.as_bytes())];
    let mut kids = Vec::new();
    for content in pages {
        let page_id = objects.len() + 1;
        let content_id = page_id + 1;
        kids.push(format!("{page_id} 0 R"));
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>").into_bytes());
        objects.push(stream("", &content));
    }
    objects[1] = format!(
        "<< /Type /Pages /Count {} /Kids [{}] >>",
        kids.len(),
        kids.join(" ")
    )
    .into_bytes();
    let mut output = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = vec![0];
    for (i, object) in objects.iter().enumerate() {
        offsets.push(output.len());
        output.extend(format!("{} 0 obj\n", i + 1).as_bytes());
        output.extend(object);
        output.extend(b"\nendobj\n");
    }
    let start = output.len();
    output.extend(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len()).as_bytes());
    for offset in offsets.iter().skip(1) {
        output.extend(format!("{offset:010} 00000 n \n").as_bytes());
    }
    output.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF",
            offsets.len()
        )
        .as_bytes(),
    );
    Ok(output)
}
