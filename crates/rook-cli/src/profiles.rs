//! Broker-owned encrypted persistent session profiles (AES-256-GCM).
//! Stores cookies and localStorage origins on disk with 0600 permissions and
//! atomic temp-file writes. Sandboxed workers never see profile files or keys.
use rook_net::{CookieStore, PersistedCookie, profile_crypto};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone)]
pub struct ProfileStore {
    dir: PathBuf,
    name: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CookieRecord {
    name: Vec<u8>,
    value: Vec<u8>,
    domain: String,
    site_bucket: String,
    path: String,
    host_only: bool,
    secure: bool,
    http_only: bool,
    same_site: String,
    partition: Option<String>,
    expires: Option<i64>,
    created: i64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfilePayload {
    version: u32,
    cookies: Vec<CookieRecord>,
    local_storage: crate::storage::LocalStorageOrigins,
}

pub fn valid_profile_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl ProfileStore {
    pub fn new(dir: Option<PathBuf>, name: String) -> Result<Self, String> {
        if !valid_profile_name(&name) {
            return Err(
                "profile name must be 1..64 ASCII alphanumeric, '-' or '_' characters".into(),
            );
        }
        let dir = match dir {
            Some(d) => d,
            None => {
                if let Ok(env_dir) = std::env::var("ROOK_PROFILE_DIR")
                    && !env_dir.is_empty()
                {
                    PathBuf::from(env_dir)
                } else {
                    let home = std::env::var("HOME")
                        .or_else(|_| std::env::var("USERPROFILE"))
                        .map_err(|_| "HOME/USERPROFILE not set; pass --profile-dir explicitly")?;
                    PathBuf::from(home)
                        .join(".config")
                        .join("rook")
                        .join("profiles")
                }
            }
        };
        Ok(Self { dir, name })
    }

    pub fn profile_path(&self) -> PathBuf {
        self.dir.join(format!("{}.rkp", self.name))
    }

    fn key_path(&self) -> PathBuf {
        self.dir.join(".rook-profile.key")
    }

    fn load_or_create_key(&self) -> Result<[u8; 32], String> {
        reject_symlink(&self.dir, "profile directory")?;
        fs::create_dir_all(&self.dir).map_err(|e| format!("create profile dir: {e}"))?;
        set_dir_mode(&self.dir)?;
        let path = self.key_path();
        reject_symlink(&path, "profile key")?;
        if path.exists() {
            let bytes = fs::read(&path).map_err(|e| format!("read profile key: {e}"))?;
            let key: [u8; 32] = bytes
                .try_into()
                .map_err(|_| "corrupted profile key length".to_owned())?;
            Ok(key)
        } else {
            let key = profile_crypto::generate_key()?;
            atomic_write_0600(&path, &key)?;
            Ok(key)
        }
    }

    pub fn load_into(
        &self,
        cookies: &CookieStore,
        vault: &mut crate::storage::Vault,
    ) -> Result<bool, String> {
        let path = self.profile_path();
        reject_symlink(&path, "profile file")?;
        if !path.exists() {
            return Ok(false);
        }
        let key = self.load_or_create_key()?;
        let blob = fs::read(&path).map_err(|e| format!("read encrypted profile: {e}"))?;
        let plain = profile_crypto::open_profile(&key, &blob)?;
        let payload: ProfilePayload = serde_json::from_slice(&plain)
            .map_err(|e| format!("invalid decrypted profile JSON: {e}"))?;
        if payload.version != 1 {
            return Err("unsupported profile schema version".into());
        }
        let imported_cookies = payload
            .cookies
            .into_iter()
            .map(|c| PersistedCookie {
                name: c.name,
                value: c.value,
                domain: c.domain,
                site_bucket: c.site_bucket,
                path: c.path,
                host_only: c.host_only,
                secure: c.secure,
                http_only: c.http_only,
                same_site: c.same_site,
                partition: c.partition,
                expires: c.expires,
                created: c.created,
            })
            .collect();
        cookies.import_snapshot(imported_cookies);
        vault.import_local_origins(payload.local_storage)?;
        Ok(true)
    }

    pub fn save_from(
        &self,
        cookies: &CookieStore,
        vault: &crate::storage::Vault,
    ) -> Result<(), String> {
        let key = self.load_or_create_key()?;
        let records = cookies
            .export_snapshot()
            .into_iter()
            .map(|c| CookieRecord {
                name: c.name,
                value: c.value,
                domain: c.domain,
                site_bucket: c.site_bucket,
                path: c.path,
                host_only: c.host_only,
                secure: c.secure,
                http_only: c.http_only,
                same_site: c.same_site,
                partition: c.partition,
                expires: c.expires,
                created: c.created,
            })
            .collect();
        let payload = ProfilePayload {
            version: 1,
            cookies: records,
            local_storage: vault.export_local_origins(),
        };
        let json = serde_json::to_vec(&payload).map_err(|e| format!("encode profile: {e}"))?;
        let sealed = profile_crypto::seal_profile(&key, &json)?;
        atomic_write_0600(&self.profile_path(), &sealed)?;
        Ok(())
    }
}

fn reject_symlink(path: &Path, label: &str) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(format!("refusing symlink for {label}"));
    }
    Ok(())
}

