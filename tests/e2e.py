"""Exercise the running local app against an isolated SHOPLEDGER_DATA directory.

Install: pip install playwright openpyxl pypdf
Run npm run dev first; this script uses headless Edge, or Chromium if installed.
Never point this at a real shop: it deliberately creates trading records.
"""
import base64
import io
import json
import os
from pathlib import Path
import time
import urllib.request
import zipfile

import openpyxl
from pypdf import PdfReader, PdfWriter
from playwright.sync_api import sync_playwright, expect

ROOT = Path(__file__).resolve().parents[1]
RESULTS = Path(os.environ.get("SHOPLEDGER_TEST_RESULTS", ROOT / "test-results"))
RESULTS.mkdir(parents=True, exist_ok=True)
SHOTS = ROOT / "screenshots"
SHOTS.mkdir(exist_ok=True)
USERNAME = "pilot-test-owner"
PASSWORD = "PilotTestPassword123"
RUN = str(int(time.time()))
SKU = "BOLT-" + RUN
TOKEN = ""


def api(command, payload=None):
    req = urllib.request.Request(
        "http://127.0.0.1:4319/api/command",
        data=json.dumps({"command": command, "payload": payload or {}, "token": TOKEN}).encode(),
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=60) as r:
        result = json.load(r)
    if not result["ok"]:
        raise AssertionError(result["error"])
    return result["data"]


def write(command, payload):
    payload["key"] = f"e2e-{RUN}-{time.time_ns()}"
    return api(command, payload)


