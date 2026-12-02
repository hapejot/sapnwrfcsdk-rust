//! Zugriff auf das DDIC: Felder von Strukturen und Tabellen samt Data-Element-Namen.
//!
//! Die Bausteine `DDIF_FIELDINFO_GET` (Felder eines DDIC-Objekts) und
//! `RFC_GET_FUNCTION_INTERFACE` (DDIC-Referenz eines Parameters) sind Standardbausteine.
//! Ergebnisse werden nicht zwischengespeichert. Das Caching bleibt beim Aufrufer.

use std::collections::HashMap;

use serde::Serialize;

use crate::{
    connection::Connection,
    error::RfcError,
    metadata::{InterfaceDeclaration, TypeDeclaration},
    value::Value,
    RfcResult,
};

/// Ein Feld eines DDIC-Objekts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DdField {
    pub name: String,
    pub position: u32,
    /// Data-Element des Feldes (ROLLNAME). Leer, wenn das Feld kein Data-Element hat.
    pub data_element: String,
    pub domain: String,
    /// DDIC-Datentyp (DATATYPE), z. B. `CHAR`, `NUMC`, `DEC`.
    pub datatype: String,
    /// Länge laut DDIC (LENG).
    pub length: u32,
    pub decimals: u32,
    /// Ob das Feld zum Schlüssel gehört.
    pub key: bool,
}

/// DDIC-Objekt: Struktur, Tabelle oder Data-Element.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DdType {
    pub name: String,
    /// DDIC-Objekttyp (DDOBJTYPE), z. B. `TRANSP`, `INTTAB`, `DTEL`. Leer, wenn es das Objekt
    /// nicht gibt.
    pub object_type: String,
    /// Felder in der Reihenfolge des DDIC. Bei Data-Elementen leer.
    pub fields: Vec<DdField>,
}

impl Connection {
    /// Liest ein DDIC-Objekt (Struktur oder Tabelle) mit allen Feldern. Gibt es kein solches
    /// Objekt (Data-Element, eingebauter ABAP-Typ oder unbekannter Name), ist `object_type`
    /// leer und `fields` bleibt leer. Data-Elemente prüft `is_data_element`.
    pub fn dd_type(&self, name: &str) -> RfcResult<DdType> {
        let name = name.to_uppercase();
        let f = self.function("DDIF_FIELDINFO_GET")?;
        f.set("TABNAME", name.as_str())?;
        match f.execute() {
            Ok(()) => {}
            Err(RfcError::Sdk(e)) if e.key == "NOT_FOUND" => {
                return Ok(DdType {
                    name,
                    object_type: String::new(),
                    fields: Vec::new(),
                });
            }
            Err(e) => return Err(e),
        }

        let object_type = text_value(f.get("DDOBJTYPE")?)?;
        let Value::Table(rows) = f.get("DFIES_TAB")? else {
            return Err(RfcError::Internal("DFIES_TAB ist keine Tabelle".to_string()));
        };

        let mut fields = Vec::new();
        for row in &rows {
            if let Value::Structure(s) = row {
                fields.push(DdField {
                    name: text_value(s.get("FIELDNAME")?)?,
                    position: number(s.get("POSITION")?)?,
                    data_element: text_value(s.get("ROLLNAME")?)?,
                    domain: text_value(s.get("DOMNAME")?)?,
                    datatype: text_value(s.get("DATATYPE")?)?,
                    length: number(s.get("LENG")?)?,
                    decimals: number(s.get("DECIMALS")?)?,
                    key: text_value(s.get("KEYFLAG")?)? == "X",
                });
            }
        }
        Ok(DdType {
            name,
            object_type,
            fields,
        })
    }

    /// Ob `name` ein aktives Data-Element ist (Tabelle DD04L über RFC_READ_TABLE).
    pub fn is_data_element(&self, name: &str) -> RfcResult<bool> {
        let name = name.to_uppercase();
        let f = self.function("RFC_READ_TABLE")?;
        f.set_parameters(&serde_json::json!({
            "QUERY_TABLE": "DD04L",
            "ROWCOUNT": 1,
            "OPTIONS": [{ "TEXT": format!("ROLLNAME = '{name}' AND AS4LOCAL = 'A'") }],
        }))?;
        f.execute()?;

        let Value::Table(data) = f.get("DATA")? else {
            return Err(RfcError::Internal("DATA ist keine Tabelle".to_string()));
        };
        Ok(data.len()? > 0)
    }
}

