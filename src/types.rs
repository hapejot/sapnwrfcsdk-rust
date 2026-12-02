use serde::{Serialize, Serializer};

use crate::librfc::{
    _RFCTYPE_RFCTYPE_BCD, _RFCTYPE_RFCTYPE_BYTE, _RFCTYPE_RFCTYPE_CHAR, _RFCTYPE_RFCTYPE_DATE,
    _RFCTYPE_RFCTYPE_DECF16, _RFCTYPE_RFCTYPE_DECF34, _RFCTYPE_RFCTYPE_FLOAT,
    _RFCTYPE_RFCTYPE_INT, _RFCTYPE_RFCTYPE_INT1, _RFCTYPE_RFCTYPE_INT2, _RFCTYPE_RFCTYPE_INT8,
    _RFCTYPE_RFCTYPE_NUM, _RFCTYPE_RFCTYPE_STRING, _RFCTYPE_RFCTYPE_STRUCTURE,
    _RFCTYPE_RFCTYPE_TABLE, _RFCTYPE_RFCTYPE_TIME, _RFCTYPE_RFCTYPE_XSTRING,
};

/// ABAP-Datentyp eines Feldes oder Parameters (RFCTYPE).
///
/// Unbekannte Codes bleiben als `Unknown(code)` erhalten, statt in ein Enum umgewandelt zu werden,
/// das diesen Wert nicht darstellen kann.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RfcType {
    Char,
    Date,
    Time,
    Byte,
    Bcd,
    Num,
    Float,
    Int1,
    Int2,
    Int,
    Int8,
    String,
    XString,
    Structure,
    Table,
    DecF16,
    DecF34,
    Unknown(i32),
}

impl RfcType {
    /// Numerischer RFCTYPE-Code des SDK.
    pub fn code(self) -> i32 {
        match self {
            RfcType::Char => _RFCTYPE_RFCTYPE_CHAR,
            RfcType::Date => _RFCTYPE_RFCTYPE_DATE,
            RfcType::Time => _RFCTYPE_RFCTYPE_TIME,
            RfcType::Byte => _RFCTYPE_RFCTYPE_BYTE,
            RfcType::Bcd => _RFCTYPE_RFCTYPE_BCD,
            RfcType::Num => _RFCTYPE_RFCTYPE_NUM,
            RfcType::Float => _RFCTYPE_RFCTYPE_FLOAT,
            RfcType::Int1 => _RFCTYPE_RFCTYPE_INT1,
            RfcType::Int2 => _RFCTYPE_RFCTYPE_INT2,
            RfcType::Int => _RFCTYPE_RFCTYPE_INT,
            RfcType::Int8 => _RFCTYPE_RFCTYPE_INT8,
            RfcType::String => _RFCTYPE_RFCTYPE_STRING,
            RfcType::XString => _RFCTYPE_RFCTYPE_XSTRING,
            RfcType::Structure => _RFCTYPE_RFCTYPE_STRUCTURE,
            RfcType::Table => _RFCTYPE_RFCTYPE_TABLE,
            RfcType::DecF16 => _RFCTYPE_RFCTYPE_DECF16,
            RfcType::DecF34 => _RFCTYPE_RFCTYPE_DECF34,
            RfcType::Unknown(code) => code,
        }
    }

    /// ABAP-Name des Typs, z. B. `"CHAR"` oder `"XSTRING"`.
    pub fn name(self) -> &'static str {
        match self {
            RfcType::Char => "CHAR",
            RfcType::Date => "DATE",
            RfcType::Time => "TIME",
            RfcType::Byte => "BYTE",
            RfcType::Bcd => "BCD",
            RfcType::Num => "NUM",
            RfcType::Float => "FLOAT",
            RfcType::Int1 => "INT1",
            RfcType::Int2 => "INT2",
            RfcType::Int => "INT",
            RfcType::Int8 => "INT8",
            RfcType::String => "STRING",
            RfcType::XString => "XSTRING",
            RfcType::Structure => "STRUCTURE",
            RfcType::Table => "TABLE",
            RfcType::DecF16 => "DECF16",
            RfcType::DecF34 => "DECF34",
            RfcType::Unknown(_) => "UNKNOWN",
        }
    }
}

impl From<i32> for RfcType {
    fn from(value: i32) -> Self {
        match value {
            _RFCTYPE_RFCTYPE_CHAR => RfcType::Char,
            _RFCTYPE_RFCTYPE_DATE => RfcType::Date,
            _RFCTYPE_RFCTYPE_TIME => RfcType::Time,
            _RFCTYPE_RFCTYPE_BYTE => RfcType::Byte,
            _RFCTYPE_RFCTYPE_BCD => RfcType::Bcd,
            _RFCTYPE_RFCTYPE_NUM => RfcType::Num,
            _RFCTYPE_RFCTYPE_FLOAT => RfcType::Float,
            _RFCTYPE_RFCTYPE_INT1 => RfcType::Int1,
            _RFCTYPE_RFCTYPE_INT2 => RfcType::Int2,
            _RFCTYPE_RFCTYPE_INT => RfcType::Int,
            _RFCTYPE_RFCTYPE_INT8 => RfcType::Int8,
            _RFCTYPE_RFCTYPE_STRING => RfcType::String,
            _RFCTYPE_RFCTYPE_XSTRING => RfcType::XString,
            _RFCTYPE_RFCTYPE_STRUCTURE => RfcType::Structure,
            _RFCTYPE_RFCTYPE_TABLE => RfcType::Table,
            _RFCTYPE_RFCTYPE_DECF16 => RfcType::DecF16,
            _RFCTYPE_RFCTYPE_DECF34 => RfcType::DecF34,
            other => RfcType::Unknown(other),
        }
    }
}

impl Serialize for RfcType {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::RfcType;

    #[test]
    fn known_codes_roundtrip() {
        for t in [
            RfcType::Char,
            RfcType::Date,
            RfcType::Time,
            RfcType::Byte,
            RfcType::Bcd,
            RfcType::Num,
            RfcType::Float,
            RfcType::Int1,
            RfcType::Int2,
            RfcType::Int,
            RfcType::Int8,
            RfcType::String,
            RfcType::XString,
            RfcType::Structure,
            RfcType::Table,
            RfcType::DecF16,
            RfcType::DecF34,
        ] {
            assert_eq!(RfcType::from(t.code()), t, "{}", t.name());
        }
    }

    #[test]
    fn unknown_sap_type_is_not_ub() {
        assert_eq!(RfcType::from(0), RfcType::Char);
        assert_eq!(RfcType::from(30), RfcType::XString);
        assert_eq!(RfcType::from(9999), RfcType::Unknown(9999));
        assert_eq!(RfcType::from(-1), RfcType::Unknown(-1));
        assert_eq!(RfcType::Unknown(9999).name(), "UNKNOWN");
    }

    #[test]
    fn names_are_abap_names() {
        assert_eq!(RfcType::XString.name(), "XSTRING");
        assert_eq!(RfcType::Int8.name(), "INT8");
    }
}
