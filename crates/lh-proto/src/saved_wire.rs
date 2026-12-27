//! Decoder for the handoff's exact-proto-name JSON snapshots.
use prost::{Message, encoding::encode_varint};
use prost_types::{
    DescriptorProto, EnumDescriptorProto, FieldDescriptorProto, FileDescriptorSet,
    field_descriptor_proto::{Label, Type},
};
use serde_json::Value;
use std::{collections::BTreeMap, sync::OnceLock};

#[derive(Debug, thiserror::Error)]
pub enum SavedField {
    #[error("invalid saved field {0}")]
    Invalid(String),
    #[error("missing saved field {0}")]
    Missing(String),
}

#[derive(Default)]
struct Schema {
    messages: BTreeMap<String, DescriptorProto>,
    enums: BTreeMap<String, EnumDescriptorProto>,
}

impl Schema {
    fn insert(&mut self, scope: &str, message: DescriptorProto) {
        let name = format!("{scope}.{}", message.name());
        for child in &message.nested_type {
            self.insert(&name, child.clone());
        }
        for child in &message.enum_type {
            self.enums
                .insert(format!("{name}.{}", child.name()), child.clone());
        }
        self.messages.insert(name, message);
    }

    fn load() -> Self {
        let set = FileDescriptorSet::decode(
            include_bytes!(concat!(env!("OUT_DIR"), "/boot-schema.bin")).as_slice(),
        )
        .expect("build emits a valid pinned protobuf descriptor");
        let mut schema = Self::default();
        for file in set.file.into_iter().filter(|f| f.package() == "pb") {
            for message in file.message_type {
                schema.insert(".pb", message);
            }
            for en in file.enum_type {
                schema.enums.insert(format!(".pb.{}", en.name()), en);
            }
        }
        schema
    }

