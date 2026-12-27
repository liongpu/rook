//! Select mutations reuse the native insertion policy and script queue.
use crate::dom::Host;
use rook_dom::NodeId;
use serde::Deserialize;
use serde_json::{Value, json};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OptionInit {
    value: Option<String>,
    default_selected: bool,
    selected: bool,
}
pub(super) fn operation(
    host: &mut Host,
    op: &str,
    id: NodeId,
    a: &str,
    b: &str,
) -> Result<Value, String> {
    let roots = match op {
        "option_create" => {
            let init: OptionInit =
                serde_json::from_str(b).map_err(|_| "invalid option initializer")?;
            return Ok(json!(host.document.new_option(
                a,
                init.value.as_deref(),
                init.default_selected,
                init.selected
            )?));
        }
        "option_text" => return Ok(json!(host.document.option_text(id)?)),
        "option_index" => return Ok(json!(host.document.option_index(id)?)),
        "option_form" => {
            if !host.document.is_html(id, "option") {
                return Err("Illegal HTMLOptionElement receiver".into());
            }
            return Ok(json!(
                host.document
                    .option_select(id)
                    .map(|s| host.document.form_owner(s))
                    .transpose()?
                    .flatten()
            ));
        }
        "select_length" => host
            .document
            .set_options_length(id, a.parse().map_err(|_| "invalid options length")?)?,
        "select_remove" => {
            host.document
                .remove_option(id, a.parse().map_err(|_| "invalid option removal index")?)?;
            return Ok(Value::Null);
        }
        "select_index" => host.document.set_option_index(
            id,
            a.parse().map_err(|_| "invalid option index")?,
            if b.is_empty() {
                None
            } else {
                Some(b.parse().map_err(|_| "invalid option node")?)
            },
        )?,
        "select_add" => {
            let node = a.parse().map_err(|_| "invalid added option")?;
            let (before, index) = if let Some(n) = b.strip_prefix("n:") {
                (Some(n.parse().map_err(|_| "invalid reference node")?), None)
            } else if let Some(n) = b.strip_prefix("i:") {
                (
                    None,
                    Some(n.parse().map_err(|_| "invalid reference index")?),
                )
            } else if b.is_empty() {
                (None, None)
            } else {
                return Err("invalid option reference".into());
            };
            host.document.add_option(id, node, before, index)?
        }
        _ => return Err("unknown select operation".into()),
    };
    host.enforce_inserted_policy(roots.iter().copied())?;
    for root in roots {
        host.queue_scripts(root)?;
    }
    Ok(Value::Null)
}
