use std::marker::PhantomData;

use log::{debug, error, trace};
use serde::{
    ser::{self, SerializeMap},
    Serialize,
};

use crate::{
    check_rc,
    connection::Connection,
    error::RfcError,
    error_info,
    field::{
        read_field, scalar_from_json, set_structure_from_type_handle, set_table_from_type_handle,
        write_field,
    },
    json_kind,
    librfc::{
        RfcDestroyFunction, RfcGetExceptionCount, RfcGetExceptionDescByIndex,
        RfcGetParameterCount, RfcGetParameterDescByIndex, RfcGetParameterDescByName,
        RfcGetFunctionName, RfcGetStringLength, RfcGetXString, RfcInvoke, RfcSetXString,
        RFC_ABAP_NAME, RFC_CONNECTION_HANDLE, RFC_EXCEPTION_DESC, RFC_FUNCTION_DESC_HANDLE,
        RFC_FUNCTION_HANDLE, RFC_PARAMETER_DESC, _RFC_RC_RFC_OK,
    },
    metadata::{ExceptionDescription, InterfaceDeclaration, ParameterDescription},
    parameter_description,
    string::SapString,
    types::RfcType,
    value::Value,
    RfcResult,
};

/// Eine aufrufbare Funktion einer Verbindung.
///
/// Die Lebensdauer `'a` bindet die Funktion an die Verbindung: Eine Funktion kann nicht
/// länger existieren als die Verbindung, zu der ihre Handles gehören.
///
/// ```compile_fail
/// use librfc_rust::Connection;
/// let f = {
///     let c = Connection::new().destination("dev");
///     c.function("RFC_SYSTEM_INFO").unwrap()
/// };
/// f.execute().unwrap();
/// ```
pub struct Function<'a> {
    cn: RFC_CONNECTION_HANDLE,
    fh: RFC_FUNCTION_HANDLE,
    fd: RFC_FUNCTION_DESC_HANDLE,
    params: Vec<ParameterDescription<'a>>,
    exceptions: Vec<ExceptionDescription>,
    _conn: PhantomData<&'a Connection>,
}

impl<'a> Serialize for Function<'a> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let mut map = serializer.serialize_map(None)?;
        for p in self.params.iter() {
            map.serialize_entry(&p.name, &self.get(&p.name).map_err(ser::Error::custom)?)?;
        }
        map.end()
    }
}

impl<'a> Function<'a> {
    /// Übernimmt das Funktionshandle. Schlägt das Laden der Metadaten fehl, gibt der Drop
    /// das Handle wieder frei.
    pub(crate) fn new(
        conn: &'a Connection,
        fh: RFC_FUNCTION_HANDLE,
        fd: RFC_FUNCTION_DESC_HANDLE,
    ) -> RfcResult<Self> {
        let mut f = Function {
            cn: conn.handle(),
            fh,
            fd,
            params: Vec::new(),
            exceptions: Vec::new(),
            _conn: PhantomData,
        };
        f.params = load_parameters(fd)?;
        f.exceptions = load_exceptions(fd)?;
        Ok(f)
    }

    /// DDIC-Name des Funktionsbausteins.
    pub fn name(&self) -> RfcResult<String> {
        let mut buf: RFC_ABAP_NAME = [0; 31];
        let mut ei = error_info();
        let rc = unsafe { RfcGetFunctionName(self.fd, buf.as_mut_ptr(), &mut ei) };
        check_rc(rc, &ei)?;
        Ok(String::from(&SapString::from(buf.as_slice())))
    }

    /// Vollständige Schnittstelle: alle Parameter mit ihren Typen (rekursiv) und Exceptions.
    /// Die Funktionsgruppe wird nicht ermittelt, dafür `Connection::interface` verwenden.
    pub fn interface(&self) -> RfcResult<InterfaceDeclaration> {
        let parameters = self
            .params
            .iter()
            .map(|p| p.declaration())
            .collect::<RfcResult<Vec<_>>>()?;
        Ok(InterfaceDeclaration {
            name: self.name()?,
            group: None,
            parameters,
            exceptions: self.exceptions.clone(),
        })
    }

