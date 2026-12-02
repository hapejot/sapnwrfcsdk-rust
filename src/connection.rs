use log::trace;

use crate::{
    check_ptr, check_rc,
    error::RfcError,
    error_info,
    function::Function,
    librfc::{
        RfcCloseConnection, RfcCreateFunction, RfcGetFunctionDesc, RfcOpenConnection,
        RfcSetIniPath, RFC_CONNECTION_HANDLE, _RFC_CONNECTION_PARAMETER,
    },
    lock,
    metadata::InterfaceDeclaration,
    rfc_param::RfcParam,
    string::SapString,
    value::Value,
    RfcResult, CONNECT_COUNT, INI_PATH_INITIALIZED,
};

fn text_value(value: Value) -> RfcResult<String> {
    match value {
        Value::String(s) => Ok(String::from(&s)),
        other => Err(RfcError::Internal(format!(
            "erwartet Text, erhalten {}",
            other.kind()
        ))),
    }
}

pub struct Connection {
    cn: RFC_CONNECTION_HANDLE,
    params: Vec<RfcParam>,
}

impl Default for Connection {
    fn default() -> Self {
        Self::new()
    }
}

impl Connection {
    /// Creates a new `Connection` with no parameters and no open connection handle.
    pub fn new() -> Self {
        Self {
            params: Vec::new(),
            cn: std::ptr::null_mut(),
        }
    }

    /// Returns `true` if a connection handle is held (i.e. `connect` succeeded).
    pub fn is_connected(&self) -> bool {
        !self.cn.is_null()
    }

    /// Setzt einen beliebigen Verbindungsparameter, z. B. `ashost`, `sysnr`, `client`, `user`,
    /// `lang`, `gwhost`, `gwserv`, `program_id`. Die Namen entsprechen sapnwrfc.ini.
    /// Ein Parameter, der mehrfach gesetzt wird, bleibt in der Reihenfolge der Aufrufe erhalten.
    pub fn param(mut self, name: &str, value: &str) -> Self {
        self.params.push(RfcParam::new(name, value));
        self
    }

    /// Setzt das SAP-Ziel (`dest`) aus der sapnwrfc.ini bzw. der RFC_INI-Konfiguration.
    pub fn destination(self, arg: &str) -> Self {
        self.param("dest", arg)
    }

    /// Returns a vector of parameter names for the connection.
    pub fn get_params(&self) -> Vec<SapString> {
        self.params.iter().map(|x| x.name().clone()).collect()
    }

    /// Opens the connection to the SAP system using the configured parameters.
    /// # Errors
    /// * `InvalidInput`, wenn keine Parameter gesetzt wurden.
    /// * `Sdk`, wenn der INI-Pfad nicht gesetzt oder der Logon abgelehnt wird.
    pub fn connect(mut self) -> RfcResult<Self> {
        // RFC_INI-Pfad nur einmal setzen, wenn die Umgebungsvariable gesetzt ist.
        {
            let mut ini_initialized = lock(&INI_PATH_INITIALIZED)?;
            if !*ini_initialized {
                if let Ok(rfc_ini_path) = std::env::var("RFC_INI") {
                    let ini_path = SapString::from(rfc_ini_path);
                    let mut ei = error_info();
                    let rc = unsafe { RfcSetIniPath(ini_path.raw_pointer(), &mut ei) };
                    check_rc(rc, &ei)?;
                    trace!("RFC INI path set to: {:?}", ini_path);
                }
                *ini_initialized = true;
            }
        }

        if self.params.is_empty() {
            return Err(RfcError::InvalidInput(
                "keine Verbindungsparameter gesetzt (z. B. destination(...) aufrufen)".to_string(),
            ));
        }

        let mut count = lock(&CONNECT_COUNT)?;
        let ps = self
            .params
            .iter()
            .map(|x| _RFC_CONNECTION_PARAMETER {
                name: x.name().raw_pointer(),
                value: x.value().raw_pointer(),
            })
            .collect::<Vec<_RFC_CONNECTION_PARAMETER>>()
            .into_boxed_slice();
        trace!("parameter count: {}", ps.len());

        let mut ei = error_info();
        let cn = unsafe { RfcOpenConnection(ps.as_ptr(), ps.len() as u32, &mut ei) };
        let cn = check_ptr(cn, &ei, "RfcOpenConnection")?;
        self.cn = cn;
        *count += 1;
        trace!("open -> {} connections", *count);
        Ok(self)
    }

