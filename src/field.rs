//! Gemeinsame Lese- und Schreiblogik für Felder aller Datencontainer (Funktion, Struktur,
//! Tabellenzeile). Funktionsparameter und Strukturfelder nutzen denselben Pfad.

use log::trace;

use crate::{
    check_ptr, check_rc,
    error::RfcError,
    error_info, field_descriptor, json_kind,
    librfc::{
        RfcAppendNewRow, RfcCreateStructure, RfcCreateTable, RfcDestroyStructure, RfcDestroyTable,
        RfcGetBytes, RfcGetChars, RfcGetDate, RfcGetFieldCount, RfcGetFieldDescByIndex,
        RfcGetFloat, RfcGetInt, RfcGetInt1, RfcGetInt2, RfcGetInt8, RfcGetNum, RfcGetString,
        RfcGetStringLength, RfcGetStructure, RfcGetTable, RfcGetTime, RfcGetXString, RfcSetBytes,
        RfcSetChars, RfcSetDate, RfcSetFloat, RfcSetInt, RfcSetInt1, RfcSetInt2, RfcSetInt8,
        RfcSetNum, RfcSetStructure, RfcSetTable, RfcSetTime, RfcSetXString, DATA_CONTAINER_HANDLE,
        RFC_INT, RFC_INT1, RFC_INT2, RFC_INT8, RFC_FLOAT, RFC_RC, RFC_TYPE_DESC_HANDLE, SAP_UC,
    },
    string::SapString,
    structure::SapStructure,
    table::SapTable,
    types::RfcType,
    value::Value,
    RfcResult,
};

