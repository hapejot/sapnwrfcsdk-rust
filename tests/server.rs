//! Server-Test gegen das SAP-Gateway. Braucht einen ABAP-Aufrufer (siehe unten) und wird daher
//! nur manuell ausgeführt:
//!
//!     set RFC_PROGRAM_ID=ZRFC_TEST_SERVER
//!     set GWHOST=<gateway-host>
//!     set GWSERV=sapgw<sysnr>
//!     set RFC_WAIT_SECS=120
//!     cargo test --test server -- --ignored --nocapture
//!
//! Im Backend (H20) braucht es:
//! - Funktionsbaustein ZRFC_SERVER_ECHO mit Importparameter IV_TEXT (CHAR 10) und
//!   Exportparameter EV_TEXT (CHAR 10). Der Code ist egal, der Baustein wird nur für den
//!   Aufrufer deklariert.
//! - Einen RFC-Destination vom Typ T (SM59), deren Programm-ID dem RFC_PROGRAM_ID entspricht,
//!   und einen Report, der `CALL FUNCTION 'ZRFC_SERVER_ECHO' DESTINATION '<dest>'` ausführt.

use std::time::{Duration, Instant};

use librfc_rust::{CallError, Direction, ParamSpec, Server, ServerFunction, RfcType};

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("Umgebungsvariable {name} fehlt"))
}

#[test]
#[ignore = "benötigt SAP-Gateway (RFC_PROGRAM_ID, GWHOST, GWSERV) und ABAP-Aufrufer"]
fn server_echoes_one_call() {
    let program_id = env("RFC_PROGRAM_ID");
    let gwhost = env("GWHOST");
    let gwserv = env("GWSERV");
    let wait = Duration::from_secs(
        std::env::var("RFC_WAIT_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(120),
    );

    let mut server = Server::register(&[
        ("program_id", program_id.as_str()),
        ("gwhost", gwhost.as_str()),
        ("gwserv", gwserv.as_str()),
    ])
    .expect("Anmeldung am Gateway fehlgeschlagen");

    let mut desc = ServerFunction::new("ZRFC_SERVER_ECHO").unwrap();
    desc.parameter(ParamSpec {
        name: "IV_TEXT".into(),
        direction: Direction::Import,
        typ: RfcType::Char,
        nuc_length: 10,
        uc_length: 20,
        decimals: 0,
        optional: false,
    })
    .unwrap()
    .parameter(ParamSpec {
        name: "EV_TEXT".into(),
        direction: Direction::Export,
        typ: RfcType::Char,
        nuc_length: 10,
        uc_length: 20,
        decimals: 0,
        optional: false,
    })
    .unwrap()
    .exception("EMPTY_TEXT")
    .unwrap();

    server
        .install(desc, |call| {
            let text = call.get("IV_TEXT")?;
            println!("Aufruf empfangen: {text}");
            if text.to_string().trim().is_empty() {
                return Err(CallError::Exception("EMPTY_TEXT".to_string()));
            }
            call.set("EV_TEXT", text)?;
            Ok(())
        })
        .unwrap();

    println!("Warte bis zu {:?} auf einen Aufruf von {program_id} ...", wait);
    let start = Instant::now();
    while start.elapsed() < wait {
        if server.listen(1).unwrap() == librfc_rust::server::Listened::Handled {
            return;
        }
    }
    panic!("Kein Aufruf innerhalb von {:?}", wait);
}