fn atomic_write_0600(path: &Path, data: &[u8]) -> Result<(), String> {
    reject_symlink(path, "profile target")?;
    let parent = path.parent().ok_or("missing profile parent directory")?;
    reject_symlink(parent, "profile parent directory")?;
    let nonce = profile_crypto::generate_key()?;
    let suffix: String = nonce[..8].iter().map(|b| format!("{b:02x}")).collect();
    let tmp = parent.join(format!(
        ".{}.tmp.{}.{suffix}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("profile"),
        std::process::id()
    ));
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(|e| format!("create profile temp file: {e}"))?;
        file.write_all(data)
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("write profile temp file: {e}"))?;
    }
    #[cfg(not(unix))]
    {
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)
            .map_err(|e| format!("create profile temp file: {e}"))?;
        file.write_all(data)
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("write profile temp file: {e}"))?;
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("commit profile file: {e}")
    })
}

fn set_dir_mode(dir: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rook_protocol::{StorageChange, StorageKind, StorageMutation};

    #[test]
    fn encrypted_profile_persists_cookies_and_local_storage_without_plaintext_leak() {
        let dir = std::env::temp_dir().join(format!("rook-profile-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = ProfileStore::new(Some(dir.clone()), "work-1".into()).unwrap();
        let cookies = CookieStore::default();
        cookies
            .document_set(
                "https://app.example/dashboard",
                "session_tok=super_secret_42",
            )
            .unwrap();
        let mut vault = crate::storage::Vault::default();
        vault
            .begin(Some("https://app.example/dashboard"), 1)
            .unwrap();
        vault
            .apply(
                1,
                &StorageChange {
                    sequence: 1,
                    kind: StorageKind::Local,
                    mutation: StorageMutation::Set {
                        key: "theme".encode_utf16().collect(),
                        value: "dark_mode_secret".encode_utf16().collect(),
                    },
                },
            )
            .unwrap();
        store.save_from(&cookies, &vault).unwrap();

        // Raw file on disk must NOT contain plaintext secrets.
        let disk_bytes = fs::read(store.profile_path()).unwrap();
        let disk_str = String::from_utf8_lossy(&disk_bytes);
        assert!(!disk_str.contains("super_secret_42"));
        assert!(!disk_str.contains("dark_mode_secret"));

        // Reload into fresh CookieStore + Vault.
        let fresh_cookies = CookieStore::default();
        let mut fresh_vault = crate::storage::Vault::default();
        assert!(store.load_into(&fresh_cookies, &mut fresh_vault).unwrap());
        assert_eq!(
            fresh_cookies
                .document_get("https://app.example/dashboard")
                .unwrap(),
            "session_tok=super_secret_42"
        );
        let seed = fresh_vault
            .begin(Some("https://app.example/other"), 1)
            .unwrap();
        let k: Vec<u16> = "theme".encode_utf16().collect();
        let v: Vec<u16> = "dark_mode_secret".encode_utf16().collect();
        assert_eq!(seed.local.get(&k), Some(v.as_slice()));

        let _ = fs::remove_dir_all(&dir);
    }
}