    /// Parameterbeschreibung der Funktion (Name, Richtung, Typ, Länge, Optional, Text).
    pub fn parameters(&self) -> &[ParameterDescription<'a>] {
        &self.params
    }

    /// Exceptions, die die Funktion auslösen kann.
    pub fn exceptions(&self) -> &[ExceptionDescription] {
        &self.exceptions
    }

    /// Führt die Funktion aus.
    pub fn execute(&self) -> RfcResult<()> {
        trace!("Executing function");
        let mut ei = error_info();
        let rc = unsafe { RfcInvoke(self.cn, self.fh, &mut ei) };
        if let Err(e) = check_rc(rc, &ei) {
            error!("RFC-Aufruf fehlgeschlagen: {e}");
            return Err(e);
        }
        trace!("Executing function done");
        Ok(())
    }

    /// Setzt einen Parameter. Der Wert wird anhand des Parametertyps umgesetzt
    /// (z. B. ein `i64` für INT, ein `f64` für FLOAT, ein `&str` für CHAR).
    pub fn set<V>(&self, name: &str, value: V) -> RfcResult<()>
    where
        V: Into<Value>,
    {
        let desc = self.param_raw(name)?;
        write_field(
            self.fh,
            name,
            RfcType::from(desc.type_),
            desc.ucLength,
            &value.into(),
        )
    }

    /// Liest einen Parameter.
    pub fn get(&self, name: &str) -> RfcResult<Value> {
        trace!("Getting value for parameter: {}", name);
        let desc = self.param_raw(name)?;
        read_field(self.fh, name, RfcType::from(desc.type_), desc.ucLength)
    }

    /// Liest einen XSTRING-Parameter als rohe Bytes, ohne UTF-8-/Hex-Konvertierung.
    /// Nötig für Binärinhalte (Bilder, Fonts, gzip-komprimierte HTTP-Antworten), die
    /// `get` über `Value::String` beschädigen würde.
    pub fn get_xstring(&self, name: &str) -> RfcResult<Vec<u8>> {
        let sap_name = SapString::from(name);
        let mut n: u32 = 0;
        let mut ei = error_info();
        let rc = unsafe { RfcGetStringLength(self.fh, sap_name.raw_pointer(), &mut n, &mut ei) };
        check_rc(rc, &ei)?;

        let mut buffer = vec![0u8; n as usize];
        let mut xstring_length: u32 = 0;
        let mut ei = error_info();
        let rc = unsafe {
            RfcGetXString(
                self.fh,
                sap_name.raw_pointer(),
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                &mut xstring_length,
                &mut ei,
            )
        };
        check_rc(rc, &ei)?;
        buffer.truncate(xstring_length as usize);
        Ok(buffer)
    }

    /// Setzt einen XSTRING-Parameter aus rohen Bytes (für Binär-Request-Bodies).
    pub fn set_xstring(&self, name: &str, bytes: &[u8]) -> RfcResult<()> {
        let sap_name = SapString::from(name);
        let mut ei = error_info();
        let rc = unsafe {
            RfcSetXString(
                self.fh,
                sap_name.raw_pointer(),
                bytes.as_ptr(),
                bytes.len() as u32,
                &mut ei,
            )
        };
        check_rc(rc, &ei)
    }

