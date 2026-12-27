//! Bounded response-header CSS policy. The broker keeps origin constraints.
use serde::{Deserialize, Serialize};
use url::{Origin, Url};

const MAX_HEADERS_BYTES: usize = 16 * 1024;
const MAX_POLICIES: usize = 8;

/// Only these permissions cross the private document-loading channel.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StyleAccess {
    pub external: bool,
    #[serde(default)]
    pub mask_images: bool,
    pub inline_elements: bool,
    pub inline_attributes: bool,
}

impl StyleAccess {
    pub const BLOCKED: Self = Self {
        external: false,
        mask_images: false,
        inline_elements: false,
        inline_attributes: false,
    };
}

#[derive(Clone, Debug)]
enum Source {
    SameOrigin,
    Scheme(&'static str),
    Origin(Origin),
    Host { name: String, port: Option<u16> },
}

/// An intersection of the applicable enforced CSP source lists. No renderer
/// message can set or extend this policy.
#[derive(Clone, Debug)]
pub struct StylesheetPolicy {
    access: StyleAccess,
    external: Vec<Vec<Source>>,
    image: Vec<Vec<Source>>,
    secure_only: bool,
}

impl StylesheetPolicy {
    pub fn from_response_headers<'a>(headers: impl IntoIterator<Item = &'a [u8]>) -> Self {
        Self::parse(headers).unwrap_or(Self {
            access: StyleAccess::BLOCKED,
            external: Vec::new(),
            image: Vec::new(),
            secure_only: false,
        })
    }

    fn parse<'a>(headers: impl IntoIterator<Item = &'a [u8]>) -> Option<Self> {
        let mut policy = Self {
            access: StyleAccess {
                external: true,
                mask_images: true,
                inline_elements: true,
                inline_attributes: true,
            },
            external: Vec::new(),
            image: Vec::new(),
            secure_only: false,
        };
        let mut bytes = 0;
        let mut count = 0;
        for header in headers {
            bytes += header.len();
            if bytes > MAX_HEADERS_BYTES || !header.is_ascii() {
                return None;
            }
            for value in std::str::from_utf8(header).ok()?.split(',') {
                if value.trim().is_empty() {
                    continue;
                }
                count += 1;
                if count > MAX_POLICIES {
                    return None;
                }
                policy.intersect(value)?;
            }
        }
        Some(policy)
    }

    fn intersect(&mut self, value: &str) -> Option<()> {
        let (mut elements, mut attributes, mut styles, mut images, mut default) =
            (None, None, None, None, None);
        for directive in value.split(';') {
            let mut parts = directive.split_ascii_whitespace();
            let Some(name) = parts.next() else { continue };
            if !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            {
                return None;
            }
            match name.to_ascii_lowercase().as_str() {
                "style-src-elem" => {
                    elements.get_or_insert(parts);
                }
                "style-src-attr" => {
                    attributes.get_or_insert(parts);
                }
                "style-src" => {
                    styles.get_or_insert(parts);
                }
                "img-src" => {
                    images.get_or_insert(parts);
                }
                "default-src" => {
                    default.get_or_insert(parts);
                }
                // Sandbox origin changes need their own origin model.
                "sandbox" => return None,
                "upgrade-insecure-requests" => self.secure_only = true,
                _ => {}
            }
        }
        if let Some(parts) = images.or_else(|| default.clone()) {
            let tokens = parts.collect::<Vec<_>>();
            let sources = if has_none(&tokens) {
                Vec::new()
            } else {
                tokens.into_iter().filter_map(parse_source).collect()
            };
            self.access.mask_images &= !sources.is_empty();
            self.image.push(sources);
        }
        let fallback = styles.or(default);
        if let Some(parts) = elements.or_else(|| fallback.clone()) {
            let tokens = parts.collect::<Vec<_>>();
            self.access.inline_elements &= permits_inline(&tokens);
            let sources = if has_none(&tokens) {
                Vec::new()
            } else {
                tokens.into_iter().filter_map(parse_source).collect()
            };
            self.access.external &= !sources.is_empty();
            self.external.push(sources);
        }
        if let Some(parts) = attributes.or(fallback) {
            self.access.inline_attributes &= permits_inline(&parts.collect::<Vec<_>>());
        }
        Some(())
    }

    pub fn access(&self) -> StyleAccess {
        self.access
    }

    pub fn allows_url(&self, document: &Url, target: &Url) -> bool {
        self.access.external && self.allows_sources(&self.external, document, target)
    }

    pub fn allows_mask(&self, document: &Url, target: &Url) -> bool {
        self.access.mask_images && self.allows_sources(&self.image, document, target)
    }

    fn allows_sources(&self, lists: &[Vec<Source>], document: &Url, target: &Url) -> bool {
        if !matches!(target.scheme(), "http" | "https")
            || self.secure_only && target.scheme() != "https"
        {
            return false;
        }
        allows_sources(lists, document, target)
    }
}

