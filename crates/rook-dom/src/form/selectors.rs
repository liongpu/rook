use super::Document;
use crate::{Kind, Namespace, NodeId, Result};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
pub(crate) enum FormSelector {
    Enabled,
    Disabled,
    Checked,
    Indeterminate,
    Default,
    Required,
    Optional,
}

impl FormSelector {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "enabled" => Self::Enabled,
            "disabled" => Self::Disabled,
            "checked" => Self::Checked,
            "indeterminate" => Self::Indeterminate,
            "default" => Self::Default,
            "required" => Self::Required,
            "optional" => Self::Optional,
            _ => return None,
        })
    }
}

const INDEXED: u8 = 1;
const DISABLED: u8 = 1 << 1;
const CHECKED: u8 = 1 << 2;
const INDETERMINATE: u8 = 1 << 3;
const DEFAULT_BUTTON: u8 = 1 << 4;

#[derive(Default)]
pub(crate) struct FormSelectorCache {
    flags: Vec<u8>,
}

impl FormSelectorCache {
    pub fn matches(
        &mut self,
        doc: &Document,
        id: NodeId,
        selector: FormSelector,
        charge: impl FnOnce(usize) -> Result<()>,
    ) -> Result<bool> {
        if doc.nodes[id].namespace != Namespace::Html {
            return Ok(false);
        }
        let tag = doc.tag(id)?;
        let input = doc.form_attr(id, "type");
        let checkbox = tag == "input" && input.eq_ignore_ascii_case("checkbox");
        let radio = tag == "input" && input.eq_ignore_ascii_case("radio");
        use FormSelector::*;
        let flag = match selector {
            Enabled | Disabled => {
                if !matches!(
                    tag,
                    "button" | "input" | "select" | "textarea" | "fieldset" | "option" | "optgroup"
                ) {
                    return Ok(false);
                }
                DISABLED
            }
            Checked if checkbox => return doc.checked(id),
            Checked if radio || tag == "option" => CHECKED,
            Indeterminate if checkbox => {
                return Ok(!doc.has_form_attr(id, "switch") && doc.indeterminate(id)?);
            }
            Indeterminate if tag == "progress" => return Ok(!doc.has_form_attr(id, "value")),
            Indeterminate if radio => INDETERMINATE,
            Default if checkbox || radio => return Ok(doc.has_form_attr(id, "checked")),
            Default if tag == "option" => return Ok(doc.has_form_attr(id, "selected")),
            Default if doc.submit_button(id) => DEFAULT_BUTTON,
            Required | Optional => {
                if !matches!(tag, "select" | "textarea")
                    && (tag != "input"
                        || matches!(
                            doc.input_type(id).as_str(),
                            "hidden" | "range" | "color" | "submit" | "image" | "reset" | "button"
                        ))
                {
                    return Ok(false);
                }
                return Ok(doc.has_form_attr(id, "required") == matches!(selector, Required));
            }
            _ => return Ok(false),
        };
        if self.flags.get(id).is_none_or(|flags| flags & INDEXED == 0) {
            // Scratch arrays and the form index are sized by the bounded arena.
            // Charge before constructing them, once per visited tree.
            charge(doc.len() * 4)?;
            self.index_tree(doc, id);
        }
        Ok((self.flags[id] & flag != 0) != matches!(selector, Enabled))
    }

    fn index_tree(&mut self, doc: &Document, root_member: NodeId) {
        let index = doc.form_index(root_member);
        self.flags.resize(doc.len(), 0);
        let mut inherited_disabled = vec![false; doc.len()];
        let mut disabled_fieldset = vec![false; doc.len()];
        let mut first_legend_seen = vec![false; doc.len()];
        let mut nearest_select = vec![None; doc.len()];
        let mut option_select = vec![None; doc.len()];
        let mut options = BTreeMap::<NodeId, Vec<NodeId>>::new();
        let mut default_button_seen = vec![false; doc.len()];
        let mut checked_groups = vec![false; doc.len()];
        let mut radios = Vec::new();

        for id in index.order {
            let node = &doc.nodes[id];
            self.flags[id] = INDEXED;
            let Kind::Element(name) = &node.kind else {
                continue;
            };
            let tag = if node.namespace == Namespace::Html {
                name.as_str()
            } else {
                ""
            };
            if let Some(parent) = node.parent {
                let first_legend = tag == "legend"
                    && disabled_fieldset[parent]
                    && !std::mem::replace(&mut first_legend_seen[parent], true);
                inherited_disabled[id] =
                    inherited_disabled[parent] || (disabled_fieldset[parent] && !first_legend);
                nearest_select[id] = nearest_select[parent];
                option_select[id] = option_select[parent];
            }
            let has_disabled = doc.has_form_attr(id, "disabled");
            disabled_fieldset[id] = tag == "fieldset" && has_disabled;
            let disabled = match tag {
                "button" | "input" | "textarea" | "select" | "fieldset" => {
                    has_disabled || inherited_disabled[id]
                }
                "option" | "optgroup" => {
                    (if tag == "option" {
                        doc.option_disabled(id)
                    } else {
                        has_disabled
                    }) || nearest_select[id]
                        .is_some_and(|select| self.flags[select] & DISABLED != 0)
                }
                _ => false,
            };
            if disabled {
                self.flags[id] |= DISABLED;
            }
            match tag {
                "select" => {
                    nearest_select[id] = Some(id);
                    option_select[id] = Some(id);
                }
                "option" => {
                    if let Some(select) = option_select[id].take() {
                        options.entry(select).or_default().push(id);
                    } else if doc.nodes[id]
                        .form_state
                        .selected
                        .unwrap_or_else(|| doc.has_form_attr(id, "selected"))
                    {
                        self.flags[id] |= CHECKED;
                    }
                }
                "input" if doc.form_attr(id, "type").eq_ignore_ascii_case("radio") => {
                    radios.push(id);
                    if index.checked[id] {
                        self.flags[id] |= CHECKED;
                        checked_groups[index.groups[id]] = true;
                    }
                }
                _ => {}
            }
            if let Some(owner) = index.owners[id]
                && doc.submit_button(id)
                && !std::mem::replace(&mut default_button_seen[owner], true)
            {
                self.flags[id] |= DEFAULT_BUTTON;
            }
        }
        for id in radios {
            if !checked_groups[index.groups[id]] {
                self.flags[id] |= INDETERMINATE;
            }
        }
        for (select, members) in options {
            for id in doc.selected_options_from(select, members) {
                self.flags[id] |= CHECKED;
            }
        }
    }
}