    /// Setzt Parameter aus einem JSON-Objekt. Unbekannte Parameternamen und Typfehler sind Fehler.
    /// Zahlen werden für ganzzahlige und Fließkomma-Typen verwendet, Strings für Text-, Datums-
    /// und Hex-Typen, Objekte für Strukturen und Arrays für Tabellen.
    pub fn set_parameters(&self, p: &serde_json::Value) -> RfcResult<()> {
        debug!("setting parameters");
        let map = match p {
            serde_json::Value::Object(map) => map,
            other => {
                return Err(RfcError::InvalidInput(format!(
                    "Parameter müssen als JSON-Objekt angegeben werden, nicht als {}",
                    json_kind(other)
                )))
            }
        };

        for (key, value) in map.iter() {
            debug!("Setting parameter: {}", key);
            let name = key.to_uppercase();
            let desc = self.param_raw(&name)?;
            let typ = RfcType::from(desc.type_);
            match typ {
                RfcType::Structure => match value {
                    serde_json::Value::Object(o) => {
                        set_structure_from_type_handle(self.fh, &name, desc.typeDescHandle, o)?
                    }
                    other => {
                        return Err(RfcError::TypeMismatch {
                            name,
                            expected: "object",
                            found: json_kind(other),
                        })
                    }
                },
                RfcType::Table => match value {
                    serde_json::Value::Array(a) => {
                        set_table_from_type_handle(self.fh, &name, desc.typeDescHandle, a)?
                    }
                    other => {
                        return Err(RfcError::TypeMismatch {
                            name,
                            expected: "array",
                            found: json_kind(other),
                        })
                    }
                },
                _ => {
                    let scalar = scalar_from_json(value).ok_or_else(|| RfcError::TypeMismatch {
                        name: name.clone(),
                        expected: "string or number",
                        found: json_kind(value),
                    })?;
                    write_field(self.fh, &name, typ, desc.ucLength, &scalar)?;
                }
            }
        }
        trace!("set parameters done");
        Ok(())
    }

    /// Roh-Beschreibung eines Parameters anhand des Namens.
    fn param_raw(&self, name: &str) -> RfcResult<RFC_PARAMETER_DESC> {
        let sap_name = SapString::from(name);
        let mut desc = parameter_description();
        let mut ei = error_info();
        let rc = unsafe {
            RfcGetParameterDescByName(self.fd, sap_name.raw_pointer(), &mut desc, &mut ei)
        };
        if rc != _RFC_RC_RFC_OK || ei.code != _RFC_RC_RFC_OK {
            return Err(RfcError::UnknownParameter {
                name: name.to_string(),
            });
        }
        Ok(desc)
    }
}

fn load_parameters<'a>(fd: RFC_FUNCTION_DESC_HANDLE) -> RfcResult<Vec<ParameterDescription<'a>>> {
    let mut count: u32 = 0;
    let mut ei = error_info();
    let rc = unsafe { RfcGetParameterCount(fd, &mut count, &mut ei) };
    check_rc(rc, &ei)?;
    trace!("param count: {count}");

    let mut params = Vec::with_capacity(count as usize);
    for idx in 0..count {
        let mut raw = parameter_description();
        let mut ei = error_info();
        let rc = unsafe { RfcGetParameterDescByIndex(fd, idx, &mut raw, &mut ei) };
        check_rc(rc, &ei)?;
        params.push(ParameterDescription::from_raw(&raw)?);
    }
    Ok(params)
}

fn load_exceptions(fd: RFC_FUNCTION_DESC_HANDLE) -> RfcResult<Vec<ExceptionDescription>> {
    let mut count: u32 = 0;
    let mut ei = error_info();
    let rc = unsafe { RfcGetExceptionCount(fd, &mut count, &mut ei) };
    check_rc(rc, &ei)?;

    let mut out = Vec::with_capacity(count as usize);
    for idx in 0..count {
        let mut raw = RFC_EXCEPTION_DESC {
            key: [0; 128],
            message: [0; 512],
        };
        let mut ei = error_info();
        let rc = unsafe { RfcGetExceptionDescByIndex(fd, idx, &mut raw, &mut ei) };
        check_rc(rc, &ei)?;
        out.push(ExceptionDescription::from_raw(&raw));
    }
    Ok(out)
}

impl Drop for Function<'_> {
    fn drop(&mut self) {
        // Nur das Funktionshandle freigeben; die Function-Description gehört dem Repository.
        let mut ei = error_info();
        unsafe {
            RfcDestroyFunction(self.fh, &mut ei);
        }
        trace!("drop function done");
    }
}
