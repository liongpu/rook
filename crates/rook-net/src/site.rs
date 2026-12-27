//! Schemeful sites from the pinned full ICANN/private PSL. No runtime IO.
use url::{Host, Url};
include!(concat!(env!("OUT_DIR"), "/psl.rs"));
pub(super) fn suffix_labels(host: &str) -> usize {
    let host = host.strip_suffix('.').unwrap_or(host);
    let labels: Vec<_> = host.split('.').collect();
    let mut suffix = 1;
    for (i, _) in labels.iter().enumerate() {
        let tail = labels[i..].join(".");
        let count = labels.len() - i;
        if EXCEPTION.binary_search(&tail.as_str()).is_ok() {
            return count - 1;
        }
        if NORMAL.binary_search(&tail.as_str()).is_ok() {
            suffix = suffix.max(count)
        }
        if i > 0 && WILDCARD.binary_search(&tail.as_str()).is_ok() {
            suffix = suffix.max(count + 1)
        }
    }
    suffix
}
pub(super) fn registrable(host: &str) -> String {
    let host = host.strip_suffix('.').unwrap_or(host);
    let labels: Vec<_> = host.split('.').collect();
    let suffix = suffix_labels(host);
    labels[labels.len().saturating_sub(suffix + 1)..].join(".")
}
pub(super) fn site(url: &Url) -> String {
    let host = match url.host() {
        Some(Host::Domain(h)) => registrable(h),
        Some(h) => h.to_string(),
        None => String::new(),
    };
    format!("{}://{}", url.scheme(), host)
}
pub(super) fn public_suffix(host: &str) -> bool {
    host.strip_suffix('.').unwrap_or(host).split('.').count() == suffix_labels(host)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn psl_handles_full_private_wildcard_exception_and_idna_rules() {
        assert_eq!(registrable("a.b.example.co.uk"), "example.co.uk");
        assert!(public_suffix("co.uk"));
        assert!(public_suffix("github.io"));
        assert_eq!(registrable("a.user.github.io"), "user.github.io");
        assert!(public_suffix("a.ck"));
        assert_eq!(registrable("x.www.ck"), "www.ck");
        assert!(!public_suffix("www.ck"));
        let a = Url::parse("https://食狮.com.cn:443/a").unwrap();
        assert_eq!(site(&a), "https://xn--85x722f.com.cn");
        assert_ne!(site(&a), site(&Url::parse("http://食狮.com.cn/").unwrap()));
        assert_eq!(
            site(&Url::parse("http://127.0.0.1:123/a").unwrap()),
            "http://127.0.0.1"
        );
    }
    #[test]
    fn official_psl_corpus_and_trailing_dot_site_boundaries() {
        fn canonical(value: &str) -> Option<String> {
            match Host::parse(value).ok()? {
                Host::Domain(host) => Some(host),
                _ => None,
            }
        }
        let source = include_str!("../data/test_psl.txt");
        let mut count = 0;
        for line in source.lines().map(str::trim) {
            let Some(args) = line
                .strip_prefix("checkPublicSuffix(")
                .and_then(|s| s.strip_suffix(");"))
            else {
                continue;
            };
            let (input, want) = args.split_once(", ").unwrap();
            let input = input.strip_prefix('\'').and_then(|s| s.strip_suffix('\''));
            let want = want
                .strip_prefix('\'')
                .and_then(|s| s.strip_suffix('\''))
                .and_then(canonical);
            let actual = input
                .filter(|s| !s.starts_with('.'))
                .and_then(canonical)
                .filter(|s| !public_suffix(s))
                .map(|s| registrable(&s));
            assert_eq!(actual, want, "official PSL case {line}");
            count += 1;
        }
        assert!(count >= 70);
        assert_eq!(
            site(&Url::parse("https://a.example.com./").unwrap()),
            "https://example.com"
        );
        assert_ne!(
            site(&Url::parse("https://evil.com./").unwrap()),
            site(&Url::parse("https://bank.com./").unwrap())
        );
        assert!(public_suffix("com."));
    }
}
