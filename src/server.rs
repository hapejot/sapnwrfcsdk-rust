//! RFC-Server: meldet ein Programm am SAP-Gateway an und führt eingehende Aufrufe über
//! Rust-Closures aus.
//!
//! Stand dieser Version: skalare Parameter (Import, Export, Changing) und Exceptions. Tabellen-
//! und Strukturparameter folgen, sobald Typbeschreibungen für Server-Funktionen gebaut werden.
//!
//! Der SDK-Callback hat keinen Benutzerzeiger. Die Handler liegen deshalb in einer
//! prozessweiten Registry, die über den Funktionsnamen adressiert wird. Pro Prozess sollte
//! daher höchstens ein `Server` aktiv sein.

use std::{
    collections::BTreeMap,
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{Arc, Mutex},
};

use log::{debug, trace};

use crate::{
    check_ptr, error::RfcError, error_info, field::{read_field, write_field},
    init_ini_path, lock,
    librfc::{
        RfcCloseConnection, RfcCreateFunctionDesc, RfcDescribeFunction, RfcDestroyFunctionDesc,
        RfcGetFunctionName, RfcGetParameterDescByName, RfcInstallServerFunction,
        RfcListenAndDispatch, RfcRegisterServer, RfcAddException, RfcAddParameter,
        RFC_CONNECTION_HANDLE, RFC_ERROR_INFO, RFC_EXCEPTION_DESC, RFC_FUNCTION_DESC_HANDLE,
        RFC_FUNCTION_HANDLE, RFC_PARAMETER_DESC, RFC_RC, SAP_UC, _RFC_CONNECTION_PARAMETER,
        _RFC_RC_RFC_ABAP_EXCEPTION, _RFC_RC_RFC_ABAP_MESSAGE, _RFC_RC_RFC_EXTERNAL_FAILURE,
        _RFC_RC_RFC_OK, _RFC_RC_RFC_RETRY,
    },
    parameter_description,
    rfc_param::RfcParam,
    sdk_error,
    string::SapString,
    types::RfcType,
    value::Value,
    RfcResult,
};

/// Richtung eines Parameters aus Sicht des Servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// ABAP IMPORTING: der Server liest den Wert.
    Import,
    /// ABAP EXPORTING: der Server schreibt den Wert.
    Export,
    /// ABAP CHANGING: der Server liest und schreibt den Wert.
    Changing,
}

impl Direction {
    fn code(self) -> u32 {
        match self {
            Direction::Import => 0x01,
            Direction::Export => 0x02,
            Direction::Changing => 0x03,
        }
    }
}

/// Beschreibung eines skalaren Parameters.
///
/// Die Längen entsprechen dem SDK: `nuc_length` in Bytes bei 1-Byte-Zeichen, `uc_length` in
/// Bytes bei 2-Byte-Zeichen (bei CHAR(n) also `2 * n`).
#[derive(Debug, Clone)]
pub struct ParamSpec {
    pub name: String,
    pub direction: Direction,
    pub typ: RfcType,
    pub nuc_length: u32,
    pub uc_length: u32,
    pub decimals: u32,
    pub optional: bool,
}

/// Fehler eines Server-Handlers. Wird an das Backend zurückgegeben.
#[derive(Debug)]
pub enum CallError {
    /// Der Baustein beendet sich mit dieser ABAP-Exception (`RAISING`).
    Exception(String),
    /// Der Aufruf scheitert mit SYSTEM_FAILURE; der Text geht an das Backend.
    Failure(String),
}

impl From<RfcError> for CallError {
    fn from(e: RfcError) -> Self {
        CallError::Failure(e.to_string())
    }
}

/// Der laufende Aufruf: Zugriff auf die Parameter des Bausteins.
pub struct ServerCall {
    fh: RFC_FUNCTION_HANDLE,
    fd: RFC_FUNCTION_DESC_HANDLE,
}

impl ServerCall {
    /// Liest einen Parameter (IMPORTING oder CHANGING).
    pub fn get(&self, name: &str) -> RfcResult<Value> {
        let desc = self.param_raw(name)?;
        read_field(self.fh, name, RfcType::from(desc.type_), desc.ucLength)
    }

