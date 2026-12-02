use log::trace;
use serde::{ser::SerializeMap, Serialize};

use crate::{
    check_ptr, check_rc,
    error_info,
    field::{read_field, write_field},
    field_descriptor,
    librfc::{
        RfcCreateStructure, RfcDescribeType, RfcDestroyStructure, RfcGetFieldCount,
        RfcGetFieldDescByIndex, RfcGetFieldDescByName, RFC_FIELD_DESC, RFC_STRUCTURE_HANDLE,
        RFC_TYPE_DESC_HANDLE,
    },
    string::SapString,
    types::RfcType,
    value::Value,
    RfcResult,
};

pub struct SapStructure {
    handle: RFC_STRUCTURE_HANDLE,
    dependent: bool,
    fields: Vec<String>,
}

impl Drop for SapStructure {
    fn drop(&mut self) {
        if !self.dependent {
            let mut ei = error_info();
            unsafe {
                RfcDestroyStructure(self.handle, &mut ei);
            }
        }
    }
}

impl Serialize for SapStructure {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        trace!("serializing structure");
        let mut map = serializer.serialize_map(Some(self.fields.len()))?;
        for field in &self.fields {
            trace!("serializing field: {field}");
            let value = self.get(field.as_str()).map_err(serde::ser::Error::custom)?;
            map.serialize_entry(field, &value)?;
        }
        trace!("serializing structure done");
        map.end()
    }
}

impl SapStructure {
    pub fn new(handle: RFC_STRUCTURE_HANDLE, dependent: bool) -> RfcResult<Self> {
        let mut ei = error_info();
        let mut count: u32 = 0;
        let mut fields = vec![];

        let type_handle = unsafe { RfcDescribeType(handle, &mut ei) };
        check_ptr(type_handle, &ei, "RfcDescribeType")?;
        let rc = unsafe { RfcGetFieldCount(type_handle, &mut count, &mut ei) };
        check_rc(rc, &ei)?;

        for idx in 0..count {
            let mut field_descr = field_descriptor();
            let mut ei = error_info();
            let rc = unsafe { RfcGetFieldDescByIndex(type_handle, idx, &mut field_descr, &mut ei) };
            check_rc(rc, &ei)?;
            fields.push(String::from(&SapString::from(field_descr.name.as_slice())));
        }

        Ok(Self {
            handle,
            dependent,
            fields,
        })
    }

    /// Beschreibung eines Feldes anhand des Namens.
    fn field_desc(&self, name: &str) -> RfcResult<RFC_FIELD_DESC> {
        let sap_name = SapString::from(name);

        let mut ei = error_info();
        let type_handle = unsafe { RfcDescribeType(self.handle, &mut ei) };
        let type_handle = check_ptr(type_handle, &ei, "RfcDescribeType")?;

        let mut field_descr = field_descriptor();
        let mut ei = error_info();
        let rc = unsafe {
            RfcGetFieldDescByName(type_handle, sap_name.raw_pointer(), &mut field_descr, &mut ei)
        };
        check_rc(rc, &ei)?;
        Ok(field_descr)
    }

    /// Setzt ein Feld. Der Wert wird anhand des Feldtyps umgesetzt.
    pub fn set<V>(&self, name: &str, value: V) -> RfcResult<()>
    where
        V: Into<Value>,
    {
        let desc = self.field_desc(name)?;
        write_field(
            self.handle,
            name,
            RfcType::from(desc.type_),
            desc.ucLength,
            &value.into(),
        )
    }

    /// Liest ein Feld. Strukturen und Tabellen werden als eigene Werte zurückgegeben.
    pub fn get<S>(&self, name: S) -> RfcResult<Value>
    where
        S: Into<String>,
    {
        let name: String = name.into();
        trace!("reading field {name}");
        let desc = self.field_desc(&name)?;
        read_field(self.handle, &name, RfcType::from(desc.type_), desc.ucLength)
    }

    /// Erzeugt eine eigenständige Struktur (wird beim Drop zerstört) zu einem Typ-Handle.
    pub fn from_type(type_handle: RFC_TYPE_DESC_HANDLE) -> RfcResult<Self> {
        trace!("creating structure from type handle");
        let mut ei = error_info();
        let struct_handle = unsafe { RfcCreateStructure(type_handle, &mut ei) };
        let struct_handle = check_ptr(struct_handle, &ei, "RfcCreateStructure")?;
        Self::new(struct_handle, false)
    }

    pub fn handle(&self) -> RFC_STRUCTURE_HANDLE {
        self.handle
    }
}

impl std::fmt::Debug for SapStructure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut dbg = f.debug_struct("SapStructure");
        dbg.field("handle", &self.handle);
        for name in &self.fields {
            match self.get(name.as_str()) {
                Ok(value) => dbg.field(name.as_str(), &value),
                Err(e) => dbg.field(name.as_str(), &format!("<error: {e}>")),
            };
        }
        dbg.finish()
    }
}
