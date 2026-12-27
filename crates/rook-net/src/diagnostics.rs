//! Honest, policy-compliant access diagnostics for HTTP navigations and errors.
//! Classifies blocks/challenges/rate-limits cleanly so AI agents know when to
//! wait, use a compatibility profile, use a user-configured proxy, or escalate
//! to the human user (never attempting to evade CAPTCHAs or access controls).
use reqwest::header::HeaderMap;
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessDiagnostic {
    pub status_class: String,
    pub http_status: Option<u16>,
    pub recommended_action: String,
    pub retry_after_seconds: Option<u64>,
    pub challenge_provider: Option<String>,
    pub cache_hit: bool,
    pub via_proxy: bool,
    pub compat_profile: String,
    pub detail: String,
}

impl AccessDiagnostic {
    pub fn classify_error(error: &str, via_proxy: bool, compat_profile: &str) -> Self {
        let lower = error.to_ascii_lowercase();
        let (status_class, action) = if lower.contains("dns")
            || lower.contains("timed out")
            || lower.contains("timeout")
            || lower.contains("deadline exceeded")
            || lower.contains("connection refused")
            || lower.contains("connection reset")
            || lower.contains("transport failed")
        {
            ("network_blocked_or_timeout", "try_user_configured_proxy")
        } else if lower.contains("non-public address") || lower.contains("port is not allowed") {
            ("policy_blocked", "check_network_policy")
        } else if lower.contains("redirect limit") {
            ("redirect_loop", "check_url_or_cookies")
        } else {
            ("navigation_error", "inspect_error")
        };
        Self {
            status_class: status_class.into(),
            http_status: None,
            recommended_action: action.into(),
            retry_after_seconds: None,
            challenge_provider: None,
            cache_hit: false,
            via_proxy,
            compat_profile: compat_profile.into(),
            detail: error.chars().take(256).collect(),
        }
    }

    pub fn classify_response(
        url: &Url,
        status: u16,
        headers: &HeaderMap,
        body_sample: &str,
        cache_hit: bool,
        via_proxy: bool,
        compat_profile: &str,
    ) -> Self {
        let retry_after = parse_retry_after(headers);
        let challenge = detect_challenge(status, headers, body_sample);
        let lower = body_sample.to_ascii_lowercase();
        let path_lower = url.path().to_ascii_lowercase();

        if let Some(provider) = challenge {
            return Self {
                status_class: "human_verification_required".into(),
                http_status: Some(status),
                recommended_action: "escalate_human_verification".into(),
                retry_after_seconds: retry_after,
                challenge_provider: Some(provider.into()),
                cache_hit,
                via_proxy,
                compat_profile: compat_profile.into(),
                detail: format!("Site presented a {provider} verification challenge"),
            };
        }

        if status == 429 || (status == 503 && retry_after.is_some()) {
            return Self {
                status_class: "rate_limited".into(),
                http_status: Some(status),
                recommended_action: "wait_retry_after".into(),
                retry_after_seconds: retry_after,
                challenge_provider: None,
                cache_hit,
                via_proxy,
                compat_profile: compat_profile.into(),
                detail: match retry_after {
                    Some(s) => format!("HTTP {status} rate limit; Retry-After {s}s"),
                    None => format!("HTTP {status} rate limit"),
                },
            };
        }

        if status == 401
            || headers.contains_key("www-authenticate")
            || (status == 200
                && (path_lower.contains("/login")
                    || path_lower.contains("/signin")
                    || path_lower.contains("/sign-in"))
                && lower.contains("type=\"password\""))
        {
            return Self {
                status_class: "auth_required".into(),
                http_status: Some(status),
                recommended_action: "escalate_user_login".into(),
                retry_after_seconds: None,
                challenge_provider: None,
                cache_hit,
                via_proxy,
                compat_profile: compat_profile.into(),
                detail: format!("Authentication required at {}", url.path()),
            };
        }

        if status == 451 {
            return Self {
                status_class: "geo_or_legal_blocked".into(),
                http_status: Some(status),
                recommended_action: "try_user_configured_proxy".into(),
                retry_after_seconds: None,
                challenge_provider: None,
                cache_hit,
                via_proxy,
                compat_profile: compat_profile.into(),
                detail: "HTTP 451 Unavailable For Legal Reasons / Geo-restricted".into(),
            };
        }

        let ua_hint = lower.contains("unsupported browser")
            || lower.contains("browser is not supported")
            || lower.contains("upgrade your browser")
            || lower.contains("please use chrome")
            || lower.contains("invalid user-agent")
            || lower.contains("user-agent");
        if (status == 406 || status == 403 || (status == 200 && ua_hint))
            && (status == 406 || ua_hint || compat_profile == "default")
        {
            let is_ua = status == 406 || ua_hint;
            if is_ua || (status == 403 && compat_profile == "default") {
                return Self {
                    status_class: "ua_or_header_rejected".into(),
                    http_status: Some(status),
                    recommended_action: if compat_profile == "default" {
                        "retry_with_compat_profile".into()
                    } else {
                        "try_user_configured_proxy".into()
                    },
                    retry_after_seconds: None,
                    challenge_provider: None,
                    cache_hit,
                    via_proxy,
                    compat_profile: compat_profile.into(),
                    detail: format!("HTTP {status} rejected default browser headers or User-Agent"),
                };
            }
        }

        if status == 403 {
            return Self {
                status_class: "ip_or_waf_blocked".into(),
                http_status: Some(status),
                recommended_action: if via_proxy {
                    "escalate_human_verification".into()
                } else {
                    "try_user_configured_proxy".into()
                },
                retry_after_seconds: retry_after,
                challenge_provider: None,
                cache_hit,
                via_proxy,
                compat_profile: compat_profile.into(),
                detail: "HTTP 403 Forbidden".into(),
            };
        }

        if matches!(status, 404 | 410) {
            return Self {
                status_class: "not_found".into(),
                http_status: Some(status),
                recommended_action: "check_url".into(),
                retry_after_seconds: None,
                challenge_provider: None,
                cache_hit,
                via_proxy,
                compat_profile: compat_profile.into(),
                detail: format!("HTTP {status} resource not found"),
            };
        }

        if status >= 500 {
            return Self {
                status_class: "server_error".into(),
                http_status: Some(status),
                recommended_action: "retry_later".into(),
                retry_after_seconds: retry_after,
                challenge_provider: None,
                cache_hit,
                via_proxy,
                compat_profile: compat_profile.into(),
                detail: format!("HTTP {status} upstream server error"),
            };
        }

        Self {
            status_class: "ok".into(),
            http_status: Some(status),
            recommended_action: "proceed".into(),
            retry_after_seconds: None,
            challenge_provider: None,
            cache_hit,
            via_proxy,
            compat_profile: compat_profile.into(),
            detail: if cache_hit {
                "Served from conditional ETag/Last-Modified cache (304)".into()
            } else {
                format!("HTTP {status} OK")
            },
        }
    }
}

