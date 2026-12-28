//! Serves the screens to a normal browser for automated tests. Sample data in a throwaway folder, this computer only. Never shipped.
use mortgage_app::{invoke, App};
use serde_json::{json, Value};
use tiny_http::{Header, Response, Server};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::args().nth(1).unwrap_or("4870".into());
    let ui = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ui/");
    let dir = tempfile::tempdir()?;
    let mut app = App::new(dir.path());
    if std::env::args().nth(2).as_deref() != Some("fresh") {
        let r = invoke(&mut app, "create", json!({ "passphrase": "sample passphrase", "start": "sample" }));
        assert_eq!(r["ok"], true, "{}", r["error"]);
    }
    let server = Server::http(format!("127.0.0.1:{port}")).map_err(|e| e.to_string())?;
    println!("http://127.0.0.1:{port}");
    for mut rq in server.incoming_requests() {
        let path = rq.url().split('?').next().unwrap_or("/").to_string();
        let (body, kind) = if path == "/invoke" {
            let mut s = String::new();
            rq.as_reader().read_to_string(&mut s)?;
            let v: Value = serde_json::from_str(&s).unwrap_or_default();
            (invoke(&mut app, v["op"].as_str().unwrap_or_default(), v["args"].clone()).to_string().into_bytes(), "application/json")
        } else {
            let name = if path == "/" { "index.html" } else { path.trim_start_matches('/') };
            let kind = match name.rsplit('.').next() {
                Some("html") => "text/html; charset=utf-8",
                Some("js") => "text/javascript; charset=utf-8",
                Some("css") => "text/css; charset=utf-8",
                _ => "application/octet-stream",
            };
            let ok = !name.contains("..") && !name.contains('/');
            (if ok { std::fs::read(format!("{ui}{name}")).unwrap_or_default() } else { vec![] }, kind)
        };
        let h = Header::from_bytes("content-type", kind).map_err(|_| "header")?;
        let _ = rq.respond(Response::from_data(body).with_header(h));
    }
    Ok(())
}
