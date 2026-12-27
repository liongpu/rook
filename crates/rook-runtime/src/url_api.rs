//! Public URL manipulation is data-only. It never reads or grants document IO.
use serde::Deserialize;
use serde_json::{Value, json};
use url::{Url, quirks};

const BYTES: usize = 64 * 1024;
const OPERATIONS: usize = 16384;
const OBJECTS: usize = 4096;
const OUTPUT_BYTES: usize = 8 * 1024 * 1024;
#[derive(Default)]
pub(crate) struct Budget {
    operations: usize,
    objects: usize,
    output_bytes: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Parse {
    input: String,
    base: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Set {
    href: String,
    property: String,
    value: String,
}
fn bounded(text: &str) -> Result<(), String> {
    if text.len() > BYTES {
        return Err("QuotaExceededError: URL byte limit exceeded".into());
    }
    Ok(())
}
fn record(u: &Url) -> Value {
    json!({"href":quirks::href(u),"origin":quirks::origin(u),
        "protocol":quirks::protocol(u),"username":quirks::username(u),
        "password":quirks::password(u),"host":quirks::host(u),
        "hostname":quirks::hostname(u),"port":quirks::port(u),
        "pathname":quirks::pathname(u),"search":quirks::search(u),
        "hash":quirks::hash(u),"query":u.query().unwrap_or("")})
}
pub(crate) fn operation(budget: &mut Budget, kind: &str, input: &str) -> Result<Value, String> {
    if budget.operations >= OPERATIONS {
        return Err("QuotaExceededError: URL operation budget exceeded".into());
    }
    budget.operations += 1;
    let url = match kind {
        "url_parse" | "url_check" => {
            let p: Parse = serde_json::from_str(input).map_err(|_| "invalid URL parse request")?;
            bounded(&p.input)?;
            if let Some(base) = &p.base {
                bounded(base)?;
            }
            let parsed = (|| {
                let base = p.base.as_deref().map(Url::parse).transpose().ok()?;
                Url::options().base_url(base.as_ref()).parse(&p.input).ok()
            })();
            if kind == "url_check" {
                if let Some(u) = &parsed {
                    bounded(u.as_str())?;
                }
                return Ok(json!(parsed.is_some()));
            }
            let Some(u) = parsed else {
                return Ok(Value::Null);
            };
            if budget.objects >= OBJECTS {
                return Err("QuotaExceededError: URL object budget exceeded".into());
            }
            u
        }
        "url_set" => {
            let p: Set = serde_json::from_str(input).map_err(|_| "invalid URL setter request")?;
            bounded(&p.href)?;
            bounded(&p.value)?;
            let mut u = Url::parse(&p.href).map_err(|_| "invalid current URL")?;
            match p.property.as_str() {
                "href" => {
                    quirks::set_href(&mut u, &p.value).map_err(|_| "TypeError: Invalid URL")?
                }
                "protocol" => {
                    let _ = quirks::set_protocol(&mut u, &p.value);
                }
                "username" => {
                    let _ = quirks::set_username(&mut u, &p.value);
                }
                "password" => {
                    let _ = quirks::set_password(&mut u, &p.value);
                }
                "host" => {
                    let _ = quirks::set_host(&mut u, &p.value);
                }
                "hostname" => {
                    let _ = quirks::set_hostname(&mut u, &p.value);
                }
                "port" => {
                    let _ = quirks::set_port(&mut u, &p.value);
                }
                "pathname" => quirks::set_pathname(&mut u, &p.value),
                "search" => quirks::set_search(&mut u, &p.value),
                "hash" => quirks::set_hash(&mut u, &p.value),
                _ => return Err("invalid URL property".into()),
            }
            u
        }
        _ => return Err("invalid public URL operation".into()),
    };
    bounded(url.as_str())?;
    let value = record(&url);
    let bytes = value.to_string().len();
    if budget.output_bytes.saturating_add(bytes) > OUTPUT_BYTES {
        return Err("QuotaExceededError: URL cumulative output budget exceeded".into());
    }
    budget.output_bytes += bytes;
    if kind == "url_parse" {
        budget.objects += 1;
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical_hosts_keep_forbidden_bytes_and_numeric_addresses_unambiguous() {
        let bytes = (0u8..=32).chain([
            127, b'#', b'%', b'/', b':', b'<', b'>', b'?', b'@', b'[', b'\\', b']', b'^', b'|',
        ]);
        for byte in bytes {
            assert!(
                Url::parse(&format!("http://a%{byte:02X}b.test/")).is_err(),
                "encoded forbidden host byte {byte}"
            );
        }
        for host in ["2130706433", "0x7f000001", "0177.0.0.1", "127.1"] {
            let u = Url::parse(&format!("http://{host}/")).unwrap();
            assert_eq!(u.host_str(), Some("127.0.0.1"));
            assert_eq!(u.origin().ascii_serialization(), "http://127.0.0.1");
        }
        assert!(Url::parse("http://a.999/").is_err());
        assert_eq!(
            Url::parse("https://XN--/").unwrap().host_str(),
            Some("xn--")
        );
    }
    #[test]
    fn complete_pinned_parser_data() {
        let mut bad = Vec::new();
        // JSON-only Rust adapter; lone-surrogate JS-only data runs through V8.
        for (name, data) in [(
            "parser",
            include_str!("../../../benchmarks/vendor/wpt-urltestdata.json"),
        )] {
            let rows: Vec<Value> = serde_json::from_str(data).unwrap();
            for (index, row) in rows.iter().enumerate().filter(|(_, row)| row.is_object()) {
                let request = json!({"input":row["input"],"base":row["base"]});
                let actual =
                    operation(&mut Budget::default(), "url_parse", &request.to_string()).unwrap();
                if row["failure"] == true {
                    if !actual.is_null() {
                        bad.push(format!("{name}:{index}: expected parse failure"));
                    }
                } else {
                    for key in [
                        "href", "origin", "protocol", "username", "password", "host", "hostname",
                        "port", "pathname", "search", "hash",
                    ] {
                        if let Some(expected) = row.get(key)
                            && actual[key] != *expected
                        {
                            bad.push(format!(
                                "{name}:{index}:{key}: {:?} != {:?}",
                                actual[key], expected
                            ));
                            break;
                        }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{} parser differences: {bad:#?}", bad.len());
    }
    #[test]
    fn complete_pinned_setter_data() {
        let rows: Value = serde_json::from_str(include_str!(
            "../../../benchmarks/vendor/wpt-setters_tests.json"
        ))
        .unwrap();
        let mut bad = Vec::new();
        for (property, cases) in rows.as_object().unwrap() {
            if property == "comment" {
                continue;
            }
            for (index, row) in cases.as_array().unwrap().iter().enumerate() {
                let mut budget = Budget::default();
                let parsed = operation(
                    &mut budget,
                    "url_parse",
                    &json!({"input":row["href"],"base":null}).to_string(),
                )
                .unwrap();
                let actual = operation(
                    &mut budget,
                    "url_set",
                    &json!({"href":parsed["href"],"property":property,"value":row["new_value"]})
                        .to_string(),
                )
                .unwrap();
                for (key, expected) in row["expected"].as_object().unwrap() {
                    if actual[key] != *expected {
                        bad.push(format!(
                            "{property}:{index}:{key}: {:?} != {:?}",
                            actual[key], expected
                        ));
                        break;
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{} setter differences: {bad:#?}", bad.len());
    }
    #[test]
    fn parser_has_no_document_base_and_validates_even_unused_base() {
        let mut b = Budget::default();
        assert!(
            operation(&mut b, "url_parse", r#"{"input":"relative","base":null}"#)
                .unwrap()
                .is_null()
        );
        assert!(
            operation(
                &mut b,
                "url_parse",
                r#"{"input":"https://a.test/","base":"bad"}"#
            )
            .unwrap()
            .is_null()
        );
        let u = operation(
            &mut b,
            "url_parse",
            r#"{"input":"../b?x=~#h","base":"https://a.test/a/"}"#,
        )
        .unwrap();
        assert_eq!(u["href"], "https://a.test/b?x=~#h");
        assert_eq!(u["query"], "x=~");
    }
    #[test]
    fn invalid_href_and_budget_fail_without_committing_output() {
        let mut b = Budget::default();
        assert!(
            operation(
                &mut b,
                "url_set",
                r#"{"href":"https://a.test/","property":"href","value":"relative"}"#
            )
            .is_err()
        );
        assert_eq!(b.output_bytes, 0);
        b.objects = OBJECTS;
        assert!(
            operation(
                &mut b,
                "url_parse",
                r#"{"input":"https://a.test/","base":null}"#
            )
            .is_err()
        );
        assert_eq!(b.output_bytes, 0);
        assert_eq!(
            operation(
                &mut b,
                "url_check",
                r#"{"input":"https://a.test/","base":null}"#
            )
            .unwrap(),
            true
        );
        b.operations = OPERATIONS;
        assert!(
            operation(
                &mut b,
                "url_check",
                r#"{"input":"https://a.test/","base":null}"#
            )
            .is_err()
        );
    }
}
