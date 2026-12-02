//! Schnittstellen-Ableitung gegen SAP. Ausführen mit SAP_DEST und RFC_INI gesetzt:
//!     cargo test --test interface -- --ignored --nocapture

use librfc_rust::{connection::Connection, InterfaceDeclaration, ParameterDirection, RfcType};

fn connect() -> Connection {
    let dest = std::env::var("SAP_DEST").unwrap_or_else(|_| "sap".to_string());
    Connection::new().destination(&dest).connect().unwrap()
}

fn param<'a>(d: &'a InterfaceDeclaration, name: &str) -> &'a librfc_rust::ParameterDeclaration {
    d.parameters
        .iter()
        .find(|p| p.name == name)
        .unwrap_or_else(|| panic!("Parameter {name} fehlt"))
}

#[test]
#[ignore = "benötigt SAP-Destination (SAP_DEST)"]
fn rfc_read_table_interface() {
    let c = connect();
    let decl = c.interface("RFC_READ_TABLE").unwrap();
    println!("{}", serde_json::to_string_pretty(&decl).unwrap());

    assert_eq!(decl.name, "RFC_READ_TABLE");

    let query = param(&decl, "QUERY_TABLE");
    assert_eq!(query.direction, ParameterDirection::Import);
    assert_eq!(query.datatype, RfcType::Char);
    // uc_length ist in Bytes gezählt: CHAR 30 entspricht 60 Bytes in der Unicode-Darstellung.
    assert_eq!(query.uc_length, 60);

    // TABLES-Parameter: die Zeile trägt den DDIC-Namen des Typs.
    let fields = param(&decl, "FIELDS");
    assert_eq!(fields.direction, ParameterDirection::Table);
    let row = fields.structure.as_ref().expect("Zeile von FIELDS fehlt");
    assert!(!row.fields.is_empty());
    assert!(row.name.is_some(), "DDIC-Name der Zeile fehlt");

    assert!(
        decl.exceptions.iter().any(|e| e.key == "TABLE_NOT_AVAILABLE"),
        "Exception TABLE_NOT_AVAILABLE fehlt: {:?}",
        decl.exceptions
    );
}

#[test]
#[ignore = "benötigt SAP-Destination (SAP_DEST) und ZRFC_BCD_CALC in H20"]
fn custom_interface_with_bcd_and_group() {
    let c = connect();
    let decl = c.interface("ZRFC_BCD_CALC").unwrap();
    println!("{}", serde_json::to_string_pretty(&decl).unwrap());

    let bcd = param(&decl, "IV_BCD");
    assert_eq!(bcd.datatype, RfcType::Bcd);
    assert_eq!(bcd.decimals, 2);
    assert!(decl.group.is_some(), "Funktionsgruppe nicht ermittelt");
}
