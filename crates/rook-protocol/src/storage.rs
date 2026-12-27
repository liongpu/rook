//! Bounded UTF-16 storage values shared by the broker and its document mirror.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
pub const MAX_STORAGE_AREA_UNITS: usize = 8192;
pub const MAX_STORAGE_ENTRIES: usize = 512;
pub const MAX_STORAGE_ORIGINS: usize = 32;
pub const MAX_STORAGE_SESSION_UNITS: usize = 128 * 1024;
pub const MAX_STORAGE_WRITES: u64 = 4096;
pub const MAX_STORAGE_WRITE_UNITS: usize = 512 * 1024;
const QUOTA: &str = "QuotaExceededError: Web Storage budget exceeded";
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StorageKind {
    Local,
    Session,
}
#[derive(Debug, Default, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StorageArea {
    pub entries: Vec<(Vec<u16>, Vec<u16>)>,
}
impl StorageArea {
    pub fn units(&self) -> usize {
        self.entries.iter().map(|(k, v)| k.len() + v.len()).sum()
    }
    pub fn get(&self, key: &[u16]) -> Option<&[u16]> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_slice())
    }
    fn validate(&self) -> Result<(), String> {
        if self.entries.len() > MAX_STORAGE_ENTRIES || self.units() > MAX_STORAGE_AREA_UNITS {
            return Err(QUOTA.into());
        }
        let mut seen = BTreeSet::new();
        for (key, _) in &self.entries {
            if !seen.insert(key) {
                return Err("duplicate storage key".into());
            }
        }
        Ok(())
    }
}
#[derive(Debug, Default, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StorageSeed {
    pub allowed: bool,
    pub writable: bool,
    pub allowance: usize,
    pub local: StorageArea,
    pub session: StorageArea,
}
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum StorageMutation {
    Set { key: Vec<u16>, value: Vec<u16> },
    Remove { key: Vec<u16> },
    Clear,
}
impl StorageMutation {
    pub fn units(&self) -> usize {
        match self {
            Self::Set { key, value } => key.len().saturating_add(value.len()),
            Self::Remove { key } => key.len(),
            Self::Clear => 0,
        }
    }
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StorageChange {
    pub sequence: u64,
    pub kind: StorageKind,
    pub mutation: StorageMutation,
}
impl StorageSeed {
    pub fn validate(&self) -> Result<(), String> {
        self.local.validate()?;
        self.session.validate()?;
        if self.allowance > 2 * MAX_STORAGE_AREA_UNITS
            || self.units() > self.allowance
            || (!self.allowed
                && (self.writable
                    || self.units() != 0
                    || !self.local.entries.is_empty()
                    || !self.session.entries.is_empty()))
        {
            return Err("invalid storage grant".into());
        }
        Ok(())
    }
    pub fn units(&self) -> usize {
        self.local.units() + self.session.units()
    }
    pub fn area(&self, kind: StorageKind) -> &StorageArea {
        match kind {
            StorageKind::Local => &self.local,
            StorageKind::Session => &self.session,
        }
    }
    pub fn require(&self) -> Result<(), String> {
        if self.allowed {
            Ok(())
        } else {
            Err(
                "SecurityError: Web Storage requires a broker-granted HTTP(S) document origin"
                    .into(),
            )
        }
    }
    pub fn apply(&mut self, kind: StorageKind, mutation: &StorageMutation) -> Result<bool, String> {
        self.require()?;
        let area = self.area(kind);
        let at = match mutation {
            StorageMutation::Set { key, .. } | StorageMutation::Remove { key } => {
                area.entries.iter().position(|(k, _)| k == key)
            }
            StorageMutation::Clear => None,
        };
        let next = match mutation {
            StorageMutation::Set { key, value } => {
                if at.is_some_and(|i| area.entries[i].1 == *value) {
                    return Ok(false);
                }
                if !self.writable {
                    return Err(QUOTA.into());
                }
                let previous = at.map_or(0, |i| area.entries[i].0.len() + area.entries[i].1.len());
                let units = area.units() - previous + key.len() + value.len();
                if units > MAX_STORAGE_AREA_UNITS
                    || (at.is_none() && area.entries.len() >= MAX_STORAGE_ENTRIES)
                {
                    return Err(QUOTA.into());
                }
                units
            }
            StorageMutation::Remove { .. } => {
                let Some(i) = at else { return Ok(false) };
                area.units() - area.entries[i].0.len() - area.entries[i].1.len()
            }
            StorageMutation::Clear => {
                if area.entries.is_empty() {
                    return Ok(false);
                }
                0
            }
        };
        if self.units() - area.units() + next > self.allowance {
            return Err(QUOTA.into());
        }
        let area = match kind {
            StorageKind::Local => &mut self.local,
            StorageKind::Session => &mut self.session,
        };
        match mutation {
            StorageMutation::Set { key, value } => {
                if let Some(i) = at {
                    area.entries[i].1 = value.clone()
                } else {
                    area.entries.push((key.clone(), value.clone()))
                }
            }
            StorageMutation::Remove { .. } => {
                area.entries.remove(at.unwrap());
            }
            StorageMutation::Clear => area.entries.clear(),
        }
        Ok(true)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn grant() -> StorageSeed {
        StorageSeed {
            allowed: true,
            writable: true,
            allowance: 2 * MAX_STORAGE_AREA_UNITS,
            ..Default::default()
        }
    }
    #[test]
    fn storage_preserves_utf16_empty_keys_and_atomic_overwrite_quota() {
        let mut s = grant();
        let key = vec![0xd800, 0];
        let value = vec![0xdc00, 0, 65];
        assert!(
            s.apply(
                StorageKind::Local,
                &StorageMutation::Set {
                    key: key.clone(),
                    value: value.clone()
                }
            )
            .unwrap()
        );
        assert_eq!(s.local.get(&key), Some(value.as_slice()));
        let before = s.clone();
        assert!(
            s.apply(
                StorageKind::Local,
                &StorageMutation::Set {
                    key: key.clone(),
                    value: vec![0; MAX_STORAGE_AREA_UNITS]
                }
            )
            .is_err()
        );
        assert_eq!(s, before);
        assert!(
            !s.apply(StorageKind::Local, &StorageMutation::Set { key, value })
                .unwrap()
        );
        assert!(
            s.apply(
                StorageKind::Session,
                &StorageMutation::Set {
                    key: vec![],
                    value: vec![]
                }
            )
            .unwrap()
        );
        assert_eq!(s.session.entries.len(), 1);
    }
    #[test]
    fn storage_rejects_forged_seed_and_keeps_independent_types() {
        let mut s = StorageSeed::default();
        assert!(
            s.apply(StorageKind::Local, &StorageMutation::Clear)
                .unwrap_err()
                .starts_with("SecurityError")
        );
        s.local.entries.push((vec![], vec![]));
        assert!(s.validate().is_err());
        let mut s = grant();
        s.local.entries = vec![(vec![1], vec![]), (vec![1], vec![])];
        assert!(s.validate().is_err());
        let mut s = grant();
        s.allowance = 2;
        assert!(
            s.apply(
                StorageKind::Local,
                &StorageMutation::Set {
                    key: vec![1],
                    value: vec![2]
                }
            )
            .unwrap()
        );
        assert!(
            s.apply(
                StorageKind::Session,
                &StorageMutation::Set {
                    key: vec![],
                    value: vec![3]
                }
            )
            .is_err()
        );
        assert!(s.session.entries.is_empty());
    }
}
