//! Metadaten aus dem Repository des SDK: Parameter, Felder, Typen und Exceptions.
//!
//! Alle Beschreibungen, die auf SDK-Handles zeigen, tragen die Lebensdauer der Verbindung
//! (`'a`). Die Handles gehören dem Repository der Verbindung und werden nicht separat freigegeben.

use std::marker::PhantomData;

use serde::Serialize;

use crate::{
    check_rc, connection::Connection, error::RfcError, error_info, field_descriptor,
    librfc::{
        RfcGetFieldCount, RfcGetFieldDescByIndex, RfcGetFieldDescByName, RfcGetTypeLength,
        RfcGetTypeName, RFC_ABAP_NAME, RFC_EXCEPTION_DESC,
        RFC_FIELD_DESC, RFC_PARAMETER_DESC, RFC_TYPE_DESC_HANDLE,
        _RFC_DIRECTION_RFC_CHANGING as RFC_DIRECTION_RFC_CHANGING,
        _RFC_DIRECTION_RFC_EXPORT as RFC_DIRECTION_RFC_EXPORT,
        _RFC_DIRECTION_RFC_IMPORT as RFC_DIRECTION_RFC_IMPORT,
        _RFC_DIRECTION_RFC_TABLES as RFC_DIRECTION_RFC_TABLES,
    },
    string::SapString,
    types::RfcType,
    RfcResult,
};

/// Richtung eines Funktionsparameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ParameterDirection {
    #[serde(rename = "IMPORTING")]
    Import,
    #[serde(rename = "EXPORTING")]
    Export,
    #[serde(rename = "CHANGING")]
    Changing,
    #[serde(rename = "TABLES")]
    Table,
}

/// Beschreibung eines Parameters einer Funktion.
#[derive(Debug, Clone, Serialize)]
pub struct ParameterDescription<'a> {
    pub name: String,
    pub datatype: RfcType,
    pub direction: ParameterDirection,
    /// Länge in der 1-Byte-Darstellung (`nucLength`).
    pub nuc_length: u32,
    /// Länge in Bytes der 2-Byte-Darstellung (`ucLength`). Bei CHAR und NUM sind das zwei
    /// Bytes je Zeichen, also z. B. 60 für CHAR 30.
    pub uc_length: u32,
    pub decimals: u32,
    /// Ob der Parameter in SE37 als optional markiert ist.
    pub optional: bool,
    /// Standardwert aus SE37, leer wenn keiner definiert ist.
    pub default_value: String,
    /// Kurztext aus SE37.
    pub text: String,
    #[serde(skip)]
    type_handle: RFC_TYPE_DESC_HANDLE,
    #[serde(skip)]
    _conn: PhantomData<&'a Connection>,
}

/// Beschreibung eines Feldes einer Struktur oder Tabellenzeile.
#[derive(Debug, Clone, Serialize)]
pub struct FieldDescription<'a> {
    pub name: String,
    pub datatype: RfcType,
    pub nuc_length: u32,
    pub uc_length: u32,
    pub nuc_offset: u32,
    pub uc_offset: u32,
    pub decimals: u32,
    #[serde(skip)]
    type_handle: RFC_TYPE_DESC_HANDLE,
    #[serde(skip)]
    _conn: PhantomData<&'a Connection>,
}

/// Beschreibung eines Strukturtyps oder der Zeile einer Tabelle.
#[derive(Debug, Clone, Serialize)]
pub struct TypeDescription<'a> {
    #[serde(skip)]
    handle: RFC_TYPE_DESC_HANDLE,
    #[serde(skip)]
    _conn: PhantomData<&'a Connection>,
}

/// Eine Exception (Exception-Key und Text), die eine Funktion auslösen kann.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExceptionDescription {
    pub key: String,
    pub message: String,
}

fn sap_to_string(units: &[crate::librfc::SAP_UC]) -> String {
    String::from(&SapString::from(units))
}

impl<'a> ParameterDescription<'a> {
    pub(crate) fn from_raw(d: &RFC_PARAMETER_DESC) -> RfcResult<Self> {
        let name = sap_to_string(d.name.as_slice());
        let direction = match d.direction as i32 {
            RFC_DIRECTION_RFC_IMPORT => ParameterDirection::Import,
            RFC_DIRECTION_RFC_EXPORT => ParameterDirection::Export,
            RFC_DIRECTION_RFC_CHANGING => ParameterDirection::Changing,
            RFC_DIRECTION_RFC_TABLES => ParameterDirection::Table,
            other => {
                return Err(RfcError::InvalidInput(format!(
                    "Unbekannte Parameterrichtung {other} bei Parameter {name}"
                )))
            }
        };
        Ok(Self {
            datatype: RfcType::from(d.type_),
            direction,
            nuc_length: d.nucLength,
            uc_length: d.ucLength,
            decimals: d.decimals,
            optional: d.optional != 0,
            default_value: sap_to_string(d.defaultValue.as_slice()),
            text: sap_to_string(d.parameterText.as_slice()),
            type_handle: d.typeDescHandle,
            _conn: PhantomData,
            name,
        })
    }

