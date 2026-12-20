//! Grants for parser-inserted classic inline scripts only. The remaining CSP
//! restrictions are enforced by the existing conservative policy.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::header::HeaderMap;
use rook_protocol::MAX_INLINE_CSP_HASHES;
use std::collections::BTreeSet;

const HEADER_BUDGET: usize = 16 * 1024;
const POLICY_BUDGET: usize = 8;

pub(crate) fn inline_sha256(headers: &HeaderMap) -> Vec<[u8; 32]> {
    let mut intersection: Option<BTreeSet<_>> = None;
    let mut bytes = 0;
    for (index, value) in headers
        .get_all("content-security-policy")
        .iter()
        .filter(|value| !value.as_bytes().is_empty())
        .enumerate()
    {
        bytes += value.as_bytes().len();
        if index >= POLICY_BUDGET || bytes > HEADER_BUDGET {
            return Vec::new();
        }
        let Some(hashes) = value.to_str().ok().and_then(policy_sha256) else {
            return Vec::new();
        };
        if let Some(current) = &mut intersection {
            current.retain(|hash| hashes.contains(hash));
        } else {
            intersection = Some(hashes);
        }
    }
    intersection.into_iter().flatten().collect()
}

fn policy_sha256(value: &str) -> Option<BTreeSet<[u8; 32]>> {
    // Combined policy values and context-changing directives need broader
    // policy support before any executable source can be authorized.
    if value.contains(',') {
        return None;
    }
    let mut directives = BTreeSet::new();
    let (mut element, mut script, mut default) = (None, None, None);
    for directive in value.split(';') {
        let mut parts = directive.split_ascii_whitespace();
        let Some(name) = parts.next() else { continue };
        if !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
            return None;
        }
        let name = name.to_ascii_lowercase();
        match name.as_str() {
            "sandbox" | "require-trusted-types-for" | "trusted-types" | "navigate-to" => {
                return None;
            }
            "script-src-elem" => element = Some(parts),
            "script-src" => script = Some(parts),
            "default-src" => default = Some(parts),
            _ => {}
        }
        if !directives.insert(name) {
            return None;
        }
    }
    let mut hashes = BTreeSet::new();
    for source in element.or(script).or(default)? {
        if source.eq_ignore_ascii_case("'none'") {
            return None;
        }
        let Some((algorithm, encoded)) = source
            .strip_prefix('\'')
            .and_then(|s| s.strip_suffix('\''))
            .and_then(|s| s.split_once('-'))
        else {
            continue;
        };
        if !algorithm.eq_ignore_ascii_case("sha256") || encoded.len() != 44 {
            continue;
        }
        let mut digest = [0; 32];
        if STANDARD.decode_slice(encoded, &mut digest) == Ok(digest.len()) {
            hashes.insert(digest);
            if hashes.len() > MAX_INLINE_CSP_HASHES {
                return None;
            }
        }
    }
    Some(hashes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(digests: impl IntoIterator<Item = u8>) -> String {
        let hashes: Vec<_> = digests
            .into_iter()
            .map(|byte| format!("'sha256-{}'", STANDARD.encode([byte; 32])))
            .collect();
        format!("script-src-elem {}", hashes.join(" "))
    }

    #[test]
    fn intersects_repeated_policies_and_honors_element_precedence() {
        let mut headers = HeaderMap::new();
        headers.append(
            "content-security-policy",
            format!("default-src 'none'; script-src 'none'; {}", header([1, 2]))
                .parse()
                .unwrap(),
        );
        headers.append("content-security-policy", header([2, 3]).parse().unwrap());
        headers.append(
            "content-security-policy-report-only",
            "script-src 'none'".parse().unwrap(),
        );
        assert_eq!(inline_sha256(&headers), vec![[2; 32]]);
    }

    #[test]
    fn unsupported_or_excessive_policies_preserve_denial() {
        for value in [
            format!("{}; sandbox allow-scripts", header([1])),
            format!("{}; require-trusted-types-for 'script'", header([1])),
            format!("{}; {}", header([1]), header([1])),
            format!("{}, {}", header([1]), header([1])),
            format!("{} 'none'", header([1])),
            format!("{}; img-src {}", header([1]), "x".repeat(HEADER_BUDGET)),
            header(0..=MAX_INLINE_CSP_HASHES as u8),
        ] {
            let mut headers = HeaderMap::new();
            headers.append("content-security-policy", value.parse().unwrap());
            assert!(inline_sha256(&headers).is_empty(), "{value:.80}");
        }
        let mut headers = HeaderMap::new();
        for _ in 0..=POLICY_BUDGET {
            headers.append("content-security-policy", header([1]).parse().unwrap());
        }
        assert!(inline_sha256(&headers).is_empty());
    }
}
