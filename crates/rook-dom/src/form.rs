//! Native form ownership, bounded scalar entry lists and constraint state.
//! Native parser associations; custom elements/files and full validity are pending.
use crate::{Document, Namespace, NodeId, Result};
use serde::Serialize;

mod selectors;
pub(crate) use selectors::{FormSelector, FormSelectorCache};
pub type CheckedBackup = Vec<(NodeId, Option<bool>, bool)>;
pub const MAX_FORM_ENTRIES: usize = 1024;
pub const MAX_FORM_BYTES: usize = 64 * 1024;
#[derive(Debug, Clone, Default)]
pub struct FormState {
    pub indeterminate: bool,
    pub checked: Option<bool>,
    pub checked_dirty: bool,
    pub selected: Option<bool>,
    pub selected_dirty: bool,
    pub selection_none: bool,
    pub custom_error: String,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Validity {
    pub value_missing: bool,
    pub custom_error: bool,
    pub valid: bool,
}
struct FormIndex {
    order: Vec<NodeId>,
    owners: Vec<Option<NodeId>>,
    checked: Vec<bool>,
    radio_missing: Vec<bool>,
    groups: Vec<usize>,
}
impl Document {
    pub fn indeterminate(&self, id: NodeId) -> Result<bool> {
        if !self.is_html(id, "input") {
            return Err("Illegal HTMLInputElement receiver".into());
        }
        Ok(self.node(id)?.form_state.indeterminate)
    }
    pub fn set_indeterminate(&mut self, id: NodeId, value: bool) -> Result<()> {
        self.indeterminate(id)?;
        if self.nodes[id].form_state.indeterminate != value {
            self.nodes[id].form_state.indeterminate = value;
            self.changed();
        }
        Ok(())
    }
    pub(super) fn clone_checked_values(
        &mut self,
        ids: &[NodeId],
    ) -> Result<std::collections::BTreeMap<NodeId, bool>> {
        let mut roots = std::collections::BTreeMap::<NodeId, Vec<NodeId>>::new();
        for &id in ids {
            roots.entry(self.tree_root(id)).or_default().push(id);
        }
        let mut result = std::collections::BTreeMap::new();
        for (root, ids) in roots {
            self.reserve_owner_work(self.nodes.len())?;
            let index = self.form_index(root);
            for id in ids {
                result.insert(id, index.checked[id]);
            }
        }
        Ok(result)
    }
    // One bounded tree pass and keyed group pass per aggregate operation.
    // Avoid repeated owner scans and cubic radio-required validation in a V8
    // native callback, where the JS interrupt cannot preempt Rust halfway.
    fn form_index(&self, id: NodeId) -> FormIndex {
        let root = self.tree_root(id);
        let order = self.tree_order(root);
        let mut ids = std::collections::BTreeMap::new();
        for &n in &order {
            if self.tag(n).is_ok()
                && let Some(name) = self.attr_ns(n, "", "id").ok().flatten()
            {
                ids.entry(name).or_insert(n);
            }
        }
        let mut owners = vec![None; self.len()];
        let mut nearest = vec![None; self.len()];
        let mut checked = vec![false; self.len()];
        let mut radio_missing = vec![false; self.len()];
        let mut groups = (0..self.len()).collect::<Vec<_>>();
        let mut radios = std::collections::BTreeMap::<(Option<NodeId>, &str), Vec<NodeId>>::new();
        for &n in &order {
            let parent = self.nodes[n].parent.and_then(|p| nearest[p]);
            nearest[n] = if self.is_html(n, "form") {
                Some(n)
            } else {
                parent
            };
            if self.form_associated(n) {
                owners[n] = if let Some(form) = self.historical_owner(n) {
                    Some(form)
                } else if matches!(self.nodes[root].kind, crate::Kind::Document)
                    && let Some(name) = self.attr_ns(n, "", "form").ok().flatten()
                {
                    ids.get(name).copied().filter(|&f| self.is_html(f, "form"))
                } else {
                    parent
                };
            }
            checked[n] = self.nodes[n]
                .form_state
                .checked
                .unwrap_or_else(|| self.has_form_attr(n, "checked"));
            if self.is_html(n, "input") && self.form_attr(n, "type").eq_ignore_ascii_case("radio") {
                let name = self.form_attr(n, "name");
                if name.is_empty() {
                    radio_missing[n] = self.has_form_attr(n, "required") && !checked[n];
                } else {
                    radios.entry((owners[n], name)).or_default().push(n);
                }
            }
        }
        for nodes in radios.values() {
            let winner = nodes.iter().copied().rfind(|&n| checked[n]);
            let required = nodes.iter().any(|&n| self.has_form_attr(n, "required"));
            for &n in nodes {
                checked[n] = winner == Some(n);
                radio_missing[n] = required && winner.is_none();
                groups[n] = nodes[0];
            }
        }
        FormIndex {
            order,
            owners,
            checked,
            radio_missing,
            groups,
        }
    }
    pub fn radio_list_value(&self, form: NodeId, name: &str) -> Result<String> {
        self.require_form(form)?;
        if name.is_empty() {
            return Ok(String::new());
        }
        let index = self.form_index(form);
        for n in index.order {
            if index.owners[n] == Some(form)
                && self.is_html(n, "input")
                && self.input_type(n) == "radio"
                && index.checked[n]
                && (self.attr_ns(n, "", "id")? == Some(name)
                    || self.attr_ns(n, "", "name")? == Some(name))
            {
                return self.value(n);
            }
        }
        Ok(String::new())
    }
    pub fn form_attr(&self, id: NodeId, name: &str) -> &str {
        self.attr_ns(id, "", name).ok().flatten().unwrap_or("")
    }
    fn has_form_attr(&self, id: NodeId, name: &str) -> bool {
        self.attr_ns(id, "", name).ok().flatten().is_some()
    }
    pub fn input_type(&self, id: NodeId) -> String {
        let value = self.form_attr(id, "type").to_ascii_lowercase();
        if self.is_html(id, "button") {
            return if matches!(value.as_str(), "button" | "reset") {
                value
            } else {
                "submit".into()
            };
        }
        if matches!(
            value.as_str(),
            "hidden"
                | "text"
                | "search"
                | "tel"
                | "url"
                | "email"
                | "password"
                | "date"
                | "month"
                | "week"
                | "time"
                | "datetime-local"
                | "number"
                | "range"
                | "color"
                | "checkbox"
                | "radio"
                | "file"
                | "submit"
                | "image"
                | "reset"
                | "button"
        ) {
            value
        } else {
            "text".into()
        }
    }
    pub fn form_associated(&self, id: NodeId) -> bool {
        self.nodes
            .get(id)
            .is_some_and(|n| n.namespace == Namespace::Html)
            && matches!(
                self.tag(id),
                Ok("button" | "fieldset" | "input" | "object" | "output" | "select" | "textarea")
            )
    }
    pub(super) fn tree_root(&self, mut id: NodeId) -> NodeId {
        while let Some(parent) = self.nodes[id].parent {
            id = parent;
        }
        id
    }
    pub fn tree_order(&self, root: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            out.push(id);
            stack.extend(self.nodes[id].children.iter().rev());
        }
        out
    }
    pub fn form_owner(&self, id: NodeId) -> Result<Option<NodeId>> {
        self.node(id)?;
        if !self.form_associated(id) {
            return Ok(None);
        }
        if let Some(form) = self.historical_owner(id) {
            return Ok(Some(form));
        }
        let root = self.tree_root(id);
        if matches!(self.nodes[root].kind, crate::Kind::Document)
            && let Some(name) = self.attr_ns(id, "", "form")?
        {
            return Ok(self
                .tree_order(root)
                .into_iter()
                .find(|&n| {
                    self.tag(n).is_ok() && self.attr_ns(n, "", "id").ok().flatten() == Some(name)
                })
                .filter(|&n| self.is_html(n, "form")));
        }
        let mut at = self.nodes[id].parent;
        while let Some(n) = at {
            if self.is_html(n, "form") {
                return Ok(Some(n));
            }
            at = self.nodes[n].parent;
        }
        Ok(None)
    }
    pub fn form_controls(&self, id: NodeId) -> Result<Vec<NodeId>> {
        self.require_form(id)?;
        let index = self.form_index(id);
        Ok(index
            .order
            .into_iter()
            .filter(|&n| {
                index.owners[n] == Some(id)
                    && !(self.is_html(n, "input") && self.input_type(n) == "image")
            })
            .collect())
    }
    pub fn require_form(&self, id: NodeId) -> Result<()> {
        if !self.is_html(id, "form") {
            return Err("Illegal HTMLFormElement receiver".into());
        }
        Ok(())
    }
    pub fn form_disabled(&self, id: NodeId) -> bool {
        if self.has_form_attr(id, "disabled") {
            return true;
        }
        let mut at = self.nodes[id].parent;
        while let Some(n) = at {
            if self.is_html(n, "fieldset") && self.has_form_attr(n, "disabled") {
                let legend = self.first_legend(n);
                let mut p = Some(id);
                let mut exempt = false;
                while let Some(c) = p {
                    if Some(c) == legend {
                        exempt = true;
                        break;
                    }
                    if c == n {
                        break;
                    }
                    p = self.nodes[c].parent;
                }
                if !exempt {
                    return true;
                }
            }
            at = self.nodes[n].parent;
        }
        false
    }
    pub(crate) fn first_legend(&self, fieldset: NodeId) -> Option<NodeId> {
        self.nodes[fieldset]
            .children
            .iter()
            .copied()
            .find(|&child| self.is_html(child, "legend"))
    }
    fn ancestor_tag(&self, id: NodeId, tag: &str) -> bool {
        let mut at = self.nodes[id].parent;
        while let Some(n) = at {
            if self.is_html(n, tag) {
                return true;
            }
            at = self.nodes[n].parent;
        }
        false
    }
    pub fn submit_button(&self, id: NodeId) -> bool {
        (self.is_html(id, "button") && self.input_type(id) == "submit")
            || (self.is_html(id, "input")
                && matches!(self.input_type(id).as_str(), "submit" | "image"))
    }
    pub fn validate_submitter(&self, form: NodeId, submitter: Option<NodeId>) -> Result<()> {
        self.require_form(form)?;
        if let Some(id) = submitter {
            self.node(id)?;
            if !self.submit_button(id) {
                return Err("submitter must be a submit button".into());
            }
            if self.form_owner(id)? != Some(form) {
                return Err("NotFoundError: submitter belongs to a different form".into());
            }
        }
        Ok(())
    }
    pub fn implicit_submit(&self, id: NodeId) -> Result<Option<NodeId>> {
        if !self.is_html(id, "input")
            || !matches!(
                self.input_type(id).as_str(),
                "text" | "search" | "tel" | "url" | "email" | "password" | "number"
            )
        {
            return Ok(None);
        }
        let Some(form) = self.form_owner(id)? else {
            return Ok(None);
        };
        let all = self.tree_order(self.tree_root(form));
        if let Some(button) = all
            .iter()
            .copied()
            .find(|&n| self.submit_button(n) && self.form_owner(n).ok().flatten() == Some(form))
        {
            return Ok((!self.form_disabled(button)).then_some(button));
        }
        let fields = all
            .into_iter()
            .filter(|&n| {
                self.is_html(n, "input")
                    && self.form_owner(n).ok().flatten() == Some(form)
                    && matches!(
                        self.input_type(n).as_str(),
                        "text" | "search" | "tel" | "url" | "email" | "password" | "number"
                    )
            })
            .collect::<Vec<_>>();
        Ok((fields.len() == 1 && fields[0] == id).then_some(form))
    }
    pub fn checked(&self, id: NodeId) -> Result<bool> {
        self.node(id)?;
        if self.is_html(id, "input") && self.input_type(id) == "radio" {
            return Ok(self.form_index(id).checked[id]);
        }
        Ok(self.nodes[id]
            .form_state
            .checked
            .unwrap_or_else(|| self.has_form_attr(id, "checked")))
    }
    pub fn set_checked(&mut self, id: NodeId, value: bool) -> Result<()> {
        if !self.is_html(id, "input") {
            return Err("Illegal HTMLInputElement receiver".into());
        }
        if value && self.input_type(id) == "radio" {
            let index = self.form_index(id);
            for n in index.order {
                if n != id
                    && index.groups[n] == index.groups[id]
                    && self.is_html(n, "input")
                    && self.input_type(n) == "radio"
                {
                    self.nodes[n].form_state.checked = Some(false);
                }
            }
        }
        self.nodes[id].form_state.checked = Some(value);
        self.nodes[id].form_state.checked_dirty = true;
        self.changed();
        Ok(())
    }
    pub fn option_select(&self, id: NodeId) -> Option<NodeId> {
        let mut p = self.nodes.get(id)?.parent;
        while let Some(n) = p {
            if self.is_html(n, "select") {
                return Some(n);
            }
            if self.is_html(n, "option") {
                return None;
            }
            p = self.nodes[n].parent;
        }
        None
    }
    pub fn options(&self, id: NodeId) -> Vec<NodeId> {
        self.tree_order(id)
            .into_iter()
            .filter(|&n| self.is_html(n, "option") && self.option_select(n) == Some(id))
            .collect()
    }
    pub fn option_disabled(&self, id: NodeId) -> bool {
        self.has_form_attr(id, "disabled")
            || self.nodes[id]
                .parent
                .is_some_and(|p| self.is_html(p, "optgroup") && self.has_form_attr(p, "disabled"))
    }
    pub fn selected_options(&self, id: NodeId) -> Vec<NodeId> {
        self.selected_options_from(id, self.options(id))
    }
    fn selected_options_from(&self, id: NodeId, all: Vec<NodeId>) -> Vec<NodeId> {
        let selected = all
            .iter()
            .copied()
            .filter(|&n| {
                self.nodes[n]
                    .form_state
                    .selected
                    .unwrap_or_else(|| self.has_form_attr(n, "selected"))
            })
            .collect::<Vec<_>>();
        if self.has_form_attr(id, "multiple") {
            return selected;
        }
        if let Some(&last) = selected.last() {
            return vec![last];
        }
        // Explicit select.value/selectedIndex=-1 suppresses default selection.
        if self.nodes[id].form_state.selection_none {
            return vec![];
        }
        if self.form_attr(id, "size").parse::<u32>().unwrap_or(0) > 1 {
            return vec![];
        }
        all.into_iter()
            .find(|&n| !self.option_disabled(n))
            .into_iter()
            .collect()
    }
    pub fn option_value(&self, id: NodeId) -> Result<String> {
        if let Some(value) = self.attr_ns(id, "", "value")? {
            return Ok(value.into());
        }
        self.option_text(id)
    }
    pub fn selected(&self, id: NodeId) -> Result<bool> {
        self.node(id)?;
        Ok(self.option_select(id).map_or_else(
            || {
                self.nodes[id]
                    .form_state
                    .selected
                    .unwrap_or_else(|| self.has_form_attr(id, "selected"))
            },
            |select| self.selected_options(select).contains(&id),
        ))
    }
    pub fn set_selected(&mut self, id: NodeId, value: bool) -> Result<()> {
        if !self.is_html(id, "option") {
            return Err("Illegal HTMLOptionElement receiver".into());
        }
        if let Some(select) = self.option_select(id)
            && value
            && !self.has_form_attr(select, "multiple")
        {
            for n in self.options(select) {
                self.nodes[n].form_state.selected = Some(false);
            }
        }
        self.nodes[id].form_state.selected = Some(value);
        self.nodes[id].form_state.selected_dirty = true;
        if let Some(select) = self.option_select(id) {
            self.nodes[select].form_state.selection_none = false;
        }
        self.changed();
        Ok(())
    }
    pub fn set_select_value(&mut self, id: NodeId, value: &str) -> Result<()> {
        let mut found = false;
        for n in self.options(id) {
            let select = !found && self.option_value(n)? == value;
            found |= select;
            self.nodes[n].form_state.selected = Some(select);
        }
        self.nodes[id].form_state.selection_none = !found;
        self.changed();
        Ok(())
    }
    pub fn set_selected_index(&mut self, id: NodeId, index: i32) -> Result<()> {
        for (at, n) in self.options(id).into_iter().enumerate() {
            self.nodes[n].form_state.selected = Some(at as i32 == index);
        }
        self.nodes[id].form_state.selection_none =
            index < 0 || index as usize >= self.options(id).len();
        self.changed();
        Ok(())
    }
    /// Select an enabled `<option>` in a `<select>` control by index, value, or
    /// trimmed label/text, returning the chosen option's value.
    pub fn select_option(
        &mut self,
        id: NodeId,
        value: Option<&str>,
        label: Option<&str>,
        index: Option<usize>,
    ) -> Result<String> {
        self.node(id)?;
        if !self.is_html(id, "select") || !self.action_available(id) {
            return Err("target is not an interactive HTML <select> element".into());
        }
        if self.form_disabled(id) {
            return Err("target <select> element is disabled".into());
        }
        let options = self.options(id);
        let chosen = if let Some(idx) = index {
            let opt = *options
                .get(idx)
                .ok_or("option index out of range for <select>")?;
            if self.option_disabled(opt) {
                return Err("target <option> is disabled".into());
            }
            opt
        } else if let Some(want) = value {
            let mut hit = None;
            for opt in &options {
                if !self.option_disabled(*opt) && self.option_value(*opt)? == want {
                    hit = Some(*opt);
                    break;
                }
            }
            hit.ok_or("no enabled <option> matched value")?
        } else if let Some(want) = label {
            let want = want.trim();
            let mut hit = None;
            for opt in &options {
                if !self.option_disabled(*opt)
                    && (self
                        .attr_ns(*opt, "", "label")?
                        .is_some_and(|l| l.trim() == want)
                        || self.option_text(*opt)?.trim() == want)
                {
                    hit = Some(*opt);
                    break;
                }
            }
            hit.ok_or("no enabled <option> matched label")?
        } else {
            return Err("select_option requires value, label, or index".into());
        };
        for opt in options {
            self.nodes[opt].form_state.selected = Some(opt == chosen);
        }
        self.nodes[id].form_state.selection_none = false;
        self.changed();
        self.option_value(chosen)
    }
    pub fn set_custom_validity(&mut self, id: NodeId, value: &str) -> Result<()> {
        self.node(id)?;
        self.charge(value.len())?;
        self.nodes[id].form_state.custom_error = value.into();
        Ok(())
    }
    pub fn will_validate(&self, id: NodeId) -> bool {
        self.form_associated(id)
            && !self.form_disabled(id)
            && !self.ancestor_tag(id, "datalist")
            && !matches!(self.tag(id), Ok("fieldset" | "object" | "output"))
            && !(self.is_html(id, "button") && self.input_type(id) != "submit")
            && !(self.is_html(id, "input")
                && matches!(self.input_type(id).as_str(), "hidden" | "reset" | "button"))
            && !(self.has_form_attr(id, "readonly")
                && (self.selection_supported(id)
                    || self.is_html(id, "input")
                        && matches!(
                            self.input_type(id).as_str(),
                            "email"
                                | "number"
                                | "date"
                                | "month"
                                | "week"
                                | "time"
                                | "datetime-local"
                        )))
    }
    pub fn validity(&self, id: NodeId) -> Result<Validity> {
        self.node(id)?;
        self.validity_index(id, &self.form_index(id))
    }
    fn validity_index(&self, id: NodeId, index: &FormIndex) -> Result<Validity> {
        self.node(id)?;
        let required = self.has_form_attr(id, "required");
        let missing = if self.is_html(id, "input") && self.input_type(id) == "radio" {
            index.radio_missing[id]
        } else if !required {
            false
        } else if self.is_html(id, "input") && self.input_type(id) == "checkbox" {
            !self.checked(id)?
        } else if self.is_html(id, "select") {
            let selected = self.selected_options(id);
            selected.is_empty()
                || (!self.has_form_attr(id, "multiple")
                    && self.form_attr(id, "size").parse::<u32>().unwrap_or(0) <= 1
                    && self.options(id).first() == selected.first()
                    && selected.first().is_some_and(|&n| {
                        self.nodes[n].parent == Some(id)
                            && self.option_value(n).is_ok_and(|v| v.is_empty())
                    }))
        } else if self.is_html(id, "textarea")
            || self.is_html(id, "input")
                && !matches!(
                    self.input_type(id).as_str(),
                    "hidden" | "range" | "color" | "submit" | "image" | "reset" | "button"
                )
        {
            self.value_units(id)?.is_empty()
        } else {
            false
        };
        let custom = !self.nodes[id].form_state.custom_error.is_empty();
        Ok(Validity {
            value_missing: missing,
            custom_error: custom,
            valid: !missing && !custom,
        })
    }
    pub fn invalid_controls(&self, id: NodeId) -> Result<Vec<NodeId>> {
        let mut out = Vec::new();
        self.require_form(id)?;
        let index = self.form_index(id);
        for &n in &index.order {
            if index.owners[n] == Some(id)
                && self.will_validate(n)
                && !self.validity_index(n, &index)?.valid
            {
                out.push(n);
            }
        }
        Ok(out)
    }
    pub fn activation_checks(&mut self, id: NodeId) -> Result<Option<CheckedBackup>> {
        if !self.is_html(id, "input")
            || !matches!(self.input_type(id).as_str(), "checkbox" | "radio")
        {
            return Ok(None);
        }
        let previous = self.checked(id)?;
        if self.input_type(id) == "radio" && previous {
            return Ok(None);
        }
        let nodes = if self.input_type(id) == "radio" {
            let index = self.form_index(id);
            index
                .order
                .into_iter()
                .filter(|&n| {
                    n == id
                        || index.groups[n] == index.groups[id]
                            && self.is_html(n, "input")
                            && self.input_type(n) == "radio"
                })
                .collect::<Vec<_>>()
        } else {
            vec![id]
        };
        let backup = nodes
            .into_iter()
            .map(|n| {
                (
                    n,
                    self.nodes[n].form_state.checked,
                    self.nodes[n].form_state.indeterminate,
                )
            })
            .collect();
        self.set_checked(id, !previous)?;
        if self.input_type(id) == "checkbox" {
            self.nodes[id].form_state.indeterminate = false;
        }
        Ok(Some(backup))
    }
    pub fn restore_checks(&mut self, backup: CheckedBackup) -> Result<()> {
        for (n, _, _) in &backup {
            self.node(*n)?;
        }
        for (n, value, indeterminate) in backup {
            self.nodes[n].form_state.checked = value;
            self.nodes[n].form_state.indeterminate = indeterminate;
        }
        self.changed();
        Ok(())
    }
    pub fn form_entries(
        &self,
        form: NodeId,
        submitter: Option<NodeId>,
    ) -> Result<Vec<(String, String)>> {
        self.form_entries_with_encoding(form, submitter, "UTF-8")
    }
    pub fn form_entries_with_encoding(
        &self,
        form: NodeId,
        submitter: Option<NodeId>,
        encoding: &str,
    ) -> Result<Vec<(String, String)>> {
        self.validate_submitter(form, submitter)?;
        if submitter.is_some_and(|n| self.is_html(n, "input") && self.input_type(n) == "image") {
            return Err("NotSupportedError: image submit coordinates are not implemented".into());
        }
        let mut entries = Vec::new();
        let index = self.form_index(form);
        for &id in &index.order {
            if index.owners[id] != Some(form) {
                continue;
            }
            if self.form_disabled(id)
                || self.ancestor_tag(id, "datalist")
                || !matches!(self.tag(id), Ok("input" | "textarea" | "select" | "button"))
            {
                continue;
            }
            let typ = self.input_type(id);
            if (self.is_html(id, "button")
                || self.is_html(id, "input")
                    && matches!(typ.as_str(), "submit" | "image" | "reset" | "button"))
                && Some(id) != submitter
            {
                continue;
            }
            if self.is_html(id, "input")
                && matches!(typ.as_str(), "checkbox" | "radio")
                && !index.checked[id]
            {
                continue;
            }
            let name = self.form_attr(id, "name");
            if name.is_empty() {
                continue;
            }
            if self.is_html(id, "input") && typ == "file" {
                return Err("NotSupportedError: file form entries are not implemented".into());
            }
            if self.is_html(id, "select") {
                for option in self.selected_options(id) {
                    if !self.option_disabled(option) {
                        entries.push((name.into(), self.option_value(option)?));
                    }
                }
            } else {
                let value =
                    if self.is_html(id, "input") && matches!(typ.as_str(), "checkbox" | "radio") {
                        self.attr_ns(id, "", "value")?.unwrap_or("on").into()
                    } else if self.is_html(id, "input")
                        && typ == "hidden"
                        && name.eq_ignore_ascii_case("_charset_")
                    {
                        encoding.into()
                    } else {
                        self.value(id)?
                    };
                entries.push((name.into(), value));
            }
            Self::validate_form_entries(&entries)?;
            if !self.form_attr(id, "dirname").is_empty() {
                return Err(
                    "NotSupportedError: form dirname requires directionality support".into(),
                );
            }
        }
        Ok(entries)
    }
    pub fn validate_form_entries(entries: &[(String, String)]) -> Result<()> {
        if entries.len() > MAX_FORM_ENTRIES
            || entries
                .iter()
                .try_fold(0usize, |sum, (k, v)| {
                    sum.checked_add(k.len())?.checked_add(v.len())
                })
                .is_none_or(|n| n > MAX_FORM_BYTES)
        {
            return Err("form entry allocation limit exceeded".into());
        }
        Ok(())
    }
    pub(super) fn form_attribute_changed(
        &mut self,
        id: NodeId,
        name: &str,
        presence_changed: bool,
    ) {
        if name == "value" && !self.nodes[id].value_dirty {
            self.nodes[id].value = None;
        }
        if name == "form" && self.form_associated(id) {
            self.parser_owners.entries.remove(&id);
        }
        if self.is_html(id, "input") {
            if name == "checked" && presence_changed && !self.nodes[id].form_state.checked_dirty {
                self.nodes[id].form_state.checked = Some(self.has_form_attr(id, "checked"));
            }
            if (matches!(name, "type" | "name" | "form") || name == "checked" && presence_changed)
                && self.input_type(id) == "radio"
                && self.nodes[id]
                    .form_state
                    .checked
                    .unwrap_or_else(|| self.has_form_attr(id, "checked"))
            {
                let index = self.form_index(id);
                for n in index.order {
                    if n != id
                        && index.groups[n] == index.groups[id]
                        && self.is_html(n, "input")
                        && self.input_type(n) == "radio"
                    {
                        self.nodes[n].form_state.checked = Some(false);
                    }
                }
            }
        }
        if self.is_html(id, "option")
            && name == "selected"
            && presence_changed
            && !self.nodes[id].form_state.selected_dirty
        {
            let selected = self.has_form_attr(id, "selected");
            self.nodes[id].form_state.selected = Some(selected);
            if let Some(select) = self.option_select(id) {
                self.nodes[select].form_state.selection_none = false;
                if selected && !self.has_form_attr(select, "multiple") {
                    for n in self.options(select) {
                        if n != id {
                            self.nodes[n].form_state.selected = Some(false);
                        }
                    }
                }
            }
        }
    }
    pub fn reset_form(&mut self, id: NodeId) -> Result<()> {
        let controls = self.form_controls(id)?;
        for n in controls {
            self.nodes[n].value = None;
            self.nodes[n].value_dirty = false;
            self.nodes[n].selection = crate::Selection::default();
            self.nodes[n].form_state.checked = None;
            self.nodes[n].form_state.checked_dirty = false;
            self.nodes[n].form_state.selection_none = false;
            if self.is_html(n, "select") {
                for option in self.options(n) {
                    self.nodes[option].form_state.selected = None;
                    self.nodes[option].form_state.selected_dirty = false;
                }
            }
        }
        if self
            .focused
            .is_some_and(|n| self.form_owner(n).ok().flatten() == Some(id))
        {
            self.focused_value = self.focused.and_then(|n| self.value_units(n).ok());
            self.user_edited = false;
        }
        self.changed();
        Ok(())
    }
}