/// Liest ein Feld `name` aus dem Container `c`. `uc_length` ist die Feldlänge in der
/// 2-Byte-Darstellung (`ucLength` des SDK).
pub(crate) fn read_field(
    c: DATA_CONTAINER_HANDLE,
    name: &str,
    typ: RfcType,
    uc_length: u32,
) -> RfcResult<Value> {
    let sap_name = SapString::from(name);
    let n = sap_name.raw_pointer();
    match typ {
        RfcType::Char => {
            let chars = char_count(uc_length);
            let mut buf = vec![0 as SAP_UC; chars as usize + 1];
            let mut ei = error_info();
            let rc = unsafe { RfcGetChars(c, n, buf.as_mut_ptr(), chars, &mut ei) };
            check_rc(rc, &ei)?;
            Ok(Value::String(SapString::from(buf.as_slice())))
        }
        RfcType::Date => {
            let mut buf = [0 as SAP_UC; 8];
            let mut ei = error_info();
            let rc = unsafe { RfcGetDate(c, n, buf.as_mut_ptr(), &mut ei) };
            check_rc(rc, &ei)?;
            Ok(Value::String(SapString::from(buf.as_slice())))
        }
        RfcType::Time => {
            let mut buf = [0 as SAP_UC; 6];
            let mut ei = error_info();
            let rc = unsafe { RfcGetTime(c, n, buf.as_mut_ptr(), &mut ei) };
            check_rc(rc, &ei)?;
            Ok(Value::String(SapString::from(buf.as_slice())))
        }
        RfcType::Num => {
            let chars = char_count(uc_length);
            let mut buf = vec![0 as SAP_UC; chars as usize + 1];
            let mut ei = error_info();
            let rc = unsafe { RfcGetNum(c, n, buf.as_mut_ptr(), chars, &mut ei) };
            check_rc(rc, &ei)?;
            Ok(Value::String(SapString::from(buf.as_slice())))
        }
        RfcType::Bcd => {
            // Gepackte Zahlen werden als Text geliefert, wie bisher.
            let mut buf = vec![0 as SAP_UC; uc_length as usize + 3];
            let mut ei = error_info();
            let len = buf.len() as u32;
            let rc = unsafe { RfcGetChars(c, n, buf.as_mut_ptr(), len, &mut ei) };
            check_rc(rc, &ei)?;
            Ok(Value::String(SapString::from(buf.as_slice())))
        }
        RfcType::Byte => {
            let mut buf = vec![0u8; uc_length as usize + 1];
            let mut ei = error_info();
            let rc = unsafe { RfcGetBytes(c, n, buf.as_mut_ptr(), uc_length, &mut ei) };
            check_rc(rc, &ei)?;
            buf.truncate(uc_length as usize);
            Ok(Value::String(SapString::from(hex_encode(&buf))))
        }
        RfcType::Int1 => {
            let mut v: RFC_INT1 = 0;
            let mut ei = error_info();
            let rc = unsafe { RfcGetInt1(c, n, &mut v, &mut ei) };
            check_rc(rc, &ei)?;
            Ok(Value::Int(v as i64))
        }
        RfcType::Int2 => {
            let mut v: RFC_INT2 = 0;
            let mut ei = error_info();
            let rc = unsafe { RfcGetInt2(c, n, &mut v, &mut ei) };
            check_rc(rc, &ei)?;
            Ok(Value::Int(v as i64))
        }
        RfcType::Int => {
            let mut v: RFC_INT = 0;
            let mut ei = error_info();
            let rc = unsafe { RfcGetInt(c, n, &mut v, &mut ei) };
            check_rc(rc, &ei)?;
            Ok(Value::Int(v as i64))
        }
        RfcType::Int8 => {
            let mut v: RFC_INT8 = 0;
            let mut ei = error_info();
            let rc = unsafe { RfcGetInt8(c, n, &mut v, &mut ei) };
            check_rc(rc, &ei)?;
            Ok(Value::Int(v))
        }
        RfcType::Float => {
            let mut v: RFC_FLOAT = 0.0;
            let mut ei = error_info();
            let rc = unsafe { RfcGetFloat(c, n, &mut v, &mut ei) };
            check_rc(rc, &ei)?;
            Ok(Value::Float(v))
        }
        RfcType::String => {
            // Zweistufig: erst die Länge ermitteln, dann mit passendem Puffer lesen.
            // Die Längenabfrage liefert bei kleinem Puffer einen Rückgabewert, den wir
            // ignorieren; entscheidend ist `strlen`.
            let mut strlen = 0u32;
            let mut probe = [0 as SAP_UC; 5];
            let mut ei = error_info();
            let _ = unsafe {
                RfcGetString(c, n, probe.as_mut_ptr(), probe.len() as u32, &mut strlen, &mut ei)
            };

            let mut buf = vec![0 as SAP_UC; strlen as usize + 1];
            let mut ei = error_info();
            let rc = unsafe {
                RfcGetString(c, n, buf.as_mut_ptr(), buf.len() as u32, std::ptr::null_mut(), &mut ei)
            };
            check_rc(rc, &ei)?;
            Ok(Value::String(SapString::from(buf.as_slice())))
        }
        RfcType::XString => {
            let mut length: u32 = 0;
            let mut ei = error_info();
            let rc = unsafe { RfcGetStringLength(c, n, &mut length, &mut ei) };
            check_rc(rc, &ei)?;
            let mut buf = vec![0u8; length as usize];
            let mut read: u32 = 0;
            let mut ei = error_info();
            let rc = unsafe {
                RfcGetXString(c, n, buf.as_mut_ptr(), buf.len() as u32, &mut read, &mut ei)
            };
            check_rc(rc, &ei)?;
            buf.truncate(read as usize);
            Ok(Value::String(SapString::from(xstring_to_string(buf).as_str())))
        }
        RfcType::Structure => {
            let mut handle = std::ptr::null_mut();
            let mut ei = error_info();
            let rc = unsafe { RfcGetStructure(c, n, &mut handle, &mut ei) };
            check_rc(rc, &ei)?;
            Ok(Value::Structure(SapStructure::new(handle, true)?))
        }
        RfcType::Table => {
            let mut handle = std::ptr::null_mut();
            let mut ei = error_info();
            let rc = unsafe { RfcGetTable(c, n, &mut handle, &mut ei) };
            check_rc(rc, &ei)?;
            Ok(Value::Table(SapTable::new(handle, true)))
        }
        RfcType::DecF16 | RfcType::DecF34 | RfcType::Unknown(_) => Err(RfcError::UnsupportedType {
            name: name.to_string(),
            type_code: typ.code(),
        }),
    }
}