def main():
    global TOKEN
    configured = api("bootstrap")["configured"]
    errors = []
    with sync_playwright() as p:
        browser = p.chromium.launch(channel="msedge", headless=True)
        page = browser.new_page(viewport={"width": 1440, "height": 1000}, accept_downloads=True)
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.goto("http://127.0.0.1:5173", wait_until="networkidle", timeout=60000)
        if not configured:
            page.locator('[name="shop_name"]').fill("Demo Hardware & Supply")
            page.locator('[name="state_code"]').fill("27")
            page.locator('[name="gstin"]').fill("27ABCDE1234F1Z5")
            page.locator('[name="address"]').fill("12 Market Road, Pune, Maharashtra")
            page.locator('[name="name"]').fill("Pilot Owner")
        page.locator('[name="username"]').fill(USERNAME)
        page.locator('[name="password"]').fill(PASSWORD)
        page.get_by_role("button", name="Sign in" if configured else "Create workspace", exact=True).click()
        expect(page.get_by_role("heading", name="Business overview")).to_be_visible(timeout=15000)
        TOKEN = api("login", {"username": USERNAME, "password": PASSWORD})["token"]
        page.get_by_role("button", name="Stock & products", exact=True).click()
        page.get_by_role("button", name="Add product", exact=True).click()
        dialog = page.get_by_role("dialog")
        dialog.locator('[name="name"]').fill("Steel bolt M8 " + RUN[-4:])
        dialog.locator('[name="sku"]').fill(SKU)
        dialog.locator('[name="category"]').fill("Fasteners")
        dialog.locator('[name="hsn"]').fill("7318")
        dialog.locator('[name="retail"]').fill("118")
        dialog.locator('[name="wholesale"]').fill("112.10")
        dialog.locator('[name="secondary_unit"]').fill("BOX")
        dialog.locator('[name="factor"]').fill("12")
        dialog.locator('[name="opening_qty"]').fill("50")
        dialog.locator('[name="opening_value"]').fill("5000")
        dialog.get_by_role("button", name="Save product & opening stock").click()
        expect(dialog).not_to_be_visible(timeout=10000)
        expect(page.get_by_text(SKU, exact=True)).to_be_visible()
        product = api("products", {"query": SKU})["rows"][0]

        page.get_by_role("button", name="Customers & suppliers", exact=True).click()
        page.get_by_role("button", name="Add party", exact=True).click()
        dialog = page.get_by_role("dialog")
        dialog.locator('[name="name"]').fill("Apex Tools " + RUN)
        dialog.locator('[name="kind"]').select_option("SUPPLIER")
        dialog.get_by_label("Tax registration").select_option("REGULAR")
        dialog.locator('[name="gstin"]').fill("27ABCDE1234F1Z5")
        dialog.get_by_role("button", name="Save party", exact=True).click()
        expect(dialog).not_to_be_visible()
        supplier = next(row for row in api("parties") if row["name"] == "Apex Tools " + RUN)
        customer = write("create_party", {"name": "Metro Contractors " + RUN, "kind": "CUSTOMER", "state_code": "27"})

        page.get_by_role("button", name="Purchases", exact=True).click()
        page.get_by_role("button", name="Record purchase", exact=True).click()
        page.get_by_label("Supplier", exact=True).select_option(supplier["id"])
        page.get_by_label("Supplier bill number").fill("APEX-" + RUN)
        page.get_by_role("checkbox", name="Record input GST separately, pending CA review").check()
        page.get_by_label("Search catalogue").fill(SKU)
        page.get_by_role("button", name="Steel bolt M8 " + RUN[-4:], exact=False).click()
        page.get_by_label("Price for Steel bolt M8 " + RUN[-4:]).fill("100")
        page.get_by_label("Price for Steel bolt M8 " + RUN[-4:]).press("Tab")
        page.get_by_role("checkbox", name="Price includes tax", exact=True).uncheck()
        expect(page.get_by_role("button", name="Post purchase", exact=False)).to_be_enabled(timeout=10000)
        page.get_by_role("button", name="Post purchase", exact=False).click()
        expect(page.get_by_role("heading", name="is saved", exact=False)).to_be_visible(timeout=10000)
        page.get_by_role("button", name="View bill, print & attach files").click()
        expect(page.get_by_role("heading", name="Original supporting documents")).to_be_visible()
        writer = PdfWriter()
        writer.add_blank_page(width=595, height=842)
        fixture = io.BytesIO()
        writer.write(fixture)
        page.get_by_role("dialog").locator('input[type="file"]').set_input_files({"name": "apex-original.pdf", "mimeType": "application/pdf", "buffer": fixture.getvalue()})
        expect(page.get_by_role("button", name="apex-original.pdf", exact=False)).to_be_visible(timeout=10000)
        page.get_by_role("button", name="Close dialog").click()

        # Record a partly paid credit sale at the actual counter.
        page.get_by_role("button", name="Billing counter", exact=True).click()
        page.get_by_label("Customer", exact=True).select_option(customer["id"])
        page.get_by_label("Search catalogue").fill(SKU)
        page.get_by_role("button", name="Steel bolt M8 " + RUN[-4:], exact=False).click()
        page.get_by_label("Quantity for Steel bolt M8 " + RUN[-4:]).fill("2")
        page.get_by_label("Quantity for Steel bolt M8 " + RUN[-4:]).press("Tab")
        page.get_by_label("Paid now ₹").fill("100")
        expect(page.get_by_role("button", name="Complete bill", exact=False)).to_be_enabled(timeout=10000)
        page.screenshot(path=str(SHOTS / "billing.png"), full_page=True)
        page.get_by_role("button", name="Complete bill", exact=False).click()
        expect(page.get_by_role("heading", name="is saved", exact=False)).to_be_visible(timeout=10000)
        page.get_by_role("button", name="View bill, print & attach files").click()
        with page.expect_download() as event:
            page.get_by_role("button", name="Save PDF", exact=True).click()
        pdf_path = RESULTS / "sale.pdf"
        event.value.save_as(str(pdf_path))
        pdf = PdfReader(pdf_path)
        text = "\n".join(p.extract_text() for p in pdf.pages)
        assert "Demo Hardware & Supply" in text and SKU in text, text
        page.get_by_role("button", name="Close dialog").click()
        sale = next(i for i in api("invoices", {"kind": "SALE", "party_id": customer["id"]})["rows"])
        assert sale["total_paise"] == 23600 and sale["allocated_paise"] == 10000, sale
        stock = api("product", {"id": product["id"]})
        assert stock["stock_qty"] == 490000, stock

        # Return one item against its original bill, keeping the credit on account.
        page.get_by_role("button", name="Sales register", exact=True).click()
        page.get_by_text(sale["number"],exact=True).click()
        page.get_by_role("button",name="Create return",exact=True).click()
        page.get_by_label("Quantity for Steel bolt M8 " + RUN[-4:]).fill("1")
        page.get_by_label("Quantity for Steel bolt M8 " + RUN[-4:]).press("Tab")
        page.get_by_label("Refund method",exact=True).select_option("CREDIT")
        page.get_by_label("Bill notes").fill("Customer returned one unused item")
        expect(page.get_by_role("button",name="Post return",exact=False)).to_be_enabled(timeout=10000)
        page.get_by_role("button",name="Post return",exact=False).click()
        expect(page.get_by_role("heading",name="is saved",exact=False)).to_be_visible(timeout=10000)
        page.get_by_role("button",name="Next bill",exact=True).click()
        assert api("product",{"id":product["id"]})["stock_qty"]==500000
        assert api("invoice",{"id":sale["id"]})["outstanding_paise"]==1800

        page.get_by_role("button", name="Reports & exports", exact=True).click()
        page.get_by_role("button", name="Export sales", exact=True).click()
        expect(page.get_by_text("Export ready", exact=True)).to_be_visible(timeout=20000)
        with page.expect_download() as event:
            page.get_by_role("button", name="Download file", exact=True).click()
        excel_path = RESULTS / "sales.xlsx"
        event.value.save_as(str(excel_path))
        book = openpyxl.load_workbook(excel_path)
        assert {"Export Details", "Invoice Register", "Item Sales", "Daily Summary", "Product Summary"} <= set(book.sheetnames)
        matches = [row for row in book["Item Sales"].iter_rows(min_row=2) if row[5].value == SKU]
        assert len(matches) == 2
        assert sorted(row[20].value for row in matches)==[-118,236]
        assert matches[0][5].data_type == "s" and matches[0][20].data_type == "n"
        assert matches[0][3].is_date
        page.get_by_role("button", name="Prepare CA package", exact=False).click()
        expect(page.get_by_text("Export ready", exact=True)).to_be_visible(timeout=20000)
        with page.expect_download() as event:
            page.get_by_role("button", name="Download file", exact=True).click()
        ca_path = RESULTS / "ca-records.zip"
        event.value.save_as(str(ca_path))
        with zipfile.ZipFile(ca_path) as z:
            manifest = json.loads(z.read("manifest.json"))
            assert manifest["document_count"] >= 2
            assert any(name.startswith("attachments/") for name in z.namelist())
            assert any(name.startswith("bills/") for name in z.namelist())
            assert {"payments.csv", "expenses.csv", "journal.csv", "registers.xlsx"} <= set(z.namelist())
        if page.get_by_role("button",name="Dismiss notification").is_visible():
            page.get_by_role("button",name="Dismiss notification").click()
        page.screenshot(path=str(SHOTS / "reports.png"),full_page=True)

        page.get_by_role("button", name="Shop settings", exact=True).click()
        page.get_by_role("button", name="Checks & period lock", exact=True).click()
        page.get_by_role("button", name="Verify records", exact=True).click()
        expect(page.get_by_text("Checks passed", exact=True)).to_be_visible(timeout=10000)
        assert api("integrity")["ok"]
        page.get_by_role("button", name="Overview", exact=True).click()
        expect(page.get_by_role('heading',name='Business overview')).to_be_visible()
        expect(page.locator('.day-main strong')).not_to_have_text('₹0.00')
        page.screenshot(path=str(SHOTS / "overview.png"), full_page=True)
        page.set_viewport_size({"width": 390, "height": 844})
        page.get_by_role("button", name="Billing counter", exact=True).click()
        expect(page.locator('.product-row').first).to_be_visible()
        if page.get_by_role("button",name="Dismiss notification").is_visible():
            page.get_by_role("button",name="Dismiss notification").click()
        page.screenshot(path=str(SHOTS / "billing-mobile.png"), full_page=True)
        assert page.evaluate("document.documentElement.scrollWidth <= window.innerWidth"), "Horizontal overflow at 390px"
        assert not errors, errors
        browser.close()
    (RESULTS / "e2e-result.json").write_text(json.dumps({"passed": True, "ui_errors": errors, "checks": ["onboarding", "product and opening stock", "supplier", "purchase and attachment", "partial credit sale", "PDF", "Excel types and amounts", "CA archive", "integrity", "mobile layout"]}, indent=2))
    print("PASS: complete browser trading and export workflow; PDF, XLSX, CA ZIP, and mobile layout verified")


if __name__ == "__main__":
    main()
