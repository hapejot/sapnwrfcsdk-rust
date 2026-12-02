//! Metadaten aus dem Repository des SDK: Parameter, Felder, Typen und Exceptions.
//!
//! Alle Beschreibungen, die auf SDK-Handles zeigen, tragen die Lebensdauer der Verbindung
//! (`'a`). Die Handles gehören dem Repository der Verbindung und werden nicht separat freigegeben.

use std::marker::PhantomData;

use serde::Serialize;

use crate::{
    check_rc, connection::Connection, error::RfcError, error_info, field_descriptor,
    librfc::{
        RfcGetFieldCount, RfcGetFieldDescByIndex, RfcGetFieldDescByName, RFC_EXCEPTION_DESC,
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
    Import,
    Export,
    Changing,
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
    /// Länge in der 2-Byte-Darstellung (`ucLength`).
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

impl ExceptionDescription {
    pub(crate) fn from_raw(d: &RFC_EXCEPTION_DESC) -> Self {
        Self {
            key: sap_to_string(d.key.as_slice()),
            message: sap_to_string(d.message.as_slice()),
        }
    }
}
