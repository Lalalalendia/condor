use super::Round;
use serde::Serialize;
use std::hash::{BuildHasher, RandomState};
use std::sync::LazyLock;

static SERVER_NAMESPACE: LazyLock<u64> =
    LazyLock::new(|| RandomState::new().hash_one("condor local rounds"));

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Identity {
    record_key: String,
    daily_day: Option<u32>,
}

pub(crate) fn record_key(id: u32) -> String {
    format!("{:016x}-{}", *SERVER_NAMESPACE, id)
}

impl Round {
    pub(super) fn identity(&self) -> Identity {
        Identity {
            record_key: record_key(self.id),
            daily_day: self.mission.is_daily().then_some(self.seed),
        }
    }
}
