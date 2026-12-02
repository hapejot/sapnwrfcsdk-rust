//! BCD-Roundtrip gegen SAP: Der Rust-Client schreibt einen Dezimalwert in ein CURR-Feld
//! (BCD), der ABAP-Baustein ZRFC_BCD_ECHO gibt den Wert zurück, wie SAP ihn gelesen hat.
//!
//! Ausführen (Baustein in H20 angelegt; Destination über SAP_DEST, Standard `sap`):
//!     SAP_DEST=dev cargo test --test bcd -- --ignored --nocapture

use librfc_rust::{connection::Connection, value::Value};

const CASES: &[&str] = &[
    "0.00",
    "1.00",
    "-1.00",
    "12345.67",
    "-0.50",
    "99999999999.99",
    "-99999999999.99",
];

fn text_of(value: Value) -> String {
    match value {
        Value::String(s) => String::from(&s),
        other => panic!("erwartet Text, erhalten: {}", other.kind()),
    }
}

#[test]
#[ignore = "benötigt SAP-Destination (SAP_DEST) und den Baustein ZRFC_BCD_ECHO"]
fn bcd_roundtrip_matches_sap() {
    let dest = std::env::var("SAP_DEST").unwrap_or_else(|_| "sap".to_string());
    let c = Connection::new().destination(&dest).connect().unwrap();

    for case in CASES {
        let f = c.function("ZRFC_BCD_ECHO").unwrap();
        f.set("IV_BCD", *case).unwrap();
        f.execute().unwrap();

        let sap_text = text_of(f.get("EV_TEXT").unwrap());
        let sap_bcd = text_of(f.get("EV_BCD").unwrap());
        // Rohe Bytes statt get(): get() liefert gültiges UTF-8 als Text zurück.
        let sap_hex: String = f
            .get_xstring("EV_HEX")
            .unwrap()
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        println!("gesendet {case:>20} | SAP-Text {sap_text:>20} | EV_BCD {sap_bcd:>20} | Bytes {sap_hex}");

        // Vergleich als Zahl, damit unterschiedliche Schreibweisen (0.00 vs. 0) nicht stören.
        let sent: f64 = case.parse().unwrap();
        let back: f64 = sap_text.parse().unwrap();
        assert_eq!(sent, back, "Wert {case} kommt in SAP als {sap_text} an");
        let back_bcd: f64 = sap_bcd.parse().unwrap();
        assert_eq!(sent, back_bcd, "Rückgabe EV_BCD für {case} weicht ab");
    }
}

/// Multiplikation in SAP mit dem empfangenen BCD-Wert. Das Ergebnis wird exakt verglichen,
/// nicht als Gleitkommazahl. Die Faktoren sind ganzzahlig und dürfen negativ sein.
const PRODUCT_CASES: &[(&str, i32)] = &[
    ("0.00", 3),
    ("1.00", -2),
    ("-1.00", 3),
    ("12345.67", 3),
    ("-0.50", 7),
    ("0.01", 100),
    ("99999999999.99", 3),     // Produkt überschreitet die Stellen von DMBTR
    ("-99999999999.99", -3),
];

/// Zerlegt einen Dezimaltext in Mantisse und Anzahl der Nachkommastellen (exakt, ganzzahlig).
fn scaled(text: &str) -> (i128, usize) {
    let neg = text.starts_with('-');
    let body = text.trim_start_matches('-');
    let (int, frac) = body.split_once('.').unwrap_or((body, ""));
    let mantissa: i128 = format!("{int}{frac}").parse().unwrap();
    (if neg { -mantissa } else { mantissa }, frac.len())
}

/// Formatiert eine Mantisse mit `scale` Nachkommastellen.
fn format_scaled(mantissa: i128, scale: usize) -> String {
    let neg = mantissa < 0;
    let digits = format!("{:0>width$}", mantissa.unsigned_abs(), width = scale + 1);
    let (int, frac) = digits.split_at(digits.len() - scale);
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    out.push_str(int);
    if scale > 0 {
        out.push('.');
        out.push_str(frac);
    }
    out
}

/// Vergleichsform für Dezimaltexte: führende Nullen, überflüssige Nachkommanullen und "-0" weg.
fn normalize(text: &str) -> String {
    let neg = text.starts_with('-');
    let body = text.trim_start_matches('-');
    let (int, frac) = body.split_once('.').unwrap_or((body, ""));
    let int = match int.trim_start_matches('0') {
        "" => "0",
        s => s,
    };
    let frac = frac.trim_end_matches('0');
    let mut out = String::new();
    if neg && (int != "0" || !frac.is_empty()) {
        out.push('-');
    }
    out.push_str(int);
    if !frac.is_empty() {
        out.push('.');
        out.push_str(frac);
    }
    out
}

#[test]
#[ignore = "benötigt SAP-Destination (SAP_DEST) und den Baustein ZRFC_BCD_CALC"]
fn bcd_multiplication_is_exact() {
    let dest = std::env::var("SAP_DEST").unwrap_or_else(|_| "sap".to_string());
    let c = Connection::new().destination(&dest).connect().unwrap();

    for (value, factor) in PRODUCT_CASES {
        let f = c.function("ZRFC_BCD_CALC").unwrap();
        f.set("IV_BCD", *value).unwrap();
        f.set("IV_FACTOR", *factor).unwrap();
        f.execute().unwrap();

        let sap_bcd = text_of(f.get("EV_BCD").unwrap());
        let sap_product = text_of(f.get("EV_PRODUCT").unwrap());

        let (mantissa, scale) = scaled(value);
        let expected = format_scaled(mantissa * *factor as i128, scale);
        println!(
            "{value:>16} * {factor:>4} | SAP-Produkt {sap_product:>20} | erwartet {expected:>20}"
        );

        assert_eq!(normalize(&sap_bcd), normalize(value), "EV_BCD für {value}");
        assert_eq!(
            normalize(&sap_product),
            normalize(&expected),
            "{value} * {factor}: SAP rechnet anders als die exakte Rechnung"
        );
    }
}

#[test]
fn normalize_and_exact_helpers() {
    assert_eq!(normalize("-0.00"), "0");
    assert_eq!(normalize("0012.3400"), "12.34");
    assert_eq!(normalize("-99999999999.99"), "-99999999999.99");
    assert_eq!(scaled("-12345.67"), (-1234567, 2));
    assert_eq!(format_scaled(-1234567 * 3, 2), "-37037.01");
    assert_eq!(format_scaled(5, 2), "0.05");
    assert_eq!(format_scaled(0, 2), "0.00");
}
