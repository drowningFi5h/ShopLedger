use serde_json::{Value, json};
use shopledger_core::Engine;
use std::io::Read;
use tiny_http::{Header, Response, Server};

fn main() {
    let root = std::env::var("SHOPLEDGER_DATA")
        .expect("Set SHOPLEDGER_DATA to an isolated local data directory");
    let engine = Engine::open(root).expect("Open shop database");
    let auto = engine.clone();
    std::thread::spawn(move || {
        loop {
            if let Err(error) = auto.automatic_backup() {
                eprintln!("Automatic backup: {error}");
            }
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
    });
    let server = Server::http("127.0.0.1:4319").expect("Bind local development server");
    println!("ShopLedger engine listening on http://127.0.0.1:4319 (loopback only)");
    for mut request in server.incoming_requests() {
        let engine = engine.clone();
        std::thread::spawn(move || {
            let response = (|| -> Result<Value, String> {
                if request.method().as_str() != "POST" || request.url() != "/api/command" {
                    return Err("Use POST /api/command".into());
                }
                if request
                    .headers()
                    .iter()
                    .any(|h| h.field.equiv("Sec-Fetch-Site") && h.value.as_str() == "cross-site")
                {
                    return Err("Cross-site requests are not allowed".into());
                }
                let origin = request
                    .headers()
                    .iter()
                    .find(|h| h.field.equiv("Origin"))
                    .map(|h| h.value.as_str());
                if origin
                    .is_some_and(|o| o != "http://127.0.0.1:5173" && o != "http://localhost:5173")
                {
                    return Err("Origin is not allowed".into());
                }
                let content = request
                    .headers()
                    .iter()
                    .find(|h| h.field.equiv("Content-Type"))
                    .map(|h| h.value.as_str())
                    .unwrap_or("");
                if !content.starts_with("application/json") {
                    return Err("JSON content type is required".into());
                }
                let mut body = String::new();
                request
                    .as_reader()
                    .take(360 * 1024 * 1024)
                    .read_to_string(&mut body)
                    .map_err(|e| e.to_string())?;
                let input: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
                let command = input["command"].as_str().unwrap_or("");
                if command == "file_save" {
                    return Err("Native file saving is available only in the desktop app".into());
                }
                engine
                    .execute(
                        command,
                        input["payload"].clone(),
                        input["token"].as_str().unwrap_or(""),
                    )
                    .map_err(|e| e.to_string())
            })();
            let output = match response {
                Ok(v) => json!({"ok":true,"data":v}),
                Err(e) => json!({"ok":false,"error":e}),
            };
            let response = Response::from_string(output.to_string())
                .with_header(Header::from_bytes("Content-Type", "application/json").unwrap())
                .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap());
            let _ = request.respond(response);
        });
    }
}