/// Schreibt einen skalaren Wert in das Feld `name` des Containers `c`.
/// Strukturen und Tabellen werden nicht hier geschrieben, sondern über JSON
/// (`set_structure_from_type_handle` / `set_table_from_type_handle`).
pub(crate) fn write_field(
    c: DATA_CONTAINER_HANDLE,
    name: &str,
    typ: RfcType,
    uc_length: u32,
    value: &Value,
) -> RfcResult<()> {
    let sap_name = SapString::from(name);
    let n = sap_name.raw_pointer();
    let mut ei = error_info();
    let mismatch = |expected: &'static str| RfcError::TypeMismatch {
        name: name.to_string(),
        expected,
        found: value.kind(),
    };

    let rc: RFC_RC = match typ {
        RfcType::Char | RfcType::String => {
            let Value::String(s) = value else {
                return Err(mismatch("string"));
            };
            unsafe { RfcSetChars(c, n, s.raw_pointer(), s.len() as u32, &mut ei) }
        }
        RfcType::XString => {
            let Value::String(s) = value else {
                return Err(mismatch("string"));
            };
            let bytes = s.to_string_exact().into_bytes();
            unsafe { RfcSetXString(c, n, bytes.as_ptr(), bytes.len() as u32, &mut ei) }
        }
        RfcType::Int1 => {
            let v = expect_int(name, value)?;
            let v = u8::try_from(v).map_err(|_| out_of_range(name, v, typ))?;
            unsafe { RfcSetInt1(c, n, v, &mut ei) }
        }
        RfcType::Int2 => {
            let v = expect_int(name, value)?;
            let v = i16::try_from(v).map_err(|_| out_of_range(name, v, typ))?;
            unsafe { RfcSetInt2(c, n, v, &mut ei) }
        }
        RfcType::Int => {
            let v = expect_int(name, value)?;
            let v = i32::try_from(v).map_err(|_| out_of_range(name, v, typ))?;
            unsafe { RfcSetInt(c, n, v as RFC_INT, &mut ei) }
        }
        RfcType::Int8 => {
            let v = expect_int(name, value)?;
            unsafe { RfcSetInt8(c, n, v, &mut ei) }
        }
        RfcType::Float => {
            let f: RFC_FLOAT = match value {
                Value::Float(f) => *f,
                Value::Int(i) => *i as RFC_FLOAT,
                _ => return Err(mismatch("number")),
            };
            unsafe { RfcSetFloat(c, n, f, &mut ei) }
        }
        RfcType::Num => {
            let Value::String(s) = value else {
                return Err(mismatch("string"));
            };
            let chars = char_count(uc_length);
            let units = numeric_units(&s.to_string_exact(), chars).ok_or_else(|| {
                RfcError::InvalidInput(format!(
                    "{name}: kein numerischer Wert mit höchstens {chars} Stellen"
                ))
            })?;
            unsafe { RfcSetNum(c, n, units.as_ptr(), units.len() as u32, &mut ei) }
        }
        RfcType::Date => {
            let Value::String(s) = value else {
                return Err(mismatch("string"));
            };
            let units = fixed_units(&s.to_string_exact(), 8).ok_or_else(|| {
                RfcError::InvalidInput(format!("{name}: Datum muss 8 Zeichen lang sein (YYYYMMDD)"))
            })?;
            unsafe { RfcSetDate(c, n, units.as_ptr(), &mut ei) }
        }
        RfcType::Time => {
            let Value::String(s) = value else {
                return Err(mismatch("string"));
            };
            let units = fixed_units(&s.to_string_exact(), 6).ok_or_else(|| {
                RfcError::InvalidInput(format!("{name}: Zeit muss 6 Zeichen lang sein (HHMMSS)"))
            })?;
            unsafe { RfcSetTime(c, n, units.as_ptr(), &mut ei) }
        }
        RfcType::Byte => {
            let Value::String(s) = value else {
                return Err(mismatch("string"));
            };
            let mut bytes = hex_decode(&s.to_string_exact()).ok_or_else(|| {
                RfcError::InvalidInput(format!("{name}: ungültige Hex-Zeichenfolge"))
            })?;
            if bytes.len() > uc_length as usize {
                return Err(RfcError::InvalidInput(format!(
                    "{name}: mehr als {uc_length} Bytes"
                )));
            }
            bytes.resize(uc_length as usize, 0);
            unsafe { RfcSetBytes(c, n, bytes.as_ptr(), bytes.len() as u32, &mut ei) }
        }
        RfcType::Bcd => {
            // Laut SDK-Doku von RfcSetChars wird der Text für numerische Zielfelder in eine Zahl
            // umgewandelt. Geprüft wird hier nur, dass es eine Dezimalzahl ist (z. B. "-12345.67").
            let Value::String(s) = value else {
                return Err(mismatch("string"));
            };
            let text = s.to_string_exact();
            if !is_decimal_text(&text) {
                return Err(RfcError::InvalidInput(format!(
                    "{name}: kein Dezimalwert (erwartet z. B. -12345.67)"
                )));
            }
            unsafe { RfcSetChars(c, n, s.raw_pointer(), s.len() as u32, &mut ei) }
        }
        RfcType::DecF16 | RfcType::DecF34 | RfcType::Unknown(_) => {
            return Err(RfcError::UnsupportedType {
                name: name.to_string(),
                type_code: typ.code(),
            })
        }
        RfcType::Structure | RfcType::Table => {
            return Err(RfcError::InvalidInput(format!(
                "{name}: Strukturen und Tabellen werden als JSON-Objekt bzw. -Array gesetzt"
            )))
        }
    };
    trace!("set value for {}: {:?}", name, typ);
    check_rc(rc, &ei)
}

