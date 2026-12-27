//! Noumenon has only objects, arrays, strings and unsigned integers.
//! A duplicate key must fail even when two parsers would choose the same value.
use serde::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::{fmt, io::Read};

struct Node(Value);
impl<'de> Deserialize<'de> for Node {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        input.deserialize_any(Fields)
    }
}

struct Fields;
impl<'de> Visitor<'de> for Fields {
    type Value = Node;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a Noumenon object, array, string or unsigned integer")
    }
    fn visit_u64<E>(self, value: u64) -> Result<Node, E> {
        Ok(Node(value.into()))
    }
    fn visit_str<E>(self, value: &str) -> Result<Node, E> {
        Ok(Node(value.into()))
    }
    fn visit_string<E>(self, value: String) -> Result<Node, E> {
        Ok(Node(value.into()))
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Node, S::Error> {
        let mut values = Vec::new();
        while let Some(Node(value)) = seq.next_element()? {
            values.push(value);
        }
        Ok(Node(Value::Array(values)))
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Node, M::Error> {
        let mut fields = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if fields.contains_key(&key) {
                return Err(M::Error::custom(format!("duplicate key {key:?}")));
            }
            let Node(value) = map.next_value()?;
            fields.insert(key, value);
        }
        Ok(Node(Value::Object(fields)))
    }
}

pub fn parse(input: &str) -> serde_json::Result<Value> {
    serde_json::from_str::<Node>(input).map(|n| n.0)
}

pub fn read(input: impl Read) -> serde_json::Result<Value> {
    serde_json::from_reader::<_, Node>(input).map(|n| n.0)
}
