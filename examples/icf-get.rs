//! Smoke-Test für den generischen ICF-über-RFC-Dispatcher `RFC_HTTP_DISPATCH_REQUEST`.
//!
//! Anders als `SADT_REST_RFC_ENDPOINT` (nur ADT) löst dieser Baustein über
//! `HTTP_GET_HANDLER_LIST` jeden registrierten SICF-Knoten auf und führt ihn aus.
//! Rückgabe `DOCUMENT_OUT` ist die ROHE HTTP-Antwort (Statuszeile + Header + Body)
//! als xstring; die Lib liefert gültiges UTF-8 als Text, sonst hex.
//!
//! Aufruf:
//!   cargo run --example icf-get                       # GET /sap/public/ping
//!   cargo run --example icf-get -- /sap/public/info   # beliebiger ICF-Pfad

use env_logger::Env;
use librfc_rust::connection::Connection;
use log::info;
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    env_logger::Builder::from_env(Env::default().default_filter_or("info"))
        .format_timestamp(None)
        .init();

    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/sap/public/ping".to_string());

    let dest = std::env::var("RFC_DEST").unwrap_or_else(|_| "dev".to_string());
    info!("RFC connect (destination {dest:?})");
    let c = Connection::new().destination(&dest).connect()?;
    assert!(c.is_connected());

    info!("calling RFC_HTTP_DISPATCH_REQUEST for path {path:?}");
    let f = c.function("RFC_HTTP_DISPATCH_REQUEST")?;
    // PATH ist ein RFC-STRING -> typkorrekt über set_parameters setzen.
    // CONTENT_TYPE / HEADER_FIELDS / DOCUMENT_IN sind optional und entfallen beim GET.
    f.set_parameters(&json!({ "PATH": path }))?;
    f.execute()?;

    let out = f.get("DOCUMENT_OUT")?;
    println!("----- DOCUMENT_OUT -----");
    println!("{out}");
    println!("------------------------");
    Ok(())
}