/// Wandelt einen JSON-Skalar in einen `Value`. Zahlen werden als Ganzzahl bevorzugt.
pub(crate) fn scalar_from_json(v: &serde_json::Value) -> Option<Value> {
    match v {
        serde_json::Value::String(s) => Some(Value::String(SapString::from(s.as_str()))),
        serde_json::Value::Number(n) => match n.as_i64() {
            Some(i) => Some(Value::Int(i)),
            None => n.as_f64().map(Value::Float),
        },
        _ => None,
    }
}

/// Setzt eine Struktur im Container aus einer JSON-Map.
/// Die im Zwischenschritt erzeugte Struktur wird immer wieder freigegeben, weil
/// `RfcSetStructure` den Inhalt kopiert.
pub(crate) fn set_structure_from_type_handle(
    cont: DATA_CONTAINER_HANDLE,
    name: &str,
    type_handle: RFC_TYPE_DESC_HANDLE,
    value: &serde_json::Map<String, serde_json::Value>,
) -> RfcResult<()> {
    let mut ei = error_info();
    let structure = unsafe { RfcCreateStructure(type_handle, &mut ei) };
    let structure = check_ptr(structure, &ei, "RfcCreateStructure")?;

    let result = fill_structure(structure, type_handle, value).and_then(|()| {
        let name_sap = SapString::from(name);
        let mut ei = error_info();
        let rc = unsafe { RfcSetStructure(cont, name_sap.raw_pointer(), structure, &mut ei) };
        check_rc(rc, &ei)
    });

    let mut ei = error_info();
    unsafe { RfcDestroyStructure(structure, &mut ei) };
    result
}

/// Setzt eine Tabelle im Container aus einem JSON-Array von Objekten.
/// Wie bei Strukturen wird die Zwischen-Tabelle nach dem Kopieren freigegeben.
pub(crate) fn set_table_from_type_handle(
    cont: DATA_CONTAINER_HANDLE,
    name: &str,
    type_handle: RFC_TYPE_DESC_HANDLE,
    rows: &[serde_json::Value],
) -> RfcResult<()> {
    let mut ei = error_info();
    let table = unsafe { RfcCreateTable(type_handle, &mut ei) };
    let table = check_ptr(table, &ei, "RfcCreateTable")?;

    let result = fill_table_rows(table, type_handle, name, rows).and_then(|()| {
        trace!("Setting table: {}", name);
        let name_sap = SapString::from(name);
        let mut ei = error_info();
        let rc = unsafe { RfcSetTable(cont, name_sap.raw_pointer(), table, &mut ei) };
        check_rc(rc, &ei)
    });

    let mut ei = error_info();
    unsafe { RfcDestroyTable(table, &mut ei) };
    result
}

fn fill_table_rows(
    table: DATA_CONTAINER_HANDLE,
    type_handle: RFC_TYPE_DESC_HANDLE,
    name: &str,
    rows: &[serde_json::Value],
) -> RfcResult<()> {
    for row in rows {
        match row {
            serde_json::Value::Object(obj) => {
                let mut ei = error_info();
                let row_handle = unsafe { RfcAppendNewRow(table, &mut ei) };
                let row_handle = check_ptr(row_handle, &ei, "RfcAppendNewRow")?;
                fill_structure(row_handle, type_handle, obj)?;
            }
            other => {
                return Err(RfcError::TypeMismatch {
                    name: name.to_string(),
                    expected: "object (table row)",
                    found: json_kind(other),
                })
            }
        }
    }
    Ok(())
}

