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

#[test]
#[ignore = "benötigt SAP-Destination (SAP_DEST)"]
fn dd_type_gives_fields_with_data_elements() {
    let c = connect();
    let dd = c.dd_type("DD02L").unwrap();
    println!("{}", serde_json::to_string_pretty(&dd).unwrap());

    assert_eq!(dd.object_type, "TRANSP");
    let tabname = dd
        .fields
        .iter()
        .find(|f| f.name == "TABNAME")
        .expect("Feld TABNAME fehlt");
    assert_eq!(tabname.data_element, "TABNAME");
    assert!(tabname.key);
    assert!(tabname.length > 0);
}

#[test]
#[ignore = "benötigt SAP-Destination (SAP_DEST)"]
fn data_elements_are_recognized() {
    let c = connect();
    // Data-Element: kein Tabellen-/Strukturobjekt, aber als Data-Element erkannt.
    let dd = c.dd_type("BOOLE_D").unwrap();
    assert_eq!(dd.object_type, "");
    assert!(dd.fields.is_empty());
    assert!(c.is_data_element("BOOLE_D").unwrap());
    // Eingebauter ABAP-Typ ist kein Data-Element.
    assert!(!c.is_data_element("STRING").unwrap());
}

#[test]
#[ignore = "benötigt SAP-Destination (SAP_DEST)"]
fn interface_carries_data_elements() {
    let c = connect();
    let decl = c.interface("RFC_READ_TABLE").unwrap();

    // Parameter, dessen DDIC-Referenz auf ein Feld zeigt.
    let query = param(&decl, "QUERY_TABLE");
    assert_eq!(query.dd_table.as_deref(), Some("DD02L"));
    assert_eq!(query.dd_field.as_deref(), Some("TABNAME"));
    assert_eq!(query.data_element.as_deref(), Some("TABNAME"));

    // Parameter, dessen Typ selbst ein Data-Element ist (keine Feldreferenz).
    let get_sorted = param(&decl, "GET_SORTED");
    assert_eq!(get_sorted.dd_field, None);
    assert_eq!(get_sorted.data_element.as_deref(), Some("BOOLE_D"));

    // Felder verschachtelter Typen tragen ihr Data-Element.
    let fields = param(&decl, "FIELDS");
    let row = fields.structure.as_ref().expect("Zeile fehlt");
    assert!(
        row.fields.iter().any(|f| f.data_element.is_some()),
        "keine Data-Elemente in RFC_DB_FLD: {row:?}"
    );
}