    /// Beschreibung des Typs, falls der Parameter eine Struktur oder Tabelle ist.
    pub fn sub_type(&self) -> Option<TypeDescription<'a>> {
        match self.datatype {
            RfcType::Structure | RfcType::Table => TypeDescription::new(self.type_handle),
            _ => None,
        }
    }

    /// Felder des Parameter-Typs (bei Strukturen die Felder, bei TABLES-Parametern die Zeile).
    /// Leer, wenn der Parameter kein Strukturtyp ist.
    pub fn fields(&self) -> RfcResult<Vec<FieldDescription<'a>>> {
        match self.sub_type() {
            Some(t) => t.fields(),
            None => Ok(Vec::new()),
        }
    }
}

impl<'a> FieldDescription<'a> {
    fn from_raw(d: &RFC_FIELD_DESC) -> Self {
        Self {
            name: sap_to_string(d.name.as_slice()),
            datatype: RfcType::from(d.type_),
            nuc_length: d.nucLength,
            uc_length: d.ucLength,
            nuc_offset: d.nucOffset,
            uc_offset: d.ucOffset,
            decimals: d.decimals,
            type_handle: d.typeDescHandle,
            _conn: PhantomData,
        }
    }

    /// Beschreibung des verschachtelten Typs. Gibt es nur für Struktur- und Tabellenfelder.
    pub fn sub_type(&self) -> Option<TypeDescription<'a>> {
        match self.datatype {
            RfcType::Structure | RfcType::Table => TypeDescription::new(self.type_handle),
            _ => None,
        }
    }
}

impl<'a> TypeDescription<'a> {
    pub(crate) fn new(handle: RFC_TYPE_DESC_HANDLE) -> Option<Self> {
        if handle.is_null() {
            None
        } else {
            Some(Self {
                handle,
                _conn: PhantomData,
            })
        }
    }

    /// Anzahl der Felder.
    pub fn field_count(&self) -> RfcResult<u32> {
        let mut count: u32 = 0;
        let mut ei = error_info();
        let rc = unsafe { RfcGetFieldCount(self.handle, &mut count, &mut ei) };
        check_rc(rc, &ei)?;
        Ok(count)
    }

    /// Alle Felder in der Reihenfolge des Typs.
    pub fn fields(&self) -> RfcResult<Vec<FieldDescription<'a>>> {
        let count = self.field_count()?;
        let mut out = Vec::with_capacity(count as usize);
        for idx in 0..count {
            let mut raw = field_descriptor();
            let mut ei = error_info();
            let rc = unsafe { RfcGetFieldDescByIndex(self.handle, idx, &mut raw, &mut ei) };
            check_rc(rc, &ei)?;
            out.push(FieldDescription::from_raw(&raw));
        }
        Ok(out)
    }

    /// Ein Feld anhand seines Namens.
    pub fn field(&self, name: &str) -> RfcResult<FieldDescription<'a>> {
        let sap_name = SapString::from(name);
        let mut raw = field_descriptor();
        let mut ei = error_info();
        let rc = unsafe {
            RfcGetFieldDescByName(self.handle, sap_name.raw_pointer(), &mut raw, &mut ei)
        };
        check_rc(rc, &ei)?;
        Ok(FieldDescription::from_raw(&raw))
    }
}

/// Maximale Verschachtelungstiefe beim Ableiten der Typen. Schützt vor Endlosrekursion bei
/// fehlerhaften Metadaten.
const MAX_NESTING: usize = 32;

/// Vollständige Typdeklaration einer Struktur oder Tabellenzeile, rekursiv mit allen Feldern.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TypeDeclaration {
    /// DDIC-Name, z. B. `BAPIRET2`. `None` bei anonymen Typen.
    pub name: Option<String>,
    pub nuc_length: u32,
    pub uc_length: u32,
    pub fields: Vec<FieldDeclaration>,
}

/// Feld einer Struktur. Verschachtelte Typen stehen in `structure`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FieldDeclaration {
    pub name: String,
    pub datatype: RfcType,
    pub nuc_length: u32,
    pub uc_length: u32,
    pub nuc_offset: u32,
    pub uc_offset: u32,
    pub decimals: u32,
    /// Data-Element aus dem DDIC. Wird über `Connection::interface` ermittelt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_element: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub structure: Option<TypeDeclaration>,
}

/// Parameter einer Funktion mit allen Eigenschaften und, falls vorhanden, dem Typ.
/// Bei TABLES-Parametern beschreibt `structure` die Zeile der Tabelle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ParameterDeclaration {
    pub name: String,
    pub direction: ParameterDirection,
    pub datatype: RfcType,
    pub nuc_length: u32,
    pub uc_length: u32,
    pub decimals: u32,
    pub optional: bool,
    pub default_value: String,
    pub text: String,
    /// DDIC-Tabelle bzw. Struktur, auf die der Parameter verweist (laut RFC_GET_FUNCTION_INTERFACE).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dd_table: Option<String>,
    /// DDIC-Feld innerhalb von `dd_table`. Fehlt, wenn der Parameter einen ganzen DDIC-Typ nutzt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dd_field: Option<String>,
    /// Data-Element des Parameters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_element: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub structure: Option<TypeDeclaration>,
}