/// Füllt einen Container (Struktur oder Tabellenzeile) aus einer JSON-Map.
/// Schlüssel werden ohne Beachtung der Groß-/Kleinschreibung zugeordnet. Unbekannte Schlüssel
/// werden vor dem ersten Schreibzugriff abgelehnt, Felder ohne Eintrag bleiben unverändert.
pub(crate) fn fill_structure(
    row: DATA_CONTAINER_HANDLE,
    row_type: RFC_TYPE_DESC_HANDLE,
    values: &serde_json::Map<String, serde_json::Value>,
) -> RfcResult<()> {
    let descriptions = field_descriptions(row_type)?;
    let names: Vec<String> = descriptions.iter().map(|d| name_of(d)).collect();

    if let Some(unknown) = values
        .keys()
        .find(|k| !names.iter().any(|n| n.eq_ignore_ascii_case(k)))
    {
        return Err(RfcError::UnknownField {
            name: unknown.clone(),
        });
    }

    for (descr, name) in descriptions.iter().zip(names.iter()) {
        let Some((_, v)) = values.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)) else {
            continue;
        };
        match RfcType::from(descr.type_) {
            RfcType::Structure => match v {
                serde_json::Value::Object(obj) => {
                    set_structure_from_type_handle(row, name, descr.typeDescHandle, obj)?
                }
                other => {
                    return Err(RfcError::TypeMismatch {
                        name: name.clone(),
                        expected: "object",
                        found: json_kind(other),
                    })
                }
            },
            RfcType::Table => match v {
                serde_json::Value::Array(arr) => {
                    set_table_from_type_handle(row, name, descr.typeDescHandle, arr)?
                }
                other => {
                    return Err(RfcError::TypeMismatch {
                        name: name.clone(),
                        expected: "array",
                        found: json_kind(other),
                    })
                }
            },
            typ => {
                let scalar = scalar_from_json(v).ok_or_else(|| RfcError::TypeMismatch {
                    name: name.clone(),
                    expected: "string or number",
                    found: json_kind(v),
                })?;
                write_field(row, name, typ, descr.ucLength, &scalar)?;
            }
        }
    }
    Ok(())
}

fn field_descriptions(
    type_handle: RFC_TYPE_DESC_HANDLE,
) -> RfcResult<Vec<crate::librfc::RFC_FIELD_DESC>> {
    let mut ei = error_info();
    let mut count: u32 = 0;
    let rc = unsafe { RfcGetFieldCount(type_handle, &mut count, &mut ei) };
    check_rc(rc, &ei)?;
    let mut out = Vec::with_capacity(count as usize);
    for idx in 0..count {
        let mut descr = field_descriptor();
        let mut ei = error_info();
        let rc = unsafe { RfcGetFieldDescByIndex(type_handle, idx, &mut descr, &mut ei) };
        check_rc(rc, &ei)?;
        out.push(descr);
    }
    Ok(out)
}

fn name_of(descr: &crate::librfc::RFC_FIELD_DESC) -> String {
    String::from(&SapString::from(descr.name.as_slice()))
}

fn expect_int(name: &str, value: &Value) -> RfcResult<i64> {
    match value {
        Value::Int(i) => Ok(*i),
        _ => Err(RfcError::TypeMismatch {
            name: name.to_string(),
            expected: "integer",
            found: value.kind(),
        }),
    }
}

fn out_of_range(name: &str, value: i64, typ: RfcType) -> RfcError {
    RfcError::InvalidInput(format!(
        "{name}: Wert {value} liegt außerhalb des Bereichs von {}",
        typ.name()
    ))
}

/// Konvertiert XSTRING-Bytes: gültiges UTF-8 wird als Text geliefert, Binärdaten als Hex.
pub(crate) fn xstring_to_string(bytes: Vec<u8>) -> String {
    match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(e) => hex_encode(&e.into_bytes()),
    }
}

