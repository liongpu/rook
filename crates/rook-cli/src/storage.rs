//! Session-private broker storage. Events cannot select an origin or a profile.
use rook_protocol::{
    MAX_STORAGE_AREA_UNITS, MAX_STORAGE_ORIGINS, MAX_STORAGE_SESSION_UNITS,
    MAX_STORAGE_WRITE_UNITS, MAX_STORAGE_WRITES, StorageChange, StorageSeed,
};
use std::collections::BTreeMap;
#[derive(Default)]
pub struct Vault {
    origins: BTreeMap<String, StorageSeed>,
    active: Option<Binding>,
    reset_reply: Option<u64>,
}
struct Binding {
    origin: String,
    generation: u64,
    sequence: u64,
    spent: usize,
    state: StorageSeed,
}
pub type LocalStorageOrigins = BTreeMap<String, Vec<(Vec<u16>, Vec<u16>)>>;

impl Vault {
    pub fn export_local_origins(&self) -> LocalStorageOrigins {
        self.origins
            .iter()
            .filter(|(_, seed)| !seed.local.entries.is_empty())
            .map(|(origin, seed)| (origin.clone(), seed.local.entries.clone()))
            .collect()
    }
    pub fn import_local_origins(&mut self, imported: LocalStorageOrigins) -> Result<(), String> {
        for (origin, entries) in imported {
            if self.origins.len() >= MAX_STORAGE_ORIGINS && !self.origins.contains_key(&origin) {
                break;
            }
            let url = url::Url::parse(&origin).map_err(|_| "invalid persisted storage origin")?;
            if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
                continue;
            }
            let normalized = url.origin().ascii_serialization();
            let mut seed = self.origins.get(&normalized).cloned().unwrap_or_default();
            seed.allowed = true;
            seed.writable = true;
            seed.allowance = 2 * MAX_STORAGE_AREA_UNITS;
            seed.local.entries = entries;
            if seed.validate().is_ok() && !seed.local.entries.is_empty() {
                self.origins.insert(normalized, seed);
            }
        }
        Ok(())
    }
    pub fn active(&self) -> bool {
        self.active.is_some()
    }
    pub fn revoke(&mut self) {
        self.active = None;
        self.reset_reply = None;
    }
    pub fn reset_after_reply(&mut self, id: u64) {
        self.reset_reply = Some(id);
    }
    pub fn finish_reply(&mut self, id: u64) {
        if self.reset_reply == Some(id) {
            self.revoke()
        }
    }
    pub fn begin(&mut self, origin: Option<&str>, generation: u64) -> Result<StorageSeed, String> {
        self.revoke();
        let Some(origin) = origin else {
            return Ok(StorageSeed::default());
        };
        let url = url::Url::parse(origin).map_err(|_| "invalid storage document origin")?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || generation == 0
        {
            return Err("invalid storage document grant".into());
        }
        let origin = url.origin().ascii_serialization();
        let mut state = self.origins.get(&origin).cloned().unwrap_or_default();
        let used: usize = self
            .origins
            .iter()
            .filter(|(k, _)| **k != origin)
            .map(|(_, s)| s.units())
            .sum();
        state.allowed = true;
        state.writable =
            self.origins.contains_key(&origin) || self.origins.len() < MAX_STORAGE_ORIGINS;
        state.allowance = MAX_STORAGE_SESSION_UNITS
            .saturating_sub(used)
            .min(2 * MAX_STORAGE_AREA_UNITS);
        state.validate()?;
        self.active = Some(Binding {
            origin,
            generation,
            sequence: 0,
            spent: 0,
            state: state.clone(),
        });
        Ok(state)
    }
    pub fn apply(&mut self, generation: u64, change: &StorageChange) -> Result<(), String> {
        let b = self
            .active
            .as_mut()
            .ok_or("storage event without document grant")?;
        if generation != b.generation
            || change.sequence != b.sequence + 1
            || change.sequence > MAX_STORAGE_WRITES
        {
            return Err("invalid/replayed storage sequence or generation".into());
        }
        let spent = b.spent.saturating_add(change.mutation.units());
        if spent > MAX_STORAGE_WRITE_UNITS {
            return Err("storage event lifetime budget exceeded".into());
        }
        let mut next = b.state.clone();
        if !next.apply(change.kind, &change.mutation)? {
            return Err("unexpected no-op storage event".into());
        }
        next.validate()?;
        b.state = next;
        b.sequence = change.sequence;
        b.spent = spent;
        if b.state.local.entries.is_empty() && b.state.session.entries.is_empty() {
            self.origins.remove(&b.origin);
        } else {
            self.origins.insert(b.origin.clone(), b.state.clone());
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use rook_protocol::{StorageKind, StorageMutation};
    fn change(sequence: u64) -> StorageChange {
        StorageChange {
            sequence,
            kind: StorageKind::Local,
            mutation: StorageMutation::Set {
                key: vec![107],
                value: vec![118],
            },
        }
    }
    #[test]
    fn storage_normalizes_origin_partitions_scheme_port_and_preserves_both_types() {
        let mut v = Vault::default();
        v.begin(Some("https://EXAMPLE.com:443/a"), 1).unwrap();
        v.apply(1, &change(1)).unwrap();
        assert_eq!(
            v.begin(Some("https://example.com/b?q=1"), 2)
                .unwrap()
                .local
                .get(&[107]),
            Some([118].as_slice())
        );
        assert!(
            v.begin(Some("http://example.com/"), 3)
                .unwrap()
                .local
                .entries
                .is_empty()
        );
        assert!(
            v.begin(Some("https://example.com:444/"), 4)
                .unwrap()
                .local
                .entries
                .is_empty()
        );
        assert!(v.begin(None, 5).unwrap().require().is_err());
        assert!(v.apply(5, &change(1)).is_err());
        assert!(v.begin(Some("file:///tmp/page"), 6).is_err());
    }
    #[test]
    fn storage_rejects_stale_duplicate_future_noop_and_post_reset_events() {
        let mut v = Vault::default();
        v.begin(Some("https://a.example/"), 1).unwrap();
        assert!(v.apply(2, &change(1)).is_err());
        assert!(v.apply(1, &change(2)).is_err());
        v.apply(1, &change(1)).unwrap();
        assert!(v.apply(1, &change(1)).is_err());
        assert!(v.apply(1, &change(2)).is_err());
        v.reset_after_reply(42);
        let mut c = change(2);
        c.mutation = StorageMutation::Clear;
        v.apply(1, &c).unwrap();
        v.finish_reply(41);
        assert!(v.active());
        v.finish_reply(42);
        assert!(!v.active());
        assert!(v.apply(1, &change(3)).is_err());
    }
    #[test]
    fn storage_session_origin_budget_refuses_new_writes_but_clear_releases_origin() {
        let mut v = Vault::default();
        for n in 0..MAX_STORAGE_ORIGINS {
            v.begin(Some(&format!("https://s{n}.example/")), n as u64 + 1)
                .unwrap();
            v.apply(n as u64 + 1, &change(1)).unwrap();
        }
        let seed = v.begin(Some("https://extra.example/"), 100).unwrap();
        assert!(seed.allowed);
        assert!(!seed.writable);
        assert!(v.apply(100, &change(1)).is_err());
        v.begin(Some("https://s0.example/"), 101).unwrap();
        v.apply(
            101,
            &StorageChange {
                sequence: 1,
                kind: StorageKind::Local,
                mutation: StorageMutation::Clear,
            },
        )
        .unwrap();
        assert!(
            v.begin(Some("https://extra.example/"), 102)
                .unwrap()
                .writable
        );
    }
    #[test]
    fn storage_independent_vaults_and_global_capacity_are_bounded() {
        let mut v = Vault::default();
        v.begin(Some("https://a.example/"), 1).unwrap();
        v.apply(1, &change(1)).unwrap();
        let mut other = Vault::default();
        assert!(
            other
                .begin(Some("https://a.example/"), 1)
                .unwrap()
                .local
                .entries
                .is_empty()
        );
        let mut v = Vault::default();
        for n in 0..MAX_STORAGE_SESSION_UNITS / MAX_STORAGE_AREA_UNITS {
            let g = n as u64 + 1;
            v.begin(Some(&format!("https://s{n}.example/")), g).unwrap();
            v.apply(
                g,
                &StorageChange {
                    sequence: 1,
                    kind: StorageKind::Local,
                    mutation: StorageMutation::Set {
                        key: vec![],
                        value: vec![0; MAX_STORAGE_AREA_UNITS],
                    },
                },
            )
            .unwrap();
        }
        let mut seed = v.begin(Some("https://new.example/"), 100).unwrap();
        assert_eq!(seed.allowance, 0);
        assert!(
            seed.apply(
                StorageKind::Local,
                &StorageMutation::Set {
                    key: vec![1],
                    value: vec![]
                }
            )
            .is_err()
        );
    }
    #[test]
    fn metadata_cannot_deserialize_storage_origin_authority() {
        assert!(
            serde_json::from_str::<rook_protocol::Request>(
                r#"{"storage_origin":"https://other.example/"}"#
            )
            .is_err()
        );
        let r = rook_protocol::Request {
            storage_origin: Some("https://private.example/".into()),
            ..Default::default()
        };
        assert!(
            !serde_json::to_string(&r)
                .unwrap()
                .contains("private.example")
        );
    }
    #[test]
    fn storage_document_event_and_payload_lifetimes_are_independent_and_atomic() {
        use rook_protocol::{StorageKind, StorageMutation};
        let mut v = Vault::default();
        v.begin(Some("https://a.example/"), 1).unwrap();
        for n in 1..=MAX_STORAGE_WRITES {
            let mutation = if n % 2 == 1 {
                StorageMutation::Set {
                    key: vec![],
                    value: vec![],
                }
            } else {
                StorageMutation::Clear
            };
            v.apply(
                1,
                &StorageChange {
                    sequence: n,
                    kind: StorageKind::Local,
                    mutation,
                },
            )
            .unwrap();
        }
        assert!(v.apply(1, &change(MAX_STORAGE_WRITES + 1)).is_err());
        v.begin(Some("https://a.example/next"), 2).unwrap();
        for n in 1..=64 {
            v.apply(
                2,
                &StorageChange {
                    sequence: n,
                    kind: StorageKind::Local,
                    mutation: StorageMutation::Set {
                        key: vec![107],
                        value: vec![n as u16; MAX_STORAGE_AREA_UNITS - 1],
                    },
                },
            )
            .unwrap();
        }
        assert!(
            v.apply(
                2,
                &StorageChange {
                    sequence: 65,
                    kind: StorageKind::Local,
                    mutation: StorageMutation::Clear
                }
            )
            .is_ok()
        );
        assert!(
            v.apply(
                2,
                &StorageChange {
                    sequence: 66,
                    kind: StorageKind::Local,
                    mutation: StorageMutation::Set {
                        key: vec![107],
                        value: vec![0; MAX_STORAGE_AREA_UNITS - 1]
                    }
                }
            )
            .is_err()
        );
        assert!(
            v.begin(Some("https://a.example/again"), 3)
                .unwrap()
                .local
                .entries
                .is_empty()
        );
    }
    #[test]
    fn worker_cookie_requests_cannot_choose_origin_or_http_only_visibility() {
        for extra in ["url", "origin", "http_only"] {
            let payload = format!(r#"{{"token":1,"set":null,"{extra}":"forged"}}"#);
            assert!(serde_json::from_str::<rook_protocol::CookieRequest>(&payload).is_err());
        }
    }
}