    /// Schreibt einen Parameter (EXPORTING oder CHANGING).
    pub fn set<V: Into<Value>>(&self, name: &str, value: V) -> RfcResult<()> {
        let desc = self.param_raw(name)?;
        write_field(
            self.fh,
            name,
            RfcType::from(desc.type_),
            desc.ucLength,
            &value.into(),
        )
    }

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

type Handler = Arc<dyn Fn(&ServerCall) -> Result<(), CallError> + Send + Sync>;

/// Installierte Handler je Funktionsname. Wird vom Callback gelesen.
static HANDLERS: Mutex<BTreeMap<String, Handler>> = Mutex::new(BTreeMap::new());

/// Eigene Funktionsbeschreibung eines Servers. Sie muss so lange leben, wie der Baustein
/// installiert ist; der `Server` besitzt sie daher nach `install`.
pub struct ServerFunction {
    fd: RFC_FUNCTION_DESC_HANDLE,
    name: String,
}

impl ServerFunction {
    /// Leere Beschreibung für den Baustein `name`.
    pub fn new(name: &str) -> RfcResult<Self> {
        let upper = name.to_uppercase();
        let sap_name = SapString::from(upper.as_str());
        let mut ei = error_info();
        let fd = unsafe { RfcCreateFunctionDesc(sap_name.raw_pointer(), &mut ei) };
        let fd = check_ptr(fd, &ei, "RfcCreateFunctionDesc")?;
        Ok(Self { fd, name: upper })
    }

    /// Fügt einen skalaren Parameter hinzu.
    pub fn parameter(&mut self, spec: ParamSpec) -> RfcResult<&mut Self> {
        if !is_scalar(spec.typ) {
            return Err(RfcError::InvalidInput(format!(
                "Parameter {} vom Typ {:?}: Strukturen und Tabellen sind im Server noch nicht unterstützt",
                spec.name, spec.typ
            )));
        }
        let mut raw: RFC_PARAMETER_DESC = parameter_description();
        set_text(&mut raw.name, &spec.name.to_uppercase());
        raw.type_ = spec.typ.code() as _;
        raw.direction = spec.direction.code() as _;
        raw.nucLength = spec.nuc_length;
        raw.ucLength = spec.uc_length;
        raw.decimals = spec.decimals;
        raw.optional = spec.optional as _;

        let mut ei = error_info();
        let rc = unsafe { RfcAddParameter(self.fd, &raw, &mut ei) };
        if rc != _RFC_RC_RFC_OK || ei.code != _RFC_RC_RFC_OK {
            return Err(sdk_error(&ei));
        }
        Ok(self)
    }

    /// Deklariert eine ABAP-Exception, die der Baustein auslösen kann.
    pub fn exception(&mut self, key: &str) -> RfcResult<&mut Self> {
        let mut raw = RFC_EXCEPTION_DESC {
            key: [0; 128],
            message: [0; 512],
        };
        set_text(&mut raw.key, &key.to_uppercase());
        let mut ei = error_info();
        let rc = unsafe { RfcAddException(self.fd, &raw, &mut ei) };
        if rc != _RFC_RC_RFC_OK || ei.code != _RFC_RC_RFC_OK {
            return Err(sdk_error(&ei));
        }
        Ok(self)
    }

    /// Funktionsname in Großbuchstaben.
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl Drop for ServerFunction {
    fn drop(&mut self) {
        let mut ei = error_info();
        unsafe {
            RfcDestroyFunctionDesc(self.fd, &mut ei);
        }
    }
}

/// Ergebnis eines `listen`-Aufrufs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listened {
    /// Innerhalb der Wartezeit kam kein Aufruf.
    Timeout,
    /// Ein Aufruf wurde bearbeitet (auch wenn er mit Exception oder Fehler endete).
    Handled,
}

/// Ein am Gateway registrierter RFC-Server.
pub struct Server {
    cn: RFC_CONNECTION_HANDLE,
    functions: Vec<ServerFunction>,
}

impl Server {
    /// Meldet den Server an. `params` entspricht den Verbindungsparametern aus der
    /// sapnwrfc.ini, mindestens `program_id` sowie `gwhost` und `gwserv` (oder `dest`).
    pub fn register(params: &[(&str, &str)]) -> RfcResult<Self> {
        init_ini_path()?;
        if params.is_empty() {
            return Err(RfcError::InvalidInput(
                "keine Server-Parameter gesetzt (mindestens program_id)".to_string(),
            ));
        }
        let rfc_params: Vec<RfcParam> = params.iter().map(|&(n, v)| RfcParam::new(n, v)).collect();
        let ps: Vec<_RFC_CONNECTION_PARAMETER> = rfc_params
            .iter()
            .map(|x| _RFC_CONNECTION_PARAMETER {
                name: x.name().raw_pointer(),
                value: x.value().raw_pointer(),
            })
            .collect();

        let mut ei = error_info();
        let cn = unsafe { RfcRegisterServer(ps.as_ptr(), ps.len() as u32, &mut ei) };
        let cn = check_ptr(cn, &ei, "RfcRegisterServer")?;
        debug!("server registered with {} parameters", ps.len());
        Ok(Self {
            cn,
            functions: Vec::new(),
        })
    }