/// Holt jedes DDIC-Objekt nur einmal pro Ableitung.
struct DdCache<'c> {
    conn: &'c Connection,
    types: HashMap<String, DdType>,
    data_elements: HashMap<String, bool>,
}

impl<'c> DdCache<'c> {
    fn new(conn: &'c Connection) -> Self {
        Self {
            conn,
            types: HashMap::new(),
            data_elements: HashMap::new(),
        }
    }

    fn is_data_element(&mut self, name: &str) -> RfcResult<bool> {
        let key = name.to_uppercase();
        if let Some(known) = self.data_elements.get(&key) {
            return Ok(*known);
        }
        let known = self.conn.is_data_element(&key)?;
        self.data_elements.insert(key, known);
        Ok(known)
    }

    fn get(&mut self, name: &str) -> RfcResult<&DdType> {
        let key = name.to_uppercase();
        if !self.types.contains_key(&key) {
            let t = self.conn.dd_type(&key)?;
            self.types.insert(key.clone(), t);
        }
        Ok(&self.types[&key])
    }

    /// Data-Element für `field` in `table`. Ist `field` leer und ist `table` selbst ein
    /// Data-Element, dann ist es das Data-Element des Parameters.
    fn data_element(&mut self, table: &str, field: &str) -> RfcResult<Option<String>> {
        if field.is_empty() {
            return Ok(if self.is_data_element(table)? {
                Some(table.to_uppercase())
            } else {
                None
            });
        }
        let dd = self.get(table)?;
        Ok(dd
            .fields
            .iter()
            .find(|f| f.name.eq_ignore_ascii_case(field))
            .map(|f| f.data_element.clone())
            .filter(|s| !s.is_empty()))
    }
}

/// Ergänzt die Schnittstelle um DDIC-Referenzen und Data-Elemente: an Parametern und an
/// allen Feldern verschachtelter Typen.
pub(crate) fn enrich_interface(conn: &Connection, decl: &mut InterfaceDeclaration) -> RfcResult<()> {
    let refs = parameter_refs(conn, &decl.name)?;
    let mut cache = DdCache::new(conn);

    for p in &mut decl.parameters {
        if let Some((table, field)) = refs.get(&p.name) {
            p.dd_table = (!table.is_empty()).then(|| table.clone());
            p.dd_field = (!field.is_empty()).then(|| field.clone());
            if !table.is_empty() {
                p.data_element = cache.data_element(table, field)?;
            }
        }
        if let Some(t) = p.structure.as_mut() {
            enrich_type(&mut cache, t)?;
        }
    }
    Ok(())
}

fn enrich_type(cache: &mut DdCache<'_>, t: &mut TypeDeclaration) -> RfcResult<()> {
    let type_name = t.name.clone();
    for f in &mut t.fields {
        if let Some(name) = &type_name {
            f.data_element = cache.data_element(name, &f.name)?;
        }
        if let Some(sub) = f.structure.as_mut() {
            enrich_type(cache, sub)?;
        }
    }
    Ok(())
}

/// DDIC-Referenz (Tabelle, Feld) je Parameter laut RFC_GET_FUNCTION_INTERFACE.
fn parameter_refs(conn: &Connection, function: &str) -> RfcResult<HashMap<String, (String, String)>> {
    let f = conn.function("RFC_GET_FUNCTION_INTERFACE")?;
    f.set("FUNCNAME", function)?;
    f.set("LANGUAGE", "E")?;
    f.execute()?;

    let Value::Table(rows) = f.get("PARAMS")? else {
        return Err(RfcError::Internal("PARAMS ist keine Tabelle".to_string()));
    };
    let mut out = HashMap::new();
    for row in &rows {
        if let Value::Structure(s) = row {
            let parameter = text_value(s.get("PARAMETER")?)?;
            let table = text_value(s.get("TABNAME")?)?;
            let field = text_value(s.get("FIELDNAME")?)?;
            out.insert(parameter, (table, field));
        }
    }
    Ok(out)
}

/// Text aus einem CHAR- oder NUMC-Wert.
pub(crate) fn text_value(value: Value) -> RfcResult<String> {
    match value {
        Value::String(s) => Ok(String::from(&s)),
        other => Err(RfcError::Internal(format!(
            "erwartet Text, erhalten {}",
            other.kind()
        ))),
    }
}

/// Zahl aus einem NUMC-Feld. Leere oder nicht numerische Werte zählen als 0.
fn number(value: Value) -> RfcResult<u32> {
    Ok(text_value(value)?.trim().parse().unwrap_or(0))
}