fn allows_sources(lists: &[Vec<Source>], document: &Url, target: &Url) -> bool {
    lists.iter().all(|sources| {
        sources.iter().any(|source| match source {
            Source::SameOrigin => document.origin() == target.origin(),
            Source::Scheme(scheme) => target.scheme() == *scheme,
            Source::Origin(origin) => &target.origin() == origin,
            Source::Host { name, port } => {
                let default_port = if document.scheme() == "https" {
                    443
                } else {
                    80
                };
                target.scheme() == document.scheme()
                    && target.host_str() == Some(name.as_str())
                    && target.port_or_known_default() == Some(port.unwrap_or(default_port))
            }
        })
    })
}

#[derive(Clone, Debug, Default)]
pub struct FramePolicy {
    sources: Vec<Vec<Source>>,
    ancestors: Vec<Vec<Source>>,
    enforced: bool,
    blocked: bool,
    secure_only: bool,
}

impl FramePolicy {
    pub fn from_response_headers<'a>(headers: impl IntoIterator<Item = &'a [u8]>) -> Self {
        let mut policy = Self::default();
        let mut bytes = 0;
        let mut count = 0;
        for header in headers {
            bytes += header.len();
            if bytes > MAX_HEADERS_BYTES || !header.is_ascii() {
                policy.blocked = true;
                return policy;
            }
            for value in std::str::from_utf8(header)
                .unwrap()
                .split(',')
                .map(str::trim)
                .filter(|v| !v.is_empty())
            {
                policy.enforced = true;
                count += 1;
                if count > MAX_POLICIES {
                    policy.blocked = true;
                    return policy;
                }
                let (mut frame, mut child, mut default, mut ancestors) = (None, None, None, None);
                for directive in value.split(';') {
                    let mut parts = directive.split_ascii_whitespace();
                    match parts.next().map(str::to_ascii_lowercase).as_deref() {
                        Some("frame-src") => {
                            frame.get_or_insert(parts);
                        }
                        Some("child-src") => {
                            child.get_or_insert(parts);
                        }
                        Some("default-src") => {
                            default.get_or_insert(parts);
                        }
                        Some("frame-ancestors") => {
                            ancestors.get_or_insert(parts);
                        }
                        Some("sandbox") => policy.blocked = true,
                        Some("upgrade-insecure-requests") => policy.secure_only = true,
                        _ => {}
                    }
                }
                if let Some(parts) = frame.or(child).or(default) {
                    policy.sources.push(frame_sources(parts));
                }
                if let Some(parts) = ancestors {
                    policy.ancestors.push(frame_sources(parts));
                }
            }
        }
        policy
    }

    pub fn allows_url(&self, parent: &Url, destination: &Url) -> bool {
        !self.blocked
            && (!self.secure_only || destination.scheme() == "https")
            && allows_sources(&self.sources, parent, destination)
    }

    pub fn allows_srcdoc(&self) -> bool {
        !self.blocked && !self.enforced
    }

    pub fn allows_form_navigation(&self) -> bool {
        !self.blocked && !self.enforced
    }

    pub fn allows_embedding(&self, document: &Url, ancestor: Option<&Url>) -> bool {
        !self.blocked
            && ancestor.map_or(self.ancestors.is_empty(), |url| {
                allows_sources(&self.ancestors, document, url)
            })
    }

    pub fn has_ancestors_policy(&self) -> bool {
        !self.ancestors.is_empty()
    }
}

fn frame_sources<'a>(parts: impl Iterator<Item = &'a str>) -> Vec<Source> {
    let parts = parts.collect::<Vec<_>>();
    if has_none(&parts) {
        return Vec::new();
    }
    parts
        .into_iter()
        .flat_map(|part| {
            if part == "*" {
                [Some(Source::Scheme("http")), Some(Source::Scheme("https"))]
            } else {
                [parse_source(part), None]
            }
        })
        .flatten()
        .collect()
}

fn has_none(tokens: &[&str]) -> bool {
    tokens
        .iter()
        .any(|token| token.eq_ignore_ascii_case("'none'"))
}

fn permits_inline(tokens: &[&str]) -> bool {
    !has_none(tokens)
        && tokens
            .iter()
            .any(|token| token.eq_ignore_ascii_case("'unsafe-inline'"))
        && !tokens.iter().any(|token| {
            let lower = token.to_ascii_lowercase();
            ["'nonce-", "'sha256-", "'sha384-", "'sha512-"]
                .iter()
                .any(|prefix| lower.starts_with(prefix))
        })
}

