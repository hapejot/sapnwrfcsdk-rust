use std::sync::{Mutex, MutexGuard};

use string::SapString;

pub use connection::Connection;
pub use dictionary::{DdField, DdType};
pub use error::{AbapMessage, RfcError, RfcResult, SdkError};
pub use function::Function;
pub use metadata::{
    ExceptionDescription, FieldDeclaration, FieldDescription, InterfaceDeclaration,
    ParameterDeclaration, ParameterDescription, ParameterDirection, TypeDeclaration,
    TypeDescription,
};
pub use types::RfcType;
pub use server::{CallError, Direction, ParamSpec, Server, ServerFunction};
pub use value::Value;

use crate::librfc::{
    RFC_ERROR_INFO, RFC_FIELD_DESC, RFC_PARAMETER_DESC, RFC_RC, RfcSetIniPath, _RFC_RC_RFC_OK,
};

static CONNECT_COUNT: Mutex<i32> = Mutex::new(0);
static INI_PATH_INITIALIZED: Mutex<bool> = Mutex::new(false);

/// Sperrt einen Mutex; eine vergiftete Sperre wird als `RfcError::Internal` gemeldet.
fn lock<T>(m: &Mutex<T>) -> RfcResult<MutexGuard<'_, T>> {
    m.lock()
        .map_err(|e| RfcError::Internal(format!("Mutex vergiftet: {e}")))
}

/// Setzt den Pfad zur sapnwrfc.ini aus `RFC_INI`, einmal pro Prozess. Für Verbindungen und
/// Server gleichermaßen.
pub(crate) fn init_ini_path() -> RfcResult<()> {
    let mut ini_initialized = lock(&INI_PATH_INITIALIZED)?;
    if !*ini_initialized {
        if let Ok(rfc_ini_path) = std::env::var("RFC_INI") {
            let ini_path = SapString::from(rfc_ini_path);
            let mut ei = error_info();
            let rc = unsafe { RfcSetIniPath(ini_path.raw_pointer(), &mut ei) };
            check_rc(rc, &ei)?;
            log::trace!("RFC INI path set to: {:?}", ini_path);
        }
        *ini_initialized = true;
    }
    Ok(())
}

#[allow(
    dead_code,
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
    clippy::all
)]
mod librfc {
    include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
}

pub mod error;
pub mod rfc_param;
mod string;

pub mod connection;
pub mod server;

mod dictionary;
mod field;
mod function;
mod metadata;
mod structure;
mod table;
pub mod types;

pub mod value;

/// Creates a new `RFC_FIELD_DESC` with default values.
fn field_descriptor() -> RFC_FIELD_DESC {
    RFC_FIELD_DESC {
        name: zero(),
        type_: 0,
        nucLength: 0,
        nucOffset: 0,
        ucLength: 0,
        ucOffset: 0,
        decimals: 0,
        typeDescHandle: std::ptr::null_mut(),
        extendedDescription: std::ptr::null_mut(),
    }
}

/// Creates a zero-initialized `RFC_PARAMETER_DESC` structure.
fn parameter_description() -> RFC_PARAMETER_DESC {
    RFC_PARAMETER_DESC {
        name: zero(),
        type_: 0,
        direction: 0,
        nucLength: 0,
        ucLength: 0,
        decimals: 0,
        typeDescHandle: std::ptr::null_mut(),
        defaultValue: zero(),
        parameterText: zero(),
        optional: 0,
        extendedDescription: std::ptr::null_mut(),
    }
}

/// Creates a zero-initialized array of `u16` with the specified size.
fn zero<const N: usize>() -> [u16; N] {
    [0; N]
}

/// Creates a new, zero-initialized `RFC_ERROR_INFO`.
fn error_info() -> RFC_ERROR_INFO {
    RFC_ERROR_INFO {
        abapMsgClass: [0; 21],
        abapMsgNumber: [0; 4],
        abapMsgType: [0; 2],
        abapMsgV1: [0; 51],
        abapMsgV2: [0; 51],
        abapMsgV3: [0; 51],
        abapMsgV4: [0; 51],
        code: 0,
        group: 0,
        key: [0; 128],
        message: [0; 512],
    }
}

fn sap_text(buf: &[u16]) -> String {
    String::from(&SapString::from(buf))
}

/// Übersetzt `RFC_ERROR_INFO` in einen `RfcError::Sdk`.
fn sdk_error(ei: &RFC_ERROR_INFO) -> RfcError {
    RfcError::Sdk(Box::new(sdk_error_info(ei)))
}

fn sdk_error_info(ei: &RFC_ERROR_INFO) -> SdkError {
    let class = sap_text(&ei.abapMsgClass);
    let msg_type = sap_text(&ei.abapMsgType);
    let number = sap_text(&ei.abapMsgNumber);
    let abap = if class.is_empty() && msg_type.is_empty() && number.is_empty() {
        None
    } else {
        Some(AbapMessage {
            class,
            msg_type,
            number,
            v1: sap_text(&ei.abapMsgV1),
            v2: sap_text(&ei.abapMsgV2),
            v3: sap_text(&ei.abapMsgV3),
            v4: sap_text(&ei.abapMsgV4),
        })
    };
    SdkError {
        code: ei.code,
        group: ei.group,
        key: sap_text(&ei.key),
        message: sap_text(&ei.message),
        abap,
    }
}

/// Wertet Rückgabecode und Fehlerinfo einer RFC-Funktion aus.
pub(crate) fn check_rc(rc: RFC_RC, ei: &RFC_ERROR_INFO) -> RfcResult<()> {
    if rc == _RFC_RC_RFC_OK && ei.code == _RFC_RC_RFC_OK {
        Ok(())
    } else {
        Err(sdk_error(ei))
    }
}

/// Wie `check_rc`, für Funktionen, die einen Handle liefern: ein Null-Pointer ist ein Fehler.
pub(crate) fn check_ptr<T>(
    ptr: *mut T,
    ei: &RFC_ERROR_INFO,
    operation: &'static str,
) -> RfcResult<*mut T> {
    if ei.code != _RFC_RC_RFC_OK {
        Err(sdk_error(ei))
    } else if ptr.is_null() {
        Err(RfcError::NullHandle { operation })
    } else {
        Ok(ptr)
    }
}

/// Liefert den JSON-Typ eines Werts, ohne den Wert selbst (der Nutzdaten enthalten kann) auszugeben.
pub(crate) fn json_kind(v: &serde_json::Value) -> &'static str {
    match v {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "bool",
        serde_json::Value::Number(_) => "number",
        serde_json::Value::String(_) => "string",
        serde_json::Value::Array(_) => "array",
        serde_json::Value::Object(_) => "object",
    }
}