    fn bytes(&self, name: &str, value: &Value, path: &str) -> Result<Vec<u8>, SavedField> {
        let layout = self
            .messages
            .get(name)
            .ok_or_else(|| SavedField::Invalid(path.into()))?;
        let object = value
            .as_object()
            .ok_or_else(|| SavedField::Invalid(path.into()))?;
        if object
            .keys()
            .any(|key| !layout.field.iter().any(|field| key == field.name()))
        {
            return Err(SavedField::Invalid(format!("{path}.<unknown-key>")));
        }
        let mut encoded = Vec::new();
        let mut choices = std::collections::BTreeSet::new();
        for field in &layout.field {
            let key = field.name();
            let field_path = format!("{path}.{key}");
            let Some(value) = object.get(key) else {
                if field.label() == Label::Repeated
                    || (!field.proto3_optional()
                        && field.oneof_index.is_none()
                        && field.r#type() != Type::Message)
                    || (name == ".pb.ItemDetail" && key == "mainItem")
                {
                    return Err(SavedField::Missing(field_path));
                }
                continue;
            };
            if let Some(choice) = field.oneof_index
                && !choices.insert(choice)
            {
                return Err(SavedField::Invalid(field_path));
            }
            if field.label() == Label::Repeated {
                let map = self
                    .messages
                    .get(field.type_name())
                    .and_then(|layout| layout.options.as_ref())
                    .is_some_and(|opts| opts.map_entry());
                if map {
                    let entries = value
                        .as_object()
                        .ok_or_else(|| SavedField::Invalid(field_path.clone()))?;
                    let entry_layout = &self.messages[field.type_name()];
                    for (key, value) in entries {
                        let key = map_key(key, entry_layout.field[0].r#type())
                            .ok_or_else(|| SavedField::Invalid(field_path.clone()))?;
                        let entry = serde_json::json!({"key": key, "value": value});
                        self.field(field, &entry, &field_path, &mut encoded)?;
                    }
                } else {
                    let items = value
                        .as_array()
                        .ok_or_else(|| SavedField::Invalid(field_path.clone()))?;
                    for (i, item) in items.iter().enumerate() {
                        self.field(field, item, &format!("{field_path}[{i}]"), &mut encoded)?;
                    }
                }
            } else {
                self.field(field, value, &field_path, &mut encoded)?;
            }
        }
        if name == ".pb.ItemInfo" && choices.is_empty() {
            return Err(SavedField::Missing(format!("{path}.item")));
        }
        Ok(encoded)
    }

    fn field(
        &self,
        field: &FieldDescriptorProto,
        value: &Value,
        path: &str,
        out: &mut Vec<u8>,
    ) -> Result<(), SavedField> {
        let invalid = || SavedField::Invalid(path.into());
        let kind = field.r#type();
        let u64v = || value.as_u64().ok_or_else(invalid);
        let i64v = || value.as_i64().ok_or_else(invalid);
        let u32v = || u32::try_from(u64v()?).map_err(|_| invalid());
        let i32v = || i32::try_from(i64v()?).map_err(|_| invalid());
        let tag = |wire| (u64::from(field.number() as u32) << 3) | wire;
        let varint = match kind {
            Type::Int32 => i32v()? as i64 as u64,
            Type::Int64 => i64v()? as u64,
            Type::Uint32 => u64::from(u32v()?),
            Type::Uint64 => u64v()?,
            Type::Sint32 => {
                let n = i32v()?;
                u64::from(((n << 1) ^ (n >> 31)) as u32)
            }
            Type::Sint64 => {
                let n = i64v()?;
                ((n << 1) ^ (n >> 63)) as u64
            }
            Type::Bool => u64::from(value.as_bool().ok_or_else(invalid)?),
            Type::Enum => {
                let n = i32v()?;
                if !self
                    .enums
                    .get(field.type_name())
                    .is_some_and(|layout| layout.value.iter().any(|v| v.number() == n))
                {
                    return Err(invalid());
                }
                n as i64 as u64
            }
            Type::Fixed32 | Type::Sfixed32 | Type::Float => {
                let bits = match kind {
                    Type::Fixed32 => u32v()?,
                    Type::Sfixed32 => i32v()? as u32,
                    _ => {
                        let real = value.as_f64().ok_or_else(invalid)? as f32;
                        if !real.is_finite() {
                            return Err(invalid());
                        }
                        real.to_bits()
                    }
                };
                encode_varint(tag(5), out);
                out.extend_from_slice(&bits.to_le_bytes());
                return Ok(());
            }
            Type::Fixed64 | Type::Sfixed64 | Type::Double => {
                let bits = match kind {
                    Type::Fixed64 => u64v()?,
                    Type::Sfixed64 => i64v()? as u64,
                    _ => value
                        .as_f64()
                        .filter(|n| n.is_finite())
                        .ok_or_else(invalid)?
                        .to_bits(),
                };
                encode_varint(tag(1), out);
                out.extend_from_slice(&bits.to_le_bytes());
                return Ok(());
            }
            Type::String | Type::Message | Type::Bytes => {
                let bytes = match kind {
                    Type::String => value.as_str().ok_or_else(invalid)?.as_bytes().to_vec(),
                    Type::Message => self.bytes(field.type_name(), value, path)?,
                    _ => value
                        .as_array()
                        .ok_or_else(invalid)?
                        .iter()
                        .map(|v| {
                            v.as_u64()
                                .and_then(|n| u8::try_from(n).ok())
                                .ok_or_else(invalid)
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                };
                encode_varint(tag(2), out);
                encode_varint(bytes.len() as u64, out);
                out.extend_from_slice(&bytes);
                return Ok(());
            }
            Type::Group => return Err(invalid()),
        };
        encode_varint(tag(0), out);
        encode_varint(varint, out);
        Ok(())
    }
}

fn map_key(key: &str, kind: Type) -> Option<Value> {
    match kind {
        Type::String => Some(Value::from(key)),
        Type::Bool => key.parse::<bool>().ok().map(Value::from),
        Type::Uint32 | Type::Uint64 | Type::Fixed32 | Type::Fixed64 => {
            key.parse::<u64>().ok().map(Value::from)
        }
        _ => key.parse::<i64>().ok().map(Value::from),
    }
}

pub fn decode<M: Message + Default>(name: &str, object: &Value) -> Result<M, SavedField> {
    static SCHEMA: OnceLock<Schema> = OnceLock::new();
    let bytes = SCHEMA
        .get_or_init(Schema::load)
        .bytes(&format!(".pb.{name}"), object, name)?;
    M::decode(bytes.as_slice()).map_err(|_| SavedField::Invalid(name.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pb::{Achieve, ManualFlag};
    use serde_json::json;

    #[test]
    fn saved_wire_uses_exact_names_widths_and_presence() {
        let row = json!({"achieveId":1,"count":u64::MAX});
        assert_eq!(decode::<Achieve>("Achieve", &row).unwrap().count, u64::MAX);
        assert!(decode::<Achieve>("Achieve", &json!({"achieve_id":1,"count":1})).is_err());
        assert!(decode::<Achieve>("Achieve", &json!({"achieveId":1,"count":1.0})).is_err());
        assert!(decode::<ManualFlag>("ManualFlag", &json!({"flagId":1,"status":2})).is_err());
        for n in [None, Some(0), Some(5)] {
            let mut row = json!({"flagId":1,"status":1});
            if let Some(n) = n {
                row["dungeonTaskFinishNum"] = json!(n);
            }
            assert_eq!(
                decode::<ManualFlag>("ManualFlag", &row)
                    .unwrap()
                    .dungeon_task_finish_num,
                n
            );
        }
    }
}