pub(crate) fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Dekodiert eine Hex-Zeichenfolge. Ungerade Länge und Nicht-ASCII-Zeichen sind ungültig.
pub(crate) fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

/// Numerischer Text, links mit Nullen auf `len` Stellen aufgefüllt (ABAP-NUMC-Format).
fn numeric_units(text: &str, len: u32) -> Option<Vec<SAP_UC>> {
    let len = len as usize;
    if text.len() > len || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let zeros = len - text.len();
    Some(
        std::iter::repeat(b'0')
            .take(zeros)
            .chain(text.bytes())
            .map(|b| b as SAP_UC)
            .collect(),
    )
}

/// Anzahl der Zeichen eines zeichenartigen Feldes. `ucLength` ist in Bytes gezählt, bei
/// Unicode-Darstellung sind das zwei Bytes je Zeichen.
fn char_count(uc_length: u32) -> u32 {
    uc_length / 2
}

/// Optionales Vorzeichen, Ziffern und höchstens ein Dezimalpunkt, mindestens eine Ziffer.
fn is_decimal_text(text: &str) -> bool {
    let body = text.strip_prefix('-').unwrap_or(text);
    let mut parts = body.splitn(2, '.');
    let int_part = parts.next().unwrap_or("");
    let frac_part = parts.next().unwrap_or("");
    let digits_ok = |p: &str| p.bytes().all(|b| b.is_ascii_digit());
    digits_ok(int_part)
        && digits_ok(frac_part)
        && (!int_part.is_empty() || !frac_part.is_empty())
}

/// Text fester Länge (in UTF-16-Einheiten), z. B. für DATE und TIME.
fn fixed_units(text: &str, len: usize) -> Option<Vec<SAP_UC>> {
    let units: Vec<SAP_UC> = text.encode_utf16().map(|c| c as SAP_UC).collect();
    (units.len() == len).then_some(units)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units_to_string(units: &[SAP_UC]) -> String {
        units.iter().map(|&c| c as u8 as char).collect()
    }

    #[test]
    fn numeric_pads_with_zeros() {
        let units = numeric_units("42", 5).unwrap();
        assert_eq!(units_to_string(&units), "00042");
        assert_eq!(units_to_string(&numeric_units("", 3).unwrap()), "000");
    }

    #[test]
    fn numeric_rejects_letters_and_overflow() {
        assert!(numeric_units("4x", 5).is_none());
        assert!(numeric_units("123456", 5).is_none());
    }

    #[test]
    fn fixed_length_is_enforced() {
        assert_eq!(fixed_units("20261202", 8).unwrap().len(), 8);
        assert!(fixed_units("2026120", 8).is_none());
        assert!(fixed_units("202612021", 8).is_none());
    }

    #[test]
    fn hex_roundtrip_and_errors() {
        assert_eq!(hex_decode("00ff10").unwrap(), vec![0, 255, 16]);
        assert_eq!(hex_encode(&[0, 255, 16]), "00ff10");
        assert_eq!(hex_decode("").unwrap(), Vec::<u8>::new());
        assert!(hex_decode("abc").is_none());
        assert!(hex_decode("zz").is_none());
    }

    #[test]
    fn json_scalars_map_to_values() {
        assert!(matches!(
            scalar_from_json(&serde_json::json!(5)),
            Some(Value::Int(5))
        ));
        assert!(matches!(
            scalar_from_json(&serde_json::json!(1.5)),
            Some(Value::Float(f)) if f == 1.5
        ));
        assert!(matches!(
            scalar_from_json(&serde_json::json!("x")),
            Some(Value::String(_))
        ));
        assert!(scalar_from_json(&serde_json::json!(true)).is_none());
        assert!(scalar_from_json(&serde_json::json!(null)).is_none());
    }

    #[test]
    fn decimal_text_validation() {
        for ok in ["0", "-0.5", "12345.67", "-12345", "7."] {
            assert!(is_decimal_text(ok), "{ok}");
        }
        for bad in ["", "-", ".", "1.2.3", "1e5", "+1", " 1", "1,5"] {
            assert!(!is_decimal_text(bad), "{bad}");
        }
    }

    #[test]
    fn xstring_binary_becomes_hex() {
        assert_eq!(xstring_to_string(b"abc".to_vec()), "abc");
        assert_eq!(xstring_to_string(vec![0xff, 0x00]), "ff00");
    }
}