    /// Installiert einen Baustein mit seinem Handler. Ein zweiter Baustein mit demselben Namen
    /// wird abgelehnt.
    pub fn install<F>(&mut self, desc: ServerFunction, handler: F) -> RfcResult<()>
    where
        F: Fn(&ServerCall) -> Result<(), CallError> + Send + Sync + 'static,
    {
        if self.functions.iter().any(|f| f.name == desc.name) {
            return Err(RfcError::InvalidInput(format!(
                "Baustein {} ist bereits installiert",
                desc.name
            )));
        }
        {
            let mut handlers = lock(&HANDLERS)?;
            handlers.insert(desc.name.clone(), Arc::new(handler));
        }

        let mut ei = error_info();
        let rc = unsafe {
            RfcInstallServerFunction(std::ptr::null(), desc.fd, Some(dispatch), &mut ei)
        };
        if rc != _RFC_RC_RFC_OK || ei.code != _RFC_RC_RFC_OK {
            lock(&HANDLERS)?.remove(&desc.name);
            return Err(sdk_error(&ei));
        }
        trace!("installed server function {}", desc.name);
        // Die Beschreibung gehört jetzt dem Server; sie darf erst nach dem Deinstallieren
        // freigegeben werden.
        self.functions.push(desc);
        Ok(())
    }

