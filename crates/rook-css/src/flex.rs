//! Flex/box-alignment value and shorthand grammar; no layout or IO.
use crate::{Declaration, Kind, Token, normalize, serialize};
pub(crate) fn names(name: &str) -> Option<&'static [&'static str]> {
    match name {
        "flex" => Some(&["flex-grow", "flex-shrink", "flex-basis"]),
        "flex-flow" => Some(&["flex-direction", "flex-wrap"]),
        "gap" => Some(&["row-gap", "column-gap"]),
        _ => None,
    }
}
pub(crate) fn value(name: &str, tokens: &[Token]) -> Option<Option<String>> {
    let s = serialize(tokens).to_ascii_lowercase();
    let choices: &[&str] = match name {
        "flex-direction" => &["row", "row-reverse", "column", "column-reverse"],
        "flex-wrap" => &["nowrap", "wrap", "wrap-reverse"],
        "justify-content" => &[
            "normal",
            "stretch",
            "start",
            "end",
            "flex-start",
            "flex-end",
            "center",
            "left",
            "right",
            "space-between",
            "space-around",
            "space-evenly",
            "safe center",
            "unsafe center",
            "safe start",
            "safe end",
            "safe flex-start",
            "safe flex-end",
            "unsafe start",
            "unsafe end",
            "unsafe flex-start",
            "unsafe flex-end",
        ],
        "align-items" | "justify-items" => &[
            "normal",
            "stretch",
            "start",
            "end",
            "self-start",
            "self-end",
            "flex-start",
            "flex-end",
            "center",
            "baseline",
            "first baseline",
            "last baseline",
            "safe center",
            "unsafe center",
            "safe start",
            "safe end",
            "safe flex-start",
            "safe flex-end",
        ],
        "align-self" | "justify-self" => &[
            "auto",
            "normal",
            "stretch",
            "start",
            "end",
            "self-start",
            "self-end",
            "flex-start",
            "flex-end",
            "center",
            "baseline",
            "first baseline",
            "last baseline",
            "safe center",
            "unsafe center",
            "safe start",
            "safe end",
            "safe flex-start",
            "safe flex-end",
        ],
        "align-content" => &[
            "normal",
            "stretch",
            "start",
            "end",
            "flex-start",
            "flex-end",
            "center",
            "space-between",
            "space-around",
            "space-evenly",
            "baseline",
            "first baseline",
            "last baseline",
            "safe center",
            "unsafe center",
        ],
        _ => &[],
    };
    if !choices.is_empty() {
        return Some(choices.contains(&s.as_str()).then_some(s));
    }
    match name {
        "flex-grow" | "flex-shrink" | "order" => Some(
            if let [
                Token {
                    kind: Kind::Number(n),
                    ..
                },
            ] = tokens
            {
                n.parse::<f64>()
                    .ok()
                    .filter(|v| {
                        v.is_finite()
                            && if name == "order" {
                                v.fract() == 0. && v.abs() <= f64::from(i32::MAX)
                            } else {
                                *v >= 0. && *v <= 1e12
                            }
                    })
                    .map(crate::number)
            } else {
                None
            },
        ),
        "flex-basis" => Some(
            if matches!(s.as_str(), "content" | "min-content" | "max-content") {
                Some(s)
            } else {
                normalize("width", tokens).ok().flatten()
            },
        ),
        "row-gap" | "column-gap" => Some(if s == "normal" {
            Some(s)
        } else {
            normalize("padding-top", tokens).ok().flatten()
        }),
        _ => None,
    }
}
pub(crate) fn prepare(
    name: &str,
    tokens: &[Token],
    important: bool,
) -> crate::Result<Vec<Declaration>> {
    let parts = crate::declarations::components(tokens)?;
    let ns = names(name).unwrap();
    let wide = serialize(tokens).to_ascii_lowercase();
    let values: Option<Vec<String>> =
        if matches!(wide.as_str(), "inherit" | "initial" | "unset" | "revert") {
            Some(vec![wide; ns.len()])
        } else if name == "gap" {
            if parts.is_empty() || parts.len() > 2 {
                None
            } else {
                normalize("row-gap", parts[0])?
                    .zip(normalize(
                        "column-gap",
                        parts.get(1).copied().unwrap_or(parts[0]),
                    )?)
                    .map(|(a, b)| vec![a, b])
            }
        } else if name == "flex-flow" {
            let (mut direction, mut wrap) = (None, None);
            let mut ok = !parts.is_empty() && parts.len() <= 2;
            for p in parts {
                if let Some(v) = normalize("flex-direction", p)? {
                    if direction.replace(v).is_some() {
                        ok = false;
                    }
                } else if let Some(v) = normalize("flex-wrap", p)? {
                    if wrap.replace(v).is_some() {
                        ok = false;
                    }
                } else {
                    ok = false;
                }
            }
            ok.then(|| {
                vec![
                    direction.unwrap_or("row".into()),
                    wrap.unwrap_or("nowrap".into()),
                ]
            })
        } else if wide == "none" {
            Some(vec!["0".into(), "0".into(), "auto".into()])
        } else if wide == "auto" {
            Some(vec!["1".into(), "1".into(), "auto".into()])
        } else {
            let (mut factors, mut basis) = (Vec::new(), None);
            let mut factor_positions = Vec::new();
            let mut ok = !parts.is_empty() && parts.len() <= 3;
            for (i, p) in parts.iter().enumerate() {
                if factors.len() == 2
                    && basis.is_none()
                    && let Some(v) = normalize("flex-basis", p)?
                {
                    basis = Some(v);
                    continue;
                }
                if let Some(v) = normalize("flex-grow", p)? {
                    factors.push(v);
                    factor_positions.push(i);
                } else if let Some(v) = normalize("flex-basis", p)? {
                    if basis.replace(v).is_some() {
                        ok = false;
                    }
                } else {
                    ok = false;
                }
            }
            if factors.len() > 2
                || factor_positions.len() == 2 && factor_positions[1] != factor_positions[0] + 1
            {
                ok = false;
            }
            ok.then(|| {
                vec![
                    factors.first().cloned().unwrap_or("1".into()),
                    factors.get(1).cloned().unwrap_or("1".into()),
                    basis.unwrap_or("0%".into()),
                ]
            })
        };
    Ok(values
        .filter(|v| {
            !v.iter()
                .any(|s| matches!(s.as_str(), "inherit" | "initial" | "unset" | "revert"))
                || v.iter().all(|s| s == &v[0])
        })
        .map(|v| {
            ns.iter()
                .zip(v)
                .map(|(n, value)| Declaration {
                    name: (*n).into(),
                    value,
                    important,
                    pending: None,
                })
                .collect()
        })
        .unwrap_or_default())
}
pub(crate) fn serialized(name: &str, entries: &[&Declaration]) -> String {
    let v = entries.iter().map(|e| e.value.as_str()).collect::<Vec<_>>();
    if name == "gap" && v[0] == v[1] {
        v[0].into()
    } else {
        v.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use crate::Declarations;
    #[test]
    fn flexible_shorthands_preserve_pending_state_priorities_and_invalid_setters() {
        let mut d = Declarations::parse("flex:1 2 0;gap:2px 3px;flex-flow:wrap column").unwrap();
        assert_eq!(d.get("flex"), "1 2 0px");
        assert_eq!(d.get("flex-flow"), "column wrap");
        assert!(!d.set("flex", "1 -2 auto", "").unwrap());
        assert_eq!(d.get("flex"), "1 2 0px");
        d.set("flex", "var(--f)", "important").unwrap();
        assert_eq!(d.get("flex"), "var(--f)");
        assert_eq!(d.get("flex-grow"), "");
        assert_eq!(d.priority("flex"), "important");
        assert_eq!(d.remove("flex"), Some("var(--f)".into()));
        assert_eq!(d.get("flex"), "");
    }
}