fn parse_source(token: &str) -> Option<Source> {
    if token.eq_ignore_ascii_case("'self'") {
        return Some(Source::SameOrigin);
    }
    if token.eq_ignore_ascii_case("https:") {
        return Some(Source::Scheme("https"));
    }
    if token.eq_ignore_ascii_case("http:") {
        return Some(Source::Scheme("http"));
    }
    let (scheme, contents) = token
        .split_once("://")
        .map_or((None, token), |(scheme, rest)| (Some(scheme), rest));
    let authority = contents.strip_suffix('/').unwrap_or(contents);
    let (name, port) = match authority.split_once(':') {
        Some((name, port)) if port.bytes().all(|byte| byte.is_ascii_digit()) => {
            (name, Some(port.parse::<u16>().ok()?))
        }
        Some(_) => return None,
        None => (authority, None),
    };
    if !name
        .strip_suffix('.')
        .unwrap_or(name)
        .split('.')
        .all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
    {
        return None;
    }
    let url = Url::parse(&format!("{}://{authority}", scheme.unwrap_or("https"))).ok()?;
    // Avoid URL-parser canonicalization turning unusual numeric source names into IP grants.
    let url::Host::Domain(host) = url.host()? else {
        return None;
    };
    if !matches!(url.scheme(), "http" | "https") || !host.eq_ignore_ascii_case(name) {
        return None;
    }
    if scheme.is_some() {
        Some(Source::Origin(url.origin()))
    } else {
        Some(Source::Host {
            name: host.into(),
            port,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_sources_use_the_image_directive_and_intersect_each_header() {
        let page = Url::parse("https://web.test/index").unwrap();
        let same = Url::parse("https://web.test/icon.svg").unwrap();
        let cross = Url::parse("https://assets.test/icon.svg").unwrap();
        let policy = StylesheetPolicy::from_response_headers([
            b"default-src 'none'; style-src 'none'; img-src 'self' https://assets.test".as_slice(),
            b"default-src 'self'".as_slice(),
        ]);
        assert!(!policy.access().external);
        assert!(policy.access().mask_images);
        assert!(policy.allows_mask(&page, &same));
        assert!(!policy.allows_mask(&page, &cross));
        let deny = StylesheetPolicy::from_response_headers([
            b"default-src 'self'; img-src 'none'".as_slice()
        ]);
        assert!(!deny.access().mask_images);
        assert!(!deny.allows_mask(&page, &same));
    }

    #[test]
    fn narrows_stylesheet_sources_with_directive_precedence_and_intersection() {
        let policy = StylesheetPolicy::from_response_headers([
            b"default-src 'none'; style-src 'none'; style-src-elem 'self' https://assets.test; style-src-attr 'unsafe-inline'".as_slice(),
            b"style-src 'self' cdn.test".as_slice(),
        ]);
        let page = Url::parse("https://web.test/").unwrap();
        assert!(policy.access.external);
        assert!(!policy.access.inline_elements && !policy.access.inline_attributes);
        assert!(policy.allows_url(&page, &Url::parse("https://web.test/a.css").unwrap()));
        for denied in [
            "http://web.test/a.css",
            "https://assets.test/a.css",
            "https://cdn.test/a.css",
            "https://web.test:444/a.css",
        ] {
            assert!(
                !policy.allows_url(&page, &Url::parse(denied).unwrap()),
                "{denied}"
            );
        }
    }

    #[test]
    fn unsupported_sources_and_nonce_requirements_do_not_grant_other_urls_or_inline_css() {
        let policy = StylesheetPolicy::from_response_headers([
            b"script-src 'none'; style-src 'unsafe-inline' 'nonce-VGVzdA==' https://assets.test/private/ *.cdn.test assets.test:443".as_slice(),
        ]);
        let page = Url::parse("http://web.test/").unwrap();
        assert!(!policy.access.inline_elements && !policy.access.inline_attributes);
        for denied in [
            "https://assets.test/private/a.css",
            "https://sub.cdn.test/a.css",
            "http://assets.test/a.css",
        ] {
            assert!(
                !policy.allows_url(&page, &Url::parse(denied).unwrap()),
                "{denied}"
            );
        }
        assert!(policy.allows_url(&page, &Url::parse("http://assets.test:443/a.css").unwrap()));
        let script_only =
            StylesheetPolicy::from_response_headers([b"script-src 'none'".as_slice()]);
        assert!(
            script_only.access.external
                && script_only.access.inline_elements
                && script_only.access.inline_attributes
        );
    }

    #[test]
    fn ambiguous_hosts_and_required_https_do_not_grant_cleartext() {
        let policy = StylesheetPolicy::from_response_headers([
            b"style-src http: https://good.test: https://a..test https://127.1 https://[::1]; upgrade-insecure-requests".as_slice(),
        ]);
        let page = Url::parse("http://web.test/").unwrap();
        for denied in [
            "http://web.test/a.css",
            "https://good.test/a.css",
            "https://a..test/a.css",
            "https://127.0.0.1/a.css",
            "https://[::1]/a.css",
        ] {
            assert!(
                !policy.allows_url(&page, &Url::parse(denied).unwrap()),
                "{denied}"
            );
        }
    }
}