    /// Wartet bis zu `timeout_secs` Sekunden auf einen Aufruf und bearbeitet ihn.
    ///
    /// Gibt `Err` zurück, wenn die Verbindung zum Gateway verloren ging. Dann muss der
    /// Server über `register` neu angemeldet werden.
    pub fn listen(&self, timeout_secs: u32) -> RfcResult<Listened> {
        let mut ei = error_info();
        let rc = unsafe { RfcListenAndDispatch(self.cn, timeout_secs as i32, &mut ei) };
        match rc {
            _RFC_RC_RFC_RETRY => Ok(Listened::Timeout),
            _RFC_RC_RFC_OK
            | _RFC_RC_RFC_ABAP_EXCEPTION
            | _RFC_RC_RFC_ABAP_MESSAGE
            | _RFC_RC_RFC_EXTERNAL_FAILURE => Ok(Listened::Handled),
            _ => Err(sdk_error(&ei)),
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // Erst deinstallieren, dann Handler entfernen, dann die Verbindung schließen.
        for f in &self.functions {
            let mut ei = error_info();
            unsafe {
                RfcInstallServerFunction(std::ptr::null(), f.fd, None, &mut ei);
            }
            if let Ok(mut handlers) = lock(&HANDLERS) {
                handlers.remove(&f.name);
            }
        }
        let mut ei = error_info();
        unsafe {
            RfcCloseConnection(self.cn, &mut ei);
        }
        trace!("server closed");
    }
}

/// C-Callback des SDK. Fängt Panics ab, weil sie nicht über die FFI-Grenze laufen dürfen.
unsafe extern "C" fn dispatch(
    _rfc: RFC_CONNECTION_HANDLE,
    fh: RFC_FUNCTION_HANDLE,
    ei: *mut RFC_ERROR_INFO,
) -> RFC_RC {
    let outcome = catch_unwind(AssertUnwindSafe(|| run_handler(fh)));
    let err = match outcome {
        Ok(Ok(())) => return _RFC_RC_RFC_OK,
        Ok(Err(e)) => e,
        Err(_) => CallError::Failure("Panic im Server-Handler".to_string()),
    };
    let rc = match &err {
        CallError::Exception(_) => _RFC_RC_RFC_ABAP_EXCEPTION,
        CallError::Failure(_) => _RFC_RC_RFC_EXTERNAL_FAILURE,
    };
    if !ei.is_null() {
        let info = &mut *ei;
        info.code = rc;
        match &err {
            CallError::Exception(key) => set_text(&mut info.key, key),
            CallError::Failure(msg) => set_text(&mut info.message, msg),
        }
    }
    rc
}

fn run_handler(fh: RFC_FUNCTION_HANDLE) -> Result<(), CallError> {
    let mut ei = error_info();
    let fd = unsafe { RfcDescribeFunction(fh, &mut ei) };
    if fd.is_null() {
        return Err(CallError::Failure("Funktionsbeschreibung fehlt".to_string()));
    }
    let mut buf = [0u16; 31];
    let mut ei = error_info();
    let rc = unsafe { RfcGetFunctionName(fd, buf.as_mut_ptr() as _, &mut ei) };
    if rc != _RFC_RC_RFC_OK {
        return Err(CallError::Failure("Funktionsname nicht lesbar".to_string()));
    }
    let name = String::from(&SapString::from(buf.as_slice()));

    let handler = {
        let handlers = lock(&HANDLERS).map_err(|e| CallError::Failure(e.to_string()))?;
        handlers
            .get(&name)
            .cloned()
            .ok_or_else(|| CallError::Failure(format!("kein Handler für {name}")))?
    };
    handler(&ServerCall { fh, fd })
}

fn is_scalar(t: RfcType) -> bool {
    !matches!(t, RfcType::Structure | RfcType::Table | RfcType::Unknown(_))
}

/// Schreibt Text als nullterminierte UTF-16-Folge in einen festen Puffer. Zu lange Texte
/// werden abgeschnitten.
fn set_text(buf: &mut [SAP_UC], text: &str) {
    let units: Vec<u16> = text.encode_utf16().collect();
    let n = units.len().min(buf.len().saturating_sub(1));
    for (dst, src) in buf.iter_mut().zip(units.iter().take(n)) {
        *dst = *src as SAP_UC;
    }
    if let Some(end) = buf.get_mut(n) {
        *end = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_text_terminates_and_truncates() {
        let mut buf = [9u16; 4];
        set_text(&mut buf, "ABCDEF");
        assert_eq!(buf, [b'A' as u16, b'B' as u16, b'C' as u16, 0]);
        let mut buf = [9u16; 8];
        set_text(&mut buf, "OK");
        assert_eq!(&buf[..3], &[b'O' as u16, b'K' as u16, 0]);
    }

    #[test]
    fn only_scalar_parameters_are_accepted() {
        assert!(is_scalar(RfcType::Int));
        assert!(is_scalar(RfcType::Char));
        assert!(!is_scalar(RfcType::Structure));
        assert!(!is_scalar(RfcType::Table));
    }

    #[test]
    fn function_description_keeps_parameters_and_exceptions() {
        let mut f = ServerFunction::new("zrfc_test_echo").unwrap();
        assert_eq!(f.name(), "ZRFC_TEST_ECHO");
        f.parameter(ParamSpec {
            name: "iv_text".into(),
            direction: Direction::Import,
            typ: RfcType::Char,
            nuc_length: 10,
            uc_length: 20,
            decimals: 0,
            optional: false,
        })
        .unwrap()
        .parameter(ParamSpec {
            name: "ev_length".into(),
            direction: Direction::Export,
            typ: RfcType::Int,
            nuc_length: 4,
            uc_length: 4,
            decimals: 0,
            optional: false,
        })
        .unwrap()
        .exception("TOO_LONG")
        .unwrap();

        let mut count = 0u32;
        let mut ei = error_info();
        let rc = unsafe { crate::librfc::RfcGetParameterCount(f.fd, &mut count, &mut ei) };
        assert_eq!(rc, _RFC_RC_RFC_OK);
        assert_eq!(count, 2);

        let mut raw = parameter_description();
        let mut ei = error_info();
        let rc = unsafe {
            RfcGetParameterDescByName(
                f.fd,
                SapString::from("IV_TEXT").raw_pointer(),
                &mut raw,
                &mut ei,
            )
        };
        assert_eq!(rc, _RFC_RC_RFC_OK);
        assert_eq!(RfcType::from(raw.type_), RfcType::Char);
        assert_eq!(raw.ucLength, 20);
    }

    #[test]
    fn structure_parameters_are_rejected() {
        let mut f = ServerFunction::new("ZRFC_TEST_STRUCT").unwrap();
        let err = f
            .parameter(ParamSpec {
                name: "IS_ROW".into(),
                direction: Direction::Import,
                typ: RfcType::Structure,
                nuc_length: 0,
                uc_length: 0,
                decimals: 0,
                optional: false,
            })
            .err()
            .expect("Struktur muss abgelehnt werden");
        assert!(matches!(err, RfcError::InvalidInput(_)));
    }
}