pub fn parse_retry_after(headers: &HeaderMap) -> Option<u64> {
    let raw = headers.get("retry-after")?.to_str().ok()?.trim();
    raw.parse::<u64>().ok().map(|s| s.min(3600))
}

fn detect_challenge(status: u16, headers: &HeaderMap, body_sample: &str) -> Option<&'static str> {
    if headers
        .get("cf-mitigated")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("challenge"))
    {
        return Some("cloudflare_turnstile");
    }
    let lower = body_sample.to_ascii_lowercase();
    if lower.contains("challenges.cloudflare.com/turnstile")
        || lower.contains("cf-turnstile")
        || (matches!(status, 403 | 503)
            && lower.contains("just a moment...")
            && lower.contains("cloudflare"))
    {
        return Some("cloudflare_turnstile");
    }
    if (lower.contains("www.google.com/recaptcha") || lower.contains("g-recaptcha"))
        && (matches!(status, 403 | 429 | 503) || lower.contains("verify you are human"))
    {
        return Some("recaptcha");
    }
    if (lower.contains("hcaptcha.com/1/api.js") || lower.contains("h-captcha"))
        && (matches!(status, 403 | 429 | 503) || lower.contains("verify you are human"))
    {
        return Some("hcaptcha");
    }
    if matches!(status, 403 | 503)
        && (lower.contains("verify you are human")
            || lower.contains("checking your browser before accessing")
            || lower.contains("attention required! | cloudflare"))
    {
        return Some("waf_interstitial");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    #[test]
    fn classifies_challenge_rate_limit_ua_auth_and_network_errors() {
        let u = Url::parse("https://shop.example/item").unwrap();
        let mut h = HeaderMap::new();
        h.insert("cf-mitigated", HeaderValue::from_static("challenge"));
        let d = AccessDiagnostic::classify_response(&u, 403, &h, "", false, false, "default");
        assert_eq!(d.status_class, "human_verification_required");
        assert_eq!(d.recommended_action, "escalate_human_verification");
        assert_eq!(
            d.challenge_provider.as_deref(),
            Some("cloudflare_turnstile")
        );

        let mut h429 = HeaderMap::new();
        h429.insert("retry-after", HeaderValue::from_static("2"));
        let d429 = AccessDiagnostic::classify_response(&u, 429, &h429, "", false, false, "default");
        assert_eq!(d429.status_class, "rate_limited");
        assert_eq!(d429.retry_after_seconds, Some(2));
        assert_eq!(d429.recommended_action, "wait_retry_after");

        let d_ua = AccessDiagnostic::classify_response(
            &u,
            403,
            &HeaderMap::new(),
            "<h1>Unsupported browser — please use Chrome</h1>",
            false,
            false,
            "default",
        );
        assert_eq!(d_ua.status_class, "ua_or_header_rejected");
        assert_eq!(d_ua.recommended_action, "retry_with_compat_profile");

        let d_net = AccessDiagnostic::classify_error("DNS deadline exceeded", false, "default");
        assert_eq!(d_net.status_class, "network_blocked_or_timeout");
        assert_eq!(d_net.recommended_action, "try_user_configured_proxy");
    }
}
