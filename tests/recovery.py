"""Run after e2e.py, only against its isolated test shop."""
from datetime import date
import json
import time
from playwright.sync_api import sync_playwright, expect
import e2e

def main():
    e2e.TOKEN=e2e.api('login',{'username':e2e.USERNAME,'password':e2e.PASSWORD})['token']
    with sync_playwright() as p:
        browser=p.chromium.launch(channel='msedge',headless=True)
        page=browser.new_page(viewport={'width':1440,'height':1000})
        page.goto('http://127.0.0.1:5173',wait_until='networkidle')
        def login():
            page.locator('[name="username"]').fill(e2e.USERNAME)
            page.locator('[name="password"]').fill(e2e.PASSWORD)
            page.get_by_role('button',name='Sign in',exact=True).click()
            expect(page.get_by_role('heading',name='Business overview')).to_be_visible()
        login()
        for reopen in [False,True]:
            stamp=str(time.time_ns())
            product=e2e.write('create_product',{'sku':'RECOVERY-'+stamp,'name':'Recovery bolt '+stamp[-5:],'base_unit':'PCS','retail_paise':11800,'gst_bps':1800,'opening_qty':10000,'opening_value_paise':10000,'business_date':date.today().isoformat()})
            customer=e2e.write('create_party',{'name':'Recovery customer '+stamp,'kind':'CUSTOMER','state_code':'27'})
            page.get_by_role('button',name='Billing counter',exact=True).click()
            # Refresh the mounted counter's party data after the API fixture is added.
            page.get_by_role('button',name='Overview',exact=True).click()
            page.get_by_role('button',name='Billing counter',exact=True).click()
            page.get_by_label('Customer',exact=True).select_option(customer['id'])
            page.get_by_label('Search catalogue').fill('RECOVERY-'+stamp)
            page.get_by_role('button',name='Recovery bolt '+stamp[-5:],exact=False).click()
            expect(page.get_by_role('button',name='Complete bill',exact=False)).to_be_enabled()
            state={'block_status':reopen,'posted':None}
            def intercept(route):
                body=route.request.post_data_json
                if body.get('command')=='post_invoice' and state['posted'] is None:
                    response=route.fetch().json()
                    assert response['ok'],response
                    state['posted']=response['data']
                    route.abort('failed')
                elif body.get('command')=='request_status' and state['block_status']:
                    route.abort('failed')
                else:
                    route.continue_()
            page.route('**/api/command',intercept)
            page.get_by_role('button',name='Complete bill',exact=False).click()
            if reopen:
                expect(page.get_by_role('alert').first).to_be_visible(timeout=10000)
                state['block_status']=False
                page.reload(wait_until='networkidle')
                login()
                page.get_by_role('button',name='Billing counter',exact=True).click()
            expect(page.get_by_role('heading',name='is saved',exact=False)).to_be_visible(timeout=10000)
            records=e2e.api('invoices',{'kind':'SALE','party_id':customer['id']})
            assert records['total']==1,records
            assert records['rows'][0]['id']==state['posted']['id']
            assert e2e.api('product',{'id':product['id']})['stock_qty']==0
            page.get_by_role('button',name='Next bill',exact=True).click()
            page.unroute('**/api/command',intercept)
        assert e2e.api('integrity')['ok']
        browser.close()
    (e2e.RESULTS/'recovery-result.json').write_text(json.dumps({'passed':True,'cases':['lost confirmation after committed last-item sale','page reload and reauthentication with committed pending cart'],'duplicates':0},indent=2))
    print('PASS: lost confirmation and page-reload recovery; no duplicate sales')

if __name__=='__main__':main()
