use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::time::{Duration, Instant};

/// Writes the time since `instant` as a `Duration`; `deser_instant` rebuilds
/// the instant by subtracting that age from now.
pub fn ser_instant<S>(instant: &Instant, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    instant.elapsed().serialize(serializer)
}

pub fn deser_instant<'de, D>(deserializer: D) -> Result<Instant, D::Error>
where
    D: Deserializer<'de>,
{
    let age = Duration::deserialize(deserializer)?;
    let mut instant = Instant::now();
    instant.shift_back(age);
    Ok(instant)
}

pub trait ShiftBack {
    fn shift_back(&mut self, by: Duration);
}

impl ShiftBack for Instant {
    fn shift_back(&mut self, by: Duration) {
        *self = self.checked_sub(by).unwrap_or_else(Instant::now);
    }
}

pub mod millis {
    use super::*;

    pub fn serialize<S: Serializer>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error> {
        u64::try_from(duration.as_millis())
            .unwrap_or(u64::MAX)
            .serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
        u64::deserialize(deserializer).map(Duration::from_millis)
    }
}

pub fn none_if_empty<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.filter(|value| !value.is_empty()))
}
