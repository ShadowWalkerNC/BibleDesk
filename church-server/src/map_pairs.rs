use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
pub fn serialize<K: Serialize + Ord, V: Serialize, S: Serializer>(
    value: &BTreeMap<K, V>,
    s: S,
) -> Result<S::Ok, S::Error> {
    value.iter().collect::<Vec<_>>().serialize(s)
}
pub fn deserialize<'de, K: Deserialize<'de> + Ord, V: Deserialize<'de>, D: Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<K, V>, D::Error> {
    let pairs = Vec::<(K, V)>::deserialize(d)?;
    let len = pairs.len();
    let result: BTreeMap<K, V> = pairs.into_iter().collect();
    if result.len() != len {
        return Err(serde::de::Error::custom("duplicate persisted key"));
    }
    Ok(result)
}
