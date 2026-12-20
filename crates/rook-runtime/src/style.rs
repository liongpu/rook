use super::dom::Host;
use rook_css::Declarations;
use rook_dom::GeneratedPseudo;
use serde_json::{Value, json};
fn declaration_value(d: &Declarations) -> Value {
    json!({"cssText":d.css_text(),"entries":d.entries.iter().map(|entry|json!({"name":entry.name,"value":d.get(&entry.name),"priority":if entry.important{"important"}else{""}})).collect::<Vec<_>>()})
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Set {
    value: String,
    priority: String,
}
pub(super) fn operation(
    host: &mut Host,
    op: &str,
    id: usize,
    a: &str,
    b: &str,
) -> Result<Value, String> {
    if op == "media_query" {
        let (media, matches) = host.styles.environment().query(a)?;
        return Ok(json!({"media":media,"matches":matches}));
    }
    if op == "viewport" {
        let env = host.styles.environment();
        return Ok(json!({"width":env.width,"height":env.height}));
    }
    if op == "media_matches" {
        return host.styles.environment().matches(a).map(Value::Bool);
    }
    if op == "style_properties" {
        return Ok(json!(super::style_properties::names()));
    }
    if op == "css_supports" {
        return rook_css::supported(a, b).map(Value::Bool);
    }
    if matches!(
        op,
        "style_computed" | "style_computed_value" | "style_computed_check"
    ) {
        host.sync_sheets()?;
        let pseudo = if op == "style_computed_value" { b } else { a };
        let pseudo = if pseudo.is_empty() {
            None
        } else {
            Some(GeneratedPseudo::parse(pseudo).ok_or("unsupported generated pseudo-element")?)
        };
        if op == "style_computed_check" {
            if let Some(pseudo) = pseudo {
                host.styles.computed_pseudo(&host.document, id, pseudo)?;
            } else {
                host.styles.ensure_computed(&host.document, id)?;
            }
            return Ok(Value::Null);
        }
        if op == "style_computed_value" {
            return match pseudo {
                Some(pseudo) => host
                    .styles
                    .computed_pseudo_property(&host.document, id, pseudo, a),
                None => host.styles.computed_property(&host.document, id, a),
            }
            .map(Value::String);
        }
        let style = match pseudo {
            Some(pseudo) => host.styles.computed_pseudo(&host.document, id, pseudo),
            None => host.styles.computed(&host.document, id),
        }?;
        return Ok(
            json!({"cssText":"","entries":style.values.iter().map(|(name,value)|json!({"name":name,"value":value,"priority":""})).collect::<Vec<_>>()}),
        );
    }
    let node = host.document.node(id)?;
    if !matches!(node.kind, rook_dom::Kind::Element(_))
        || !matches!(
            node.namespace,
            rook_dom::Namespace::Html | rook_dom::Namespace::Svg | rook_dom::Namespace::MathMl
        )
    {
        return Err("inline style requires an HTML/SVG/MathML element".into());
    }
    let mut declarations = host.styles.inline(&host.document, id)?;
    if op == "style_value" {
        return Ok(Value::String(declarations.get(a)));
    }
    if op == "style_inline" {
        return Ok(declaration_value(&declarations));
    }
    if op == "style_priority" {
        return Ok(Value::String(declarations.priority(a)));
    }
    if op == "style_remove" {
        let old = declarations.get(a);
        if declarations.remove(a).is_some() {
            host.styles
                .write_inline(&mut host.document, id, declarations)?;
        }
        return Ok(Value::String(old));
    }
    let changed = if op == "style_text" {
        declarations = Declarations::parse(a)?;
        true
    } else if op == "style_set" {
        let s: Set = serde_json::from_str(b).map_err(|e| format!("invalid style request: {e}"))?;
        declarations.set(a, &s.value, &s.priority)?
    } else {
        return Err("unknown style operation".into());
    };
    if changed {
        host.styles
            .write_inline(&mut host.document, id, declarations)?;
    }
    Ok(Value::Null)
}
