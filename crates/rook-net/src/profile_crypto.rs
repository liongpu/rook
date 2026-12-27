//! Broker-side authenticated encryption (AES-256-GCM via `aws-lc-rs`) for
//! persistent session profiles (cookies + localStorage). Workers never touch
//! profile files or keys.
use aws_lc_rs::{
    aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey},
    rand,
};

const MAGIC: &[u8; 8] = b"RKPF0001";
pub const MAX_PROFILE_BYTES: usize = 2 * 1024 * 1024;

pub fn generate_key() -> Result<[u8; 32], String> {
    let mut key = [0u8; 32];
    rand::fill(&mut key).map_err(|_| "profile CSPRNG unavailable".to_owned())?;
    Ok(key)
}

pub fn seal_profile(key: &[u8; 32], plaintext: &[u8]) -> Result<Vec<u8>, String> {
    if plaintext.len() > MAX_PROFILE_BYTES {
        return Err("profile plaintext exceeds byte budget".into());
    }
    let unbound = UnboundKey::new(&AES_256_GCM, key).map_err(|_| "invalid profile key")?;
    let less_safe = LessSafeKey::new(unbound);
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rand::fill(&mut nonce_bytes).map_err(|_| "profile nonce CSPRNG unavailable")?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut in_out = plaintext.to_vec();
    less_safe
        .seal_in_place_append_tag(nonce, Aad::from(MAGIC.as_slice()), &mut in_out)
        .map_err(|_| "profile encryption failed")?;
    let mut out = Vec::with_capacity(MAGIC.len() + NONCE_LEN + in_out.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&in_out);
    Ok(out)
}

pub fn open_profile(key: &[u8; 32], blob: &[u8]) -> Result<Vec<u8>, String> {
    if blob.len() < MAGIC.len() + NONCE_LEN + AES_256_GCM.tag_len()
        || blob.len() > MAX_PROFILE_BYTES + 1024
    {
        return Err("invalid encrypted profile size".into());
    }
    if &blob[..MAGIC.len()] != MAGIC {
        return Err("invalid encrypted profile header".into());
    }
    let nonce_bytes: [u8; NONCE_LEN] = blob[MAGIC.len()..MAGIC.len() + NONCE_LEN]
        .try_into()
        .map_err(|_| "invalid profile nonce")?;
    let unbound = UnboundKey::new(&AES_256_GCM, key).map_err(|_| "invalid profile key")?;
    let less_safe = LessSafeKey::new(unbound);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut buf = blob[MAGIC.len() + NONCE_LEN..].to_vec();
    let plain = less_safe
        .open_in_place(nonce, Aad::from(MAGIC.as_slice()), &mut buf)
        .map_err(|_| "profile authentication failed (corrupted or wrong key)")?;
    Ok(plain.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_opens_and_rejects_tamper_or_wrong_key() {
        let key = generate_key().unwrap();
        let other_key = generate_key().unwrap();
        let msg = br#"{"cookies":[{"name":"sid","value":"abc"}]}"#;
        let sealed = seal_profile(&key, msg).unwrap();
        assert_ne!(&sealed[MAGIC.len() + NONCE_LEN..], msg);
        assert_eq!(open_profile(&key, &sealed).unwrap(), msg);
        assert!(open_profile(&other_key, &sealed).is_err());
        let mut tampered = sealed.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0xff;
        assert!(open_profile(&key, &tampered).is_err());
    }
}
