//! Checked HTTP transport scoped to a single broker fetch transaction.
use super::{Broker, NAV_TIMEOUT, Result, canonical_ip};
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};
use url::{Host, Origin, Url};

pub(super) struct Transport<'a> {
    broker: &'a Broker,
    pinned: Option<PinnedClient>,
    connect_timeout: Duration,
    request_timeout: Duration,
}

struct Route {
    origin: Origin,
    addresses: Vec<SocketAddr>,
}
impl Route {
    fn matches(&self, url: &Url, addresses: &[SocketAddr]) -> bool {
        self.origin == url.origin() && self.addresses == addresses
    }
}

struct PinnedClient {
    route: Route,
    client: reqwest::Client,
}

impl<'a> Transport<'a> {
    pub(super) fn new(broker: &'a Broker, top_level_navigation: bool) -> Self {
        // A top-level document can use the owning navigation's existing
        // budget. Its remaining time still bounds DNS, every hop and body.
        let (connect_timeout, request_timeout) = if top_level_navigation {
            (NAV_TIMEOUT, NAV_TIMEOUT)
        } else {
            (Duration::from_secs(3), Duration::from_secs(5))
        };
        Self {
            broker,
            pinned: None,
            connect_timeout,
            request_timeout,
        }
    }

    fn client(&mut self, url: &Url, addresses: &[SocketAddr]) -> Result<&reqwest::Client> {
        if !self
            .pinned
            .as_ref()
            .is_some_and(|pin| pin.route.matches(url, addresses))
        {
            let mut builder = reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(self.connect_timeout)
                .pool_max_idle_per_host(1)
                .http1_max_headers(128)
                .user_agent(rook_protocol::USER_AGENT)
                .default_headers({
                    let mut headers = reqwest::header::HeaderMap::new();
                    headers.insert(
                        reqwest::header::ACCEPT_LANGUAGE,
                        reqwest::header::HeaderValue::from_static(rook_protocol::LANGUAGE),
                    );
                    headers
                })
                .tls_backend_preconfigured(self.broker.tls.clone());
            if let Some(Host::Domain(host)) = url.host() {
                builder = builder.resolve_to_addrs(host, addresses);
            }
            let client = builder
                .build()
                .map_err(|e| format!("HTTP client failed: {e}"))?;
            self.pinned = Some(PinnedClient {
                route: Route {
                    origin: url.origin(),
                    addresses: addresses.to_vec(),
                },
                client,
            });
        }
        Ok(&self.pinned.as_ref().expect("checked HTTP route").client)
    }

    pub(super) async fn send_checked(
        &mut self,
        url: &Url,
        method: &str,
        headers: &[(String, String)],
        body: Option<&[u8]>,
        budget: Duration,
        active: &dyn Fn() -> bool,
    ) -> Result<reqwest::Response> {
        if !active() {
            return Err("fetch canceled before transport".into());
        }
        let started = Instant::now();
        let addresses = self.broker.resolver.resolve(url, budget)?;
        self.broker.policy.validate(url, &addresses)?;
        if !active() {
            return Err("fetch canceled after DNS".into());
        }
        let client = self.client(url, &addresses)?;
        let method =
            reqwest::Method::from_bytes(method.as_bytes()).map_err(|_| "invalid HTTP method")?;
        let mut request = client.request(method, url.clone());
        for (name, value) in headers {
            let raw = value
                .chars()
                .map(|c| {
                    u8::try_from(c as u32).map_err(|_| "invalid HTTP header ByteString".to_string())
                })
                .collect::<Result<Vec<_>>>()?;
            request = request.header(
                reqwest::header::HeaderName::from_bytes(name.as_bytes())
                    .map_err(|_| "invalid HTTP header name")?,
                reqwest::header::HeaderValue::from_bytes(&raw)
                    .map_err(|_| "invalid HTTP header value")?,
            );
        }
        if let Some(body) = body {
            request = request.body(body.to_vec());
        }
        if !active() {
            return Err("fetch canceled before send".into());
        }
        let remaining = budget
            .checked_sub(started.elapsed())
            .filter(|left| !left.is_zero())
            .ok_or("navigation deadline exceeded")?;
        let response = request
            .timeout(remaining.min(self.request_timeout))
            .send()
            .await
            .map_err(|e| format!("navigation transport failed: {e}"))?;
        let peer = response
            .remote_addr()
            .ok_or("missing peer address; navigation refused")?;
        if !addresses
            .iter()
            .any(|a| canonical_ip(a.ip()) == canonical_ip(peer.ip()) && a.port() == peer.port())
        {
            return Err("connected peer did not match approved DNS addresses".into());
        }
        Ok(response)
    }

    pub(super) fn discard_unread(&mut self, response: &reqwest::Response) {
        // Redirect and preflight bodies are skipped. Only an empty body can
        // leave the connection eligible for another request in this fetch.
        if response.content_length() != Some(0) {
            self.pinned = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuse_requires_the_same_origin_and_approved_addresses() {
        let url = Url::parse("https://broker.example/start").unwrap();
        let addresses = [
            "[2001:db8::5]:443".parse().unwrap(),
            "192.0.2.5:443".parse().unwrap(),
        ];
        let route = Route {
            origin: url.origin(),
            addresses: addresses.to_vec(),
        };
        assert!(route.matches(&url.join("/next").unwrap(), &addresses));
        assert!(!route.matches(&url, &addresses[..1]));
        for changed in [
            "http://broker.example",
            "https://broker.example:8443",
            "https://other.example",
        ] {
            assert!(!route.matches(&Url::parse(changed).unwrap(), &addresses));
        }
    }
}
