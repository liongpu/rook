//! Bounded context-private HTTP state. Cookie authority never belongs to a page.
use super::site::{public_suffix, registrable, site};
use std::{
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
use url::{Host, Url};
const MAX_COOKIES: usize = 512;
const MAX_SITE: usize = 180;
const MAX_BYTES: usize = 256 * 1024;
const MAX_AGE: i64 = 400 * 24 * 60 * 60;
#[derive(Clone)]
pub struct CookieAccess {
    source_site: Option<String>,
    top_level: bool,
    tainted: bool,
}
impl CookieAccess {
    pub fn navigation(input: &Url, source: Option<&Url>, browser: bool) -> Self {
        Self {
            source_site: if browser {
                Some(site(input))
            } else {
                source.map(site)
            },
            top_level: true,
            tainted: false,
        }
    }
    pub fn resource(document: &Url) -> Self {
        Self {
            source_site: Some(site(document)),
            top_level: false,
            tainted: false,
        }
    }
    pub fn redirect(&mut self, previous: &Url, next: &Url) {
        self.tainted |= site(previous) != site(next);
    }
    fn same_site(&self, url: &Url) -> bool {
        !self.tainted && self.source_site.as_ref() == Some(&site(url))
    }
    fn partition(&self, url: &Url) -> Option<String> {
        if self.top_level {
            Some(site(url))
        } else {
            self.source_site.clone()
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
enum SameSite {
    Default,
    Lax,
    Strict,
    None,
}

#[derive(Clone, Debug)]
pub struct PersistedCookie {
    pub name: Vec<u8>,
    pub value: Vec<u8>,
    pub domain: String,
    pub site_bucket: String,
    pub path: String,
    pub host_only: bool,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: String,
    pub partition: Option<String>,
    pub expires: Option<i64>,
    pub created: i64,
}
#[derive(Clone)]
struct Cookie {
    name: Vec<u8>,
    value: Vec<u8>,
    domain: String,
    site_bucket: String,
    path: String,
    host_only: bool,
    secure: bool,
    http_only: bool,
    same_site: SameSite,
    partition: Option<String>,
    expires: Option<i64>,
    created: i64,
    order: u64,
    last: u64,
}
impl Cookie {
    fn bytes(&self) -> usize {
        self.name.len()
            + self.value.len()
            + self.domain.len()
            + self.site_bucket.len()
            + self.path.len()
            + self.partition.as_ref().map_or(0, String::len)
            + 96
    }
    fn bucket(&self) -> (&str, Option<&str>) {
        (&self.site_bucket, self.partition.as_deref())
    }
    fn key(&self, other: &Self) -> bool {
        self.name == other.name
            && self.domain == other.domain
            && self.path == other.path
            && self.host_only == other.host_only
            && self.partition == other.partition
    }
}
#[derive(Default)]
struct Jar {
    values: Vec<Cookie>,
    clock: u64,
}
#[derive(Default)]
pub struct CookieStore {
    jar: Mutex<Jar>,
}
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}
fn domain_match(host: &str, domain: &str) -> bool {
    host == domain
        || host.parse::<std::net::IpAddr>().is_err()
            && host
                .strip_suffix(domain)
                .is_some_and(|prefix| prefix.ends_with('.'))
}
fn path_match(path: &str, cookie: &str) -> bool {
    path == cookie
        || path
            .strip_prefix(cookie)
            .is_some_and(|tail| cookie.ends_with('/') || tail.starts_with('/'))
}
fn default_path(url: &Url) -> String {
    let p = url.path();
    p.rsplit_once('/')
        .map(|(head, _)| {
            if head.is_empty() {
                "/".into()
            } else {
                head.into()
            }
        })
        .unwrap_or_else(|| "/".into())
}
fn secure_url(url: &Url) -> bool {
    url.scheme() == "https"
        || match url.host() {
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            Some(Host::Domain(h)) => h == "localhost" || h.ends_with(".localhost"),
            None => false,
        }
}
fn trim(bytes: &[u8]) -> &[u8] {
    let a = bytes
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t'))
        .unwrap_or(bytes.len());
    let b = bytes
        .iter()
        .rposition(|b| !matches!(b, b' ' | b'\t'))
        .map_or(a, |i| i + 1);
    &bytes[a..b]
}
fn lower(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| b.to_ascii_lowercase() as char)
        .collect()
}
fn host(url: &Url) -> Option<String> {
    url.host().map(|h| match h {
        Host::Domain(h) => h.to_ascii_lowercase(),
        h => h.to_string().trim_matches(['[', ']']).to_string(),
    })
}
fn parse(url: &Url, raw: &[u8], access: &CookieAccess, http: bool, time: i64) -> Option<Cookie> {
    if raw.len() > 16 * 1024 || raw.iter().any(|&b| matches!(b,0..=8|10..=31|127)) {
        return None;
    }
    let mut fields = raw.split(|&b| b == b';');
    let pair = trim(fields.next()?);
    let (name, value) = pair
        .iter()
        .position(|&b| b == b'=')
        .map_or((&[][..], pair), |i| {
            (trim(&pair[..i]), trim(&pair[i + 1..]))
        });
    if name.len() + value.len() > 4096 || name.is_empty() && value.is_empty() {
        return None;
    }
    let request_host = host(url)?;
    let mut domain = request_host.clone();
    let mut host_only = true;
    let mut path = default_path(url);
    let mut secure = false;
    let mut http_only = false;
    let mut same_site = SameSite::Default;
    let mut expiry = None;
    let mut age = None;
    let mut partitioned = false;
    let mut root_path_attribute = false;
    let mut domain_attribute = None;
    for field in fields.take(128) {
        let field = trim(field);
        let (key, value) = field
            .iter()
            .position(|&b| b == b'=')
            .map_or((field, &[][..]), |i| {
                (trim(&field[..i]), trim(&field[i + 1..]))
            });
        if value.len() > 1024 {
            continue;
        }
        match lower(key).as_str() {
            "domain" => {
                if !value.is_empty() {
                    domain_attribute = Some(value.to_vec())
                }
            }
            "path" => {
                root_path_attribute = value == b"/";
                if value.starts_with(b"/") {
                    path = std::str::from_utf8(value).ok()?.into()
                } else {
                    path = default_path(url)
                }
            }
            "secure" => secure = true,
            "httponly" => http_only = true,
            "samesite" => {
                same_site = match lower(value).as_str() {
                    "strict" => SameSite::Strict,
                    "lax" => SameSite::Lax,
                    "none" => SameSite::None,
                    _ => SameSite::Default,
                }
            }
            "max-age" => {
                let negative = value.starts_with(b"-");
                let digits = if negative { &value[1..] } else { value };
                if !digits.is_empty() && digits.iter().all(u8::is_ascii_digit) {
                    age = Some(if negative {
                        0
                    } else {
                        digits
                            .iter()
                            .fold(0i64, |n, b| {
                                n.saturating_mul(10).saturating_add((b - b'0') as i64)
                            })
                            .min(MAX_AGE)
                    })
                }
            }
            "expires" => {
                if let Some(date) = cookie_date(value) {
                    expiry = Some(date)
                }
            }
            "partitioned" => partitioned = true,
            _ => {}
        }
    }
    if let Some(value) = domain_attribute {
        let value = value.strip_prefix(b".").unwrap_or(&value);
        let parsed = Host::parse(std::str::from_utf8(value).ok()?).ok()?;
        let candidate = match parsed {
            Host::Domain(h) => h,
            h => h.to_string().trim_matches(['[', ']']).to_string(),
        };
        if !domain_match(&request_host, &candidate) {
            return None;
        }
        if request_host.parse::<std::net::IpAddr>().is_ok() {
            // Browsers canonicalize a matching literal IP Domain as host-only;
            // IP hosts cannot acquire a wider subdomain cookie scope.
            domain = request_host.clone();
            host_only = true;
        } else if public_suffix(&candidate) {
            if candidate != request_host {
                return None;
            }
        } else {
            domain = candidate;
            host_only = false;
        }
    }
    if secure && !secure_url(url)
        || http_only && !http
        || same_site == SameSite::None && !secure
        || (!access.top_level && !access.same_site(url) && same_site != SameSite::None)
    {
        return None;
    }
    let lname = lower(name);
    let lvalue = lower(value);
    if name.is_empty()
        && ["__secure-", "__host-", "__http-"]
            .iter()
            .any(|p| lvalue.starts_with(p))
    {
        return None;
    }
    if lname.starts_with("__secure-") && (!secure || !secure_url(url)) {
        return None;
    }
    if lname.starts_with("__host-")
        && (!secure || !secure_url(url) || !host_only || path != "/" || !root_path_attribute)
    {
        return None;
    }
    if (lname.starts_with("__http-") || lname.starts_with("__host-http-"))
        && (!secure || !http_only || !secure_url(url))
    {
        return None;
    }
    let partition = if partitioned {
        if !secure {
            return None;
        }
        Some(access.partition(url)?)
    } else {
        None
    };
    let expires = if let Some(age) = age {
        Some(if age == 0 {
            time.saturating_sub(1)
        } else {
            time.saturating_add(age)
        })
    } else {
        expiry.map(|d| d.min(time.saturating_add(MAX_AGE)))
    };
    Some(Cookie {
        name: name.to_vec(),
        value: value.to_vec(),
        site_bucket: if domain.parse::<std::net::IpAddr>().is_ok() {
            domain.clone()
        } else {
            registrable(&domain)
        },
        domain,
        path,
        host_only,
        secure,
        http_only,
        same_site,
        partition,
        expires,
        created: time,
        order: 0,
        last: 0,
    })
}
impl Jar {
    fn purge(&mut self, time: i64) {
        self.values.retain(|c| c.expires.is_none_or(|t| t > time));
    }
    fn set(&mut self, url: &Url, raw: &[u8], access: &CookieAccess, http: bool, time: i64) {
        self.purge(time);
        let Some(mut cookie) = parse(url, raw, access, http, time) else {
            return;
        };
        if !secure_url(url)
            && self.values.iter().any(|old| {
                old.secure
                    && old.name == cookie.name
                    && old.partition == cookie.partition
                    && (domain_match(&cookie.domain, &old.domain)
                        || domain_match(&old.domain, &cookie.domain))
                    && path_match(&cookie.path, &old.path)
            })
        {
            return;
        }
        let old = self.values.iter().position(|c| c.key(&cookie));
        if let Some(i) = old {
            if !http && self.values[i].http_only {
                return;
            }
            cookie.order = self.values[i].order;
            cookie.created = self.values[i].created;
            self.values.remove(i);
        }
        if cookie.expires.is_some_and(|t| t <= time) {
            return;
        }
        self.clock = self.clock.saturating_add(1);
        cookie.last = self.clock;
        if old.is_none() {
            cookie.order = self.clock
        }
        self.values.push(cookie);
        loop {
            let newest = self.values.last().unwrap();
            let bucket = newest.bucket();
            let count = self.values.iter().filter(|c| c.bucket() == bucket).count();
            let site_over = count > MAX_SITE;
            let over = site_over
                || self.values.len() > MAX_COOKIES
                || self.values.iter().map(Cookie::bytes).sum::<usize>() > MAX_BYTES;
            if !over {
                break;
            }
            let remove = self
                .values
                .iter()
                .enumerate()
                .filter(|(_, c)| !site_over || c.bucket() == bucket)
                .min_by_key(|(_, c)| (site_over && c.secure, c.last))
                .map(|(i, _)| i)
                .unwrap();
            self.values.remove(remove);
        }
    }
    fn header(
        &mut self,
        url: &Url,
        access: &CookieAccess,
        safe: bool,
        http: bool,
        time: i64,
    ) -> Vec<u8> {
        self.purge(time);
        if self.values.is_empty() {
            return Vec::new();
        }
        let Some(host) = host(url) else {
            return Vec::new();
        };
        let same = access.same_site(url);
        let partition = access.partition(url);
        let mut indices = self
            .values
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                (if c.host_only {
                    c.domain == host
                } else {
                    domain_match(&host, &c.domain)
                }) && path_match(url.path(), &c.path)
                    && (!c.secure || secure_url(url))
                    && (!c.http_only || http)
                    && c.partition
                        .as_ref()
                        .is_none_or(|p| Some(p) == partition.as_ref())
                    && (!http
                        || match c.same_site {
                            SameSite::None => true,
                            SameSite::Strict => same,
                            SameSite::Lax => same || access.top_level && safe,
                            SameSite::Default => {
                                same || access.top_level
                                    && (safe || time.saturating_sub(c.created) <= 120)
                            }
                        })
            })
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        indices.sort_by_key(|&i| {
            (
                std::cmp::Reverse(self.values[i].path.len()),
                self.values[i].order,
            )
        });
        self.clock = self.clock.saturating_add(1);
        let mut out = Vec::new();
        for i in indices {
            let c = &mut self.values[i];
            if out.len() + c.name.len() + c.value.len() + 3 > 16 * 1024 {
                continue;
            }
            c.last = self.clock;
            if !out.is_empty() {
                out.extend_from_slice(b"; ")
            }
            if !c.name.is_empty() {
                out.extend_from_slice(&c.name);
                out.push(b'=')
            }
            out.extend_from_slice(&c.value);
        }
        out
    }
}
impl CookieStore {
    pub fn export_snapshot(&self) -> Vec<PersistedCookie> {
        let current = now();
        let Ok(jar) = self.jar.lock() else {
            return Vec::new();
        };
        jar.values
            .iter()
            .filter(|c| c.expires.is_none_or(|exp| exp > current))
            .map(|c| PersistedCookie {
                name: c.name.clone(),
                value: c.value.clone(),
                domain: c.domain.clone(),
                site_bucket: c.site_bucket.clone(),
                path: c.path.clone(),
                host_only: c.host_only,
                secure: c.secure,
                http_only: c.http_only,
                same_site: match c.same_site {
                    SameSite::Default => "default",
                    SameSite::Lax => "lax",
                    SameSite::Strict => "strict",
                    SameSite::None => "none",
                }
                .to_owned(),
                partition: c.partition.clone(),
                expires: c.expires,
                created: c.created,
            })
            .collect()
    }
    pub fn import_snapshot(&self, items: Vec<PersistedCookie>) {
        let current = now();
        let Ok(mut jar) = self.jar.lock() else {
            return;
        };
        for item in items {
            if jar.values.len() >= MAX_COOKIES {
                break;
            }
            if item.name.len() + item.value.len() > 4096 {
                continue;
            }
            if item.expires.is_some_and(|exp| exp <= current) {
                continue;
            }
            jar.clock = jar.clock.saturating_add(1);
            let same_site = match item.same_site.as_str() {
                "lax" => SameSite::Lax,
                "strict" => SameSite::Strict,
                "none" => SameSite::None,
                _ => SameSite::Default,
            };
            let cookie = Cookie {
                name: item.name,
                value: item.value,
                domain: item.domain,
                site_bucket: item.site_bucket,
                path: item.path,
                host_only: item.host_only,
                secure: item.secure,
                http_only: item.http_only,
                same_site,
                partition: item.partition,
                expires: item.expires,
                created: item.created,
                order: jar.clock,
                last: jar.clock,
            };
            let existing_bytes: usize = jar.values.iter().map(Cookie::bytes).sum();
            if existing_bytes.saturating_add(cookie.bytes()) > MAX_BYTES {
                break;
            }
            if let Some(pos) = jar.values.iter().position(|c| c.key(&cookie)) {
                jar.values[pos] = cookie;
            } else {
                jar.values.push(cookie);
            }
        }
    }
    pub fn clear(&self) {
        if let Ok(mut jar) = self.jar.lock() {
            *jar = Jar::default()
        }
    }
    pub(crate) fn request_header(&self, url: &Url, access: &CookieAccess, safe: bool) -> String {
        self.jar
            .lock()
            .map(|mut jar| {
                jar.header(url, access, safe, true, now())
                    .into_iter()
                    .map(char::from)
                    .collect()
            })
            .unwrap_or_default()
    }
    pub(crate) fn response(
        &self,
        url: &Url,
        headers: &reqwest::header::HeaderMap,
        access: &CookieAccess,
        active: &dyn Fn() -> bool,
    ) {
        if let Ok(mut jar) = self.jar.lock() {
            for value in headers.get_all("set-cookie") {
                if !active() {
                    return;
                }
                jar.set(url, value.as_bytes(), access, true, now());
            }
        }
    }
    pub fn document_get(&self, input: &str) -> super::Result<String> {
        let url = super::checked_url(input)?;
        let bytes = self
            .jar
            .lock()
            .map_err(|_| "cookie store poisoned")?
            .header(&url, &CookieAccess::resource(&url), true, false, now());
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
    pub fn document_set(&self, input: &str, value: &str) -> super::Result<()> {
        let url = super::checked_url(input)?;
        self.jar.lock().map_err(|_| "cookie store poisoned")?.set(
            &url,
            value.as_bytes(),
            &CookieAccess::resource(&url),
            false,
            now(),
        );
        Ok(())
    }
}
// RFC cookie dates use delimiter-separated fields and do not depend on locale.
fn cookie_date(value: &[u8]) -> Option<i64> {
    let tokens = value
        .split(|&b| b == 9 || matches!(b,0x20..=0x2f|0x3b..=0x40|0x5b..=0x60|0x7b..=0x7e))
        .filter(|s| !s.is_empty());
    let (mut hms, mut day, mut month, mut year) = (None, None, None, None);
    fn digits(s: &[u8], min: usize, max: usize) -> Option<u32> {
        let n = s.iter().take_while(|b| b.is_ascii_digit()).count();
        if n < min || n > max {
            return None;
        }
        Some(s[..n].iter().fold(0, |v, b| v * 10 + (b - b'0') as u32))
    }
    for token in tokens {
        if hms.is_none() {
            let mut parts = token.split(|&b| b == b':');
            if let (Some(h), Some(m), Some(s), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
                && h.iter().all(u8::is_ascii_digit)
                && m.iter().all(u8::is_ascii_digit)
                && let (Some(h), Some(m), Some(s)) =
                    (digits(h, 1, 2), digits(m, 1, 2), digits(s, 1, 2))
            {
                hms = Some((h, m, s));
                continue;
            }
        }
        if day.is_none()
            && let Some(v) = digits(token, 1, 2)
        {
            day = Some(v);
            continue;
        }
        if month.is_none() && token.len() >= 3 {
            let prefix = lower(&token[..3]);
            if let Some(i) = [
                "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
            ]
            .iter()
            .position(|&s| s == prefix)
            {
                month = Some(i as u32 + 1);
                continue;
            }
        }
        if year.is_none()
            && let Some(v) = digits(token, 2, 4)
        {
            year = Some(v)
        }
    }
    let (h, m, s) = hms?;
    let d = day?;
    let mo = month?;
    let mut y = year?;
    if y < 70 {
        y += 2000
    } else if y < 100 {
        y += 1900
    }
    if y < 1601 || h > 23 || m > 59 || s > 59 || d == 0 {
        return None;
    }
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if d > days[mo as usize - 1] {
        return None;
    }
    let y = y as i64 - i64::from(mo <= 2);
    let era = y / 400;
    let yo = y - era * 400;
    let mp = mo as i64 + if mo > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yo * 365 + yo / 4 - yo / 100 + doy;
    Some((era * 146097 + doe - 719468) * 86400 + h as i64 * 3600 + m as i64 * 60 + s as i64)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn u(input: &str) -> Url {
        Url::parse(input).unwrap()
    }
    fn ctx(url: &str) -> CookieAccess {
        CookieAccess::resource(&u(url))
    }
    fn raw(j: &mut Jar, url: &str, access: &CookieAccess, time: i64) -> String {
        String::from_utf8(j.header(&u(url), access, true, true, time)).unwrap()
    }
    #[test]
    fn cookie_host_domain_path_port_and_order_are_browser_scoped() {
        let mut j = Jar::default();
        let url = "https://a.example.com/account/start";
        let a = ctx(url);
        j.set(&u(url), b"sid=root; Path=/", &a, true, 1000);
        j.set(&u(url), b"sid=account", &a, true, 1001);
        j.set(
            &u(url),
            b"wide=yes; Domain=example.com; Path=/",
            &a,
            true,
            1002,
        );
        assert_eq!(
            raw(&mut j, "https://a.example.com:444/account/next", &a, 1003),
            "sid=account; sid=root; wide=yes"
        );
        assert_eq!(
            raw(&mut j, "https://b.example.com/account/next", &a, 1003),
            "wide=yes"
        );
        assert_eq!(
            raw(&mut j, "https://a.example.com/accounts", &a, 1003),
            "sid=root; wide=yes"
        );
    }
    #[test]
    fn cookie_expiry_max_age_precedence_and_dates_are_bounded() {
        assert_eq!(
            cookie_date(b"Wed, 09 Jun 2021 10:18:14 GMT"),
            Some(1623233894)
        );
        assert_eq!(
            cookie_date(b"Wednesday, 09-Jun-21 10:18:14 GMT"),
            Some(1623233894)
        );
        assert!(cookie_date(b"Fri, 30 Feb 2024 01:00:00 GMT").is_none());
        let mut j = Jar::default();
        let url = u("https://a.example/");
        let a = CookieAccess::resource(&url);
        j.set(
            &url,
            b"a=1; Max-Age=2; Expires=Wed, 09 Jun 2021 10:18:14 GMT",
            &a,
            true,
            1700000000,
        );
        assert_eq!(j.values[0].expires, Some(1700000002));
        j.set(&url, b"a=deleted; Max-Age=-9", &a, true, 1700000001);
        assert!(j.values.is_empty());
        j.set(
            &url,
            b"long=v; Max-Age=999999999999999999999999999999999999999",
            &a,
            true,
            1700000000,
        );
        assert_eq!(j.values[0].expires, Some(1700000000 + MAX_AGE));
        assert!(
            j.header(&url, &a, true, true, 1700000000 + MAX_AGE)
                .is_empty()
        );
    }
    #[test]
    fn cookie_psl_idna_domain_and_private_suffix_rejection() {
        let mut j = Jar::default();
        let url = u("https://a.user.github.io/");
        let a = CookieAccess::resource(&url);
        for data in [
            b"x=1; Domain=github.io".as_slice(),
            b"x=1; Domain=io",
            b"x=1; Domain=evil.example",
        ] {
            j.set(&url, data, &a, true, 1000)
        }
        assert!(j.values.is_empty());
        j.set(&url, b"x=1; Domain=.user.github.io", &a, true, 1000);
        assert_eq!(j.values.len(), 1);
        let idn = u("https://a.xn--85x722f.com.cn/");
        j.set(
            &idn,
            "idn=1; Domain=食狮.com.cn".as_bytes(),
            &CookieAccess::resource(&idn),
            true,
            1000,
        );
        assert_eq!(j.values.len(), 2);
        j.set(
            &url,
            b"last=ok; Domain=evil.example; Domain=user.github.io",
            &a,
            true,
            1000,
        );
        assert_eq!(j.values.len(), 3);
    }
    #[test]
    fn cookie_secure_httponly_prefix_and_non_http_overwrite_guards() {
        let mut j = Jar::default();
        let secure = u("https://a.example/path");
        let a = CookieAccess::resource(&secure);
        j.set(
            &secure,
            b"sid=secret; Secure; HttpOnly; Path=/",
            &a,
            true,
            1000,
        );
        j.set(&secure, b"sid=forged; Path=/", &a, false, 1001);
        assert_eq!(raw(&mut j, "https://a.example/", &a, 1002), "sid=secret");
        assert!(j.header(&secure, &a, true, false, 1002).is_empty());
        let insecure = u("http://a.example/path");
        j.set(
            &insecure,
            b"sid=overlay; Path=/",
            &CookieAccess::resource(&insecure),
            true,
            1003,
        );
        assert_eq!(j.values.len(), 1);
        for bad in [
            b"__Secure-x=1".as_slice(),
            b"__Host-x=1; Secure; Path=/x",
            b"__Http-x=1; Secure",
            b"__Host-x=1; Secure; Domain=a.example; Path=/",
        ] {
            j.set(&secure, bad, &a, true, 1004)
        }
        assert_eq!(j.values.len(), 1);
        j.set(
            &secure,
            b"__Host-Http-ok=1; Path=/; Secure; HttpOnly",
            &a,
            true,
            1005,
        );
        assert_eq!(j.values.len(), 2);
    }
    #[test]
    fn cookie_same_site_default_grace_explicit_lax_strict_and_redirect_taint() {
        let mut j = Jar::default();
        let a = u("https://a.example/");
        let own = CookieAccess::resource(&a);
        for raw in [
            b"strict=1; Secure; SameSite=Strict".as_slice(),
            b"lax=1; Secure; SameSite=Lax",
            b"recent=1; Secure",
            b"none=1; Secure; SameSite=None",
        ] {
            j.set(&a, raw, &own, true, 1000)
        }
        let b = u("https://b.test/");
        let sub = CookieAccess::resource(&b);
        assert_eq!(
            String::from_utf8(j.header(&a, &sub, true, true, 1001)).unwrap(),
            "none=1"
        );
        let mut top = CookieAccess::navigation(&a, Some(&b), false);
        assert_eq!(
            String::from_utf8(j.header(&a, &top, false, true, 1001)).unwrap(),
            "recent=1; none=1"
        );
        assert_eq!(
            String::from_utf8(j.header(&a, &top, false, true, 1201)).unwrap(),
            "none=1"
        );
        assert_eq!(
            String::from_utf8(j.header(&a, &top, true, true, 1201)).unwrap(),
            "lax=1; recent=1; none=1"
        );
        top.redirect(&a, &b);
        top.redirect(&b, &a);
        assert!(!top.same_site(&a));
    }
    #[test]
    fn cookie_partition_key_and_cross_site_setting_restrictions() {
        let mut j = Jar::default();
        let url = u("https://service.test/");
        let first = ctx("https://a.example/");
        j.set(&url, b"blocked=1; SameSite=Lax", &first, true, 1000);
        assert!(j.values.is_empty());
        j.set(
            &url,
            b"chip=1; Secure; SameSite=None; Partitioned",
            &first,
            true,
            1000,
        );
        assert_eq!(raw(&mut j, url.as_str(), &first, 1001), "chip=1");
        assert_eq!(
            raw(&mut j, url.as_str(), &ctx("https://b.example/"), 1001),
            ""
        );
        assert!(
            j.header(
                &url,
                &CookieAccess::navigation(&url, None, true),
                true,
                true,
                1001
            )
            .is_empty()
        );
    }
    #[test]
    fn cookie_eviction_bytes_counts_and_header_are_independent_bounds() {
        let mut j = Jar::default();
        let url = u("https://a.example/");
        let a = CookieAccess::resource(&url);
        for n in 0..300 {
            j.set(
                &url,
                format!("k{n}={}; Path=/", "x".repeat(2000)).as_bytes(),
                &a,
                true,
                1000,
            )
        }
        assert!(j.values.len() <= MAX_SITE);
        assert!(j.values.iter().map(Cookie::bytes).sum::<usize>() <= MAX_BYTES);
        assert!(j.header(&url, &a, true, true, 1001).len() <= 16 * 1024);
        let before = j.values.len();
        j.set(&url, &vec![b'x'; 4097], &a, true, 1000);
        assert_eq!(j.values.len(), before);
    }
    #[test]
    fn cookie_raw_octets_controls_and_store_instances_are_isolated() {
        let url = u("http://127.0.0.1:9000/");
        let a = CookieAccess::resource(&url);
        let mut one = Jar::default();
        let mut two = Jar::default();
        one.set(&url, b"byte=\xff; Path=/", &a, true, 1000);
        one.set(&url, b"bad=a\r\nb", &a, true, 1000);
        assert_eq!(one.header(&url, &a, true, true, 1000), b"byte=\xff");
        assert!(two.header(&url, &a, true, true, 1000).is_empty());
        one.set(&url, b"loopback=1; Secure; SameSite=None", &a, true, 1000);
        assert_eq!(one.values.len(), 2);
    }
    #[test]
    fn cookie_bounded_malformed_corpus_preserves_jar_and_wire_invariants() {
        let url = u("https://a.example/path/child");
        let access = CookieAccess::resource(&url);
        let mut jar = Jar::default();
        let mut seed = 0x524f4f4b_u64;
        for index in 0..4096 {
            let mut value = format!("k{}=", index % 600).into_bytes();
            for _ in 0..(index % 129) {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                value.push(seed as u8);
            }
            value.extend_from_slice(
                [
                    b"; Path=/".as_slice(),
                    b"; Domain=com",
                    b"; Max-Age=0",
                    b"; Secure; HttpOnly",
                    b"; SameSite=None; Partitioned",
                ][index % 5],
            );
            jar.set(&url, &value, &access, index % 2 == 0, 1700000000);
            assert!(jar.values.len() <= MAX_COOKIES);
            assert!(jar.values.iter().map(Cookie::bytes).sum::<usize>() <= MAX_BYTES);
            let wire = jar.header(&url, &access, true, true, 1700000000);
            assert!(wire.len() <= 16 * 1024);
            assert!(!wire.iter().any(|b| matches!(b, 0..=8 | 10..=31 | 127)));
            assert!(
                jar.values
                    .iter()
                    .all(|c| c.name.len() + c.value.len() <= 4096)
            );
        }
    }
}
