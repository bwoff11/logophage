//! Noumenon has only objects, arrays, strings and unsigned integers.
//! A duplicate key must fail even when two parsers would choose the same value.
use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::{fmt, io::Read};

// A selector may cover its entire block, with extra space for the edition ID.
pub(crate) const CITATION_LIMIT: usize = crate::RECORD_LIMIT + 1024;

/// Bound retained JSON while parsing. Encoded bytes alone would let millions
/// of tiny objects consume far more memory than the original file. The charges
/// estimate string storage, map allocations and dynamic array growth.
pub(crate) struct Decoder {
    remaining: usize,
}

impl Decoder {
    pub fn new() -> Self {
        Self {
            remaining: 512 * 1024 * 1024,
        }
    }
    fn charge<E: Error>(&mut self, bytes: usize) -> Result<(), E> {
        self.remaining = self
            .remaining
            .checked_sub(bytes)
            .ok_or_else(|| E::custom("edition exceeds the in-memory index budget"))?;
        Ok(())
    }
    pub fn parse(&mut self, input: &str) -> serde_json::Result<Value> {
        let mut parser = serde_json::Deserializer::from_str(input);
        let value = self.deserialize(&mut parser)?;
        parser.end()?;
        Ok(value)
    }
}

impl<'de> DeserializeSeed<'de> for &mut Decoder {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, input: D) -> Result<Value, D::Error> {
        input.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for &mut Decoder {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a Noumenon object, array, string or unsigned integer")
    }
    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(value.into())
    }
    fn visit_str<E: Error>(self, value: &str) -> Result<Value, E> {
        self.charge(value.len())?;
        Ok(value.into())
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Value, S::Error> {
        let mut values = Vec::new();
        while let Some(value) = seq.next_element_seed(&mut *self)? {
            self.charge(64)?;
            values.push(value);
        }
        Ok(Value::Array(values))
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Value, M::Error> {
        self.charge(768)?;
        let mut fields = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            self.charge(key.len() + 64)?;
            if fields.contains_key(&key) {
                return Err(M::Error::custom(format!("duplicate key {key:?}")));
            }
            let value = map.next_value_seed(&mut *self)?;
            fields.insert(key, value);
        }
        Ok(Value::Object(fields))
    }
}

pub fn parse(input: &str) -> serde_json::Result<Value> {
    Decoder::new().parse(input)
}

pub fn read(input: impl Read) -> serde_json::Result<Value> {
    let mut text = String::new();
    input
        .take(CITATION_LIMIT as u64 + 1)
        .read_to_string(&mut text)
        .map_err(serde_json::Error::io)?;
    if text.len() > CITATION_LIMIT {
        return Err(Error::custom("citation is too long"));
    }
    parse(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoder_accounts_for_nested_values_across_records() {
        let mut decoder = Decoder { remaining: 2048 };
        decoder.parse(r#"{"array":[{"key":"value"}]}"#).unwrap();
        let err = decoder.parse(r#"{"k":"v"}"#).unwrap_err();
        assert!(err.to_string().contains("index budget"));
        assert!(parse(r#"{"k":"v"}"#).is_ok());
    }
}