/// Komplette Schnittstelle eines Funktionsbausteins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InterfaceDeclaration {
    pub name: String,
    /// Funktionsgruppe, `None` wenn sie nicht ermittelt werden konnte.
    pub group: Option<String>,
    pub parameters: Vec<ParameterDeclaration>,
    pub exceptions: Vec<ExceptionDescription>,
}

impl<'a> TypeDescription<'a> {
    /// DDIC-Name des Typs.
    pub fn name(&self) -> RfcResult<String> {
        let mut buf: RFC_ABAP_NAME = [0; 31];
        let mut ei = error_info();
        let rc = unsafe { RfcGetTypeName(self.handle, buf.as_mut_ptr(), &mut ei) };
        check_rc(rc, &ei)?;
        Ok(sap_to_string(&buf))
    }

    /// Gesamtlänge in der 1-Byte- und der 2-Byte-Darstellung.
    pub fn lengths(&self) -> RfcResult<(u32, u32)> {
        let mut nuc: u32 = 0;
        let mut uc: u32 = 0;
        let mut ei = error_info();
        let rc = unsafe { RfcGetTypeLength(self.handle, &mut nuc, &mut uc, &mut ei) };
        check_rc(rc, &ei)?;
        Ok((nuc, uc))
    }

    pub(crate) fn declaration(&self, depth: usize) -> RfcResult<TypeDeclaration> {
        if depth > MAX_NESTING {
            return Err(RfcError::InvalidInput(format!(
                "Typverschachtelung tiefer als {MAX_NESTING} Ebenen"
            )));
        }
        let name = self.name()?;
        let (nuc_length, uc_length) = self.lengths()?;
        let fields = self
            .fields()?
            .iter()
            .map(|f| f.declaration(depth + 1))
            .collect::<RfcResult<Vec<_>>>()?;
        Ok(TypeDeclaration {
            name: (!name.is_empty()).then_some(name),
            nuc_length,
            uc_length,
            fields,
        })
    }
}

impl<'a> FieldDescription<'a> {
    pub(crate) fn declaration(&self, depth: usize) -> RfcResult<FieldDeclaration> {
        Ok(FieldDeclaration {
            name: self.name.clone(),
            datatype: self.datatype,
            nuc_length: self.nuc_length,
            uc_length: self.uc_length,
            nuc_offset: self.nuc_offset,
            uc_offset: self.uc_offset,
            decimals: self.decimals,
            data_element: None,
            structure: self.sub_type().map(|t| t.declaration(depth)).transpose()?,
        })
    }
}

impl<'a> ParameterDescription<'a> {
    /// Vollständige Deklaration dieses Parameters, inklusive verschachteltem Typ.
    pub fn declaration(&self) -> RfcResult<ParameterDeclaration> {
        Ok(ParameterDeclaration {
            name: self.name.clone(),
            direction: self.direction,
            datatype: self.datatype,
            nuc_length: self.nuc_length,
            uc_length: self.uc_length,
            decimals: self.decimals,
            optional: self.optional,
            default_value: self.default_value.clone(),
            text: self.text.clone(),
            dd_table: None,
            dd_field: None,
            data_element: None,
            structure: self.sub_type().map(|t| t.declaration(0)).transpose()?,
        })
    }
}

impl ExceptionDescription {
    pub(crate) fn from_raw(d: &RFC_EXCEPTION_DESC) -> Self {
        Self {
            key: sap_to_string(d.key.as_slice()),
            message: sap_to_string(d.message.as_slice()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directions_serialize_as_abap_keywords() {
        assert_eq!(serde_json::to_string(&ParameterDirection::Import).unwrap(), "\"IMPORTING\"");
        assert_eq!(serde_json::to_string(&ParameterDirection::Export).unwrap(), "\"EXPORTING\"");
        assert_eq!(serde_json::to_string(&ParameterDirection::Changing).unwrap(), "\"CHANGING\"");
        assert_eq!(serde_json::to_string(&ParameterDirection::Table).unwrap(), "\"TABLES\"");
    }

    #[test]
    fn missing_structure_is_omitted_from_json() {
        let p = ParameterDeclaration {
            name: "QUERY_TABLE".into(),
            direction: ParameterDirection::Import,
            datatype: RfcType::Char,
            nuc_length: 30,
            uc_length: 30,
            decimals: 0,
            optional: false,
            default_value: String::new(),
            text: String::new(),
            dd_table: None,
            dd_field: None,
            data_element: None,
            structure: None,
        };
        let json = serde_json::to_value(&p).unwrap();
        assert_eq!(json["datatype"], "CHAR");
        assert!(json.get("structure").is_none());
    }
}