    /// Erzeugt einen Aufruf-Handle für eine Funktion. Die Funktion borgt die Verbindung:
    /// sie kann nicht länger leben als die Verbindung.
    /// # Errors
    /// * `InvalidInput`, wenn die Verbindung nicht geöffnet ist.
    /// * `Sdk`, wenn die Funktion nicht existiert oder nicht angelegt werden kann.
    pub fn function(&self, arg: &str) -> RfcResult<Function<'_>> {
        if !self.is_connected() {
            return Err(RfcError::InvalidInput(
                "Verbindung ist nicht geöffnet (connect() aufrufen)".to_string(),
            ));
        }
        let name = SapString::from(arg);

        let mut ei = error_info();
        let fd = unsafe { RfcGetFunctionDesc(self.cn, name.raw_pointer(), &mut ei) };
        let fd = check_ptr(fd, &ei, "RfcGetFunctionDesc")?;

        let mut ei = error_info();
        let fh = unsafe { RfcCreateFunction(fd, &mut ei) };
        let fh = check_ptr(fh, &ei, "RfcCreateFunction")?;

        Function::new(self, fh, fd)
    }

    /// Funktionsgruppe eines Bausteins, ermittelt über RFC_FUNCTION_SEARCH (exakter Name).
    /// `None`, wenn der Baustein in diesem System nicht gefunden wird.
    pub fn function_group(&self, name: &str) -> RfcResult<Option<String>> {
        let wanted = name.to_uppercase();
        let search = self.function("RFC_FUNCTION_SEARCH")?;
        search.set("FUNCNAME", wanted.as_str())?;
        search.execute()?;

        let Value::Table(functions) = search.get("FUNCTIONS")? else {
            return Err(RfcError::Internal("FUNCTIONS ist keine Tabelle".to_string()));
        };
        for row in &functions {
            if let Value::Structure(s) = row {
                if text_value(s.get("FUNCNAME")?)? == wanted {
                    return Ok(Some(text_value(s.get("GROUPNAME")?)?));
                }
            }
        }
        Ok(None)
    }

    /// Komplette Schnittstelle eines Bausteins, inklusive Funktionsgruppe.
    pub fn interface(&self, name: &str) -> RfcResult<InterfaceDeclaration> {
        let function = self.function(name)?;
        let mut declaration = function.interface()?;
        declaration.group = self.function_group(&declaration.name)?;
        Ok(declaration)
    }

    pub(crate) fn handle(&self) -> RFC_CONNECTION_HANDLE {
        self.cn
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        if self.is_connected() {
            trace!("closing connection");
            if let Ok(mut count) = lock(&CONNECT_COUNT) {
                let mut ei = error_info();
                unsafe {
                    RfcCloseConnection(self.cn, &mut ei);
                }
                *count -= 1;
                trace!("close -> {} connections", *count);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Connection;

    #[test]
    fn params_are_collected_in_order() {
        let c = Connection::new()
            .param("ashost", "host.example")
            .param("sysnr", "00")
            .destination("dev");
        let names: Vec<String> = c.get_params().iter().map(String::from).collect();
        assert_eq!(names, ["ashost", "sysnr", "dest"]);
        assert!(!c.is_connected());
    }

    #[test]
    fn function_requires_open_connection() {
        let c = Connection::new().destination("dev");
        assert!(c.function("RFC_SYSTEM_INFO").is_err());
    }
}
