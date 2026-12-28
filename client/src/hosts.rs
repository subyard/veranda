//! `host.list`: the servers that a host has registered itself. It is not the list of this program.
use crate::local_fleet::NativeError;
use crate::protocol::MAX_ARRAY_ITEMS;
use crate::transport;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownHosts {
    schema_version: u32,
    pub hosts: Vec<KnownHost>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownHost {
    pub host_id: String,
    pub endpoint: String,
    key: String,
    /// When its yards were last read, unless there is nothing of that left.
    pub cached_at: Option<String>,
    pub yard_count: u64,
}

impl KnownHost {
    /// Whether the host remembers a key for this server; `None` if it says something else.
    pub fn pinned(&self) -> Option<bool> {
        match &*self.key {
            "pinned" => Some(true),
            "unpinned" => Some(false),
            _ => None,
        }
    }
}

impl KnownHosts {
    pub(crate) fn accept(self) -> Result<Self, NativeError> {
        let text = |value: &str, limit| crate::client::required(value, limit);
        let valid = self.schema_version == 1
            && self.hosts.len() <= MAX_ARRAY_ITEMS
            && self.hosts.iter().all(|host| {
                text(&host.host_id, 8192)
                    && text(&host.endpoint, 8192)
                    && text(&host.key, 128)
                    && host.cached_at.as_ref().is_none_or(|time| text(time, 64))
            });
        if valid {
            Ok(self)
        } else {
            Err(transport::invalid())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn a_server_without_a_key_or_a_read_is_told_apart() {
        let text = include_str!("../../contract/yard-rpc/v1/fixtures/host-list.json");
        let mut answer = serde_json::from_str::<Value>(text).unwrap()["result"].clone();
        let read = |answer: &Value| {
            serde_json::from_value::<KnownHosts>(answer.clone())
                .map_err(|_| transport::invalid())
                .and_then(KnownHosts::accept)
        };
        let list = read(&answer).unwrap();
        let [build, spare] = &list.hosts[..] else {
            panic!()
        };
        assert_eq!((build.pinned(), build.yard_count), (Some(true), 2));
        assert!(build.cached_at.is_some());
        assert_eq!((spare.pinned(), &spare.cached_at), (Some(false), &None));
        answer["hosts"][0]["key"] = json!("later");
        assert_eq!(read(&answer).unwrap().hosts[0].pinned(), None);
        answer["hosts"][0]["endpoint"] = json!("a\nb");
        assert!(read(&answer).is_err());
    }
}
