//! Bounded select collection mutations and native radio-group access.
use crate::{Document, Kind, MAX_NODES, NodeId, Result};

impl Document {
    pub fn require_select(&self, id: NodeId) -> Result<()> {
        if !self.is_html(id, "select") {
            return Err("Illegal HTMLSelectElement receiver".into());
        }
        Ok(())
    }
    pub fn named_controls(&self, form: NodeId, name: &str) -> Result<Vec<NodeId>> {
        Ok(self
            .form_controls(form)?
            .into_iter()
            .filter(|&n| {
                !name.is_empty()
                    && (self.attr_ns(n, "", "id").ok().flatten() == Some(name)
                        || self.attr_ns(n, "", "name").ok().flatten() == Some(name))
            })
            .collect())
    }
    pub fn set_radio_list_value(&mut self, form: NodeId, name: &str, value: &str) -> Result<()> {
        for n in self.named_controls(form, name)? {
            if self.is_html(n, "input") && self.input_type(n) == "radio" && self.value(n)? == value
            {
                self.set_checked(n, true)?;
                break;
            }
        }
        Ok(())
    }
    pub fn option_text(&self, id: NodeId) -> Result<String> {
        if !self.is_html(id, "option") {
            return Err("Illegal HTMLOptionElement receiver".into());
        }
        let mut text = String::new();
        for n in self.tree_order(id) {
            if let Kind::Text(value) = &self.nodes[n].kind {
                let mut p = self.nodes[n].parent;
                let mut script = false;
                while let Some(parent) = p {
                    if parent == id {
                        break;
                    }
                    if self.is_html(parent, "script") {
                        script = true;
                        break;
                    }
                    p = self.nodes[parent].parent;
                }
                if !script {
                    text.push_str(value);
                }
            }
        }
        Ok(text
            .split([' ', '\t', '\n', '\r', '\x0c'])
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" "))
    }
    pub fn option_index(&self, id: NodeId) -> Result<usize> {
        if !self.is_html(id, "option") {
            return Err("Illegal HTMLOptionElement receiver".into());
        }
        Ok(self
            .option_select(id)
            .and_then(|s| self.options(s).iter().position(|&n| n == id))
            .unwrap_or(0))
    }
    fn materialize_select(&mut self, id: NodeId) {
        let selected = self
            .selected_options(id)
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>();
        for n in self.options(id) {
            self.nodes[n].form_state.selected = Some(selected.contains(&n));
        }
    }
    fn reset_select_default(&mut self, id: NodeId, roots: &[NodeId]) {
        self.nodes[id].form_state.selection_none = false;
        if self.attr_ns(id, "", "multiple").ok().flatten().is_none() {
            let winner = roots.iter().flat_map(|&n| self.tree_order(n)).rfind(|&n| {
                self.is_html(n, "option")
                    && self.option_select(n) == Some(id)
                    && self.nodes[n]
                        .form_state
                        .selected
                        .unwrap_or_else(|| self.attr_ns(n, "", "selected").ok().flatten().is_some())
            });
            if let Some(winner) = winner {
                for n in self.options(id) {
                    self.nodes[n].form_state.selected = Some(n == winner);
                }
            }
        }
        self.materialize_select(id);
        self.changed();
    }
    pub fn new_option(
        &mut self,
        text: &str,
        value: Option<&str>,
        default_selected: bool,
        selected: bool,
    ) -> Result<NodeId> {
        let id = self.element("option")?;
        self.set_text(id, text)?;
        if let Some(value) = value {
            self.set_attr_ns(id, "", "value", value)?;
        }
        if default_selected {
            self.set_attr_ns(id, "", "selected", "")?;
        }
        self.nodes[id].form_state.selected = Some(selected);
        Ok(id)
    }
    fn grow_options(&mut self, id: NodeId, count: usize) -> Result<Vec<NodeId>> {
        if self.nodes.len().saturating_add(count) > MAX_NODES {
            return Err("DOM node limit exceeded".into());
        }
        let mut roots = Vec::with_capacity(count);
        for _ in 0..count {
            let n = self.element("option")?;
            self.append(id, n)?;
            roots.push(n);
        }
        Ok(roots)
    }
    pub fn set_options_length(&mut self, id: NodeId, length: u32) -> Result<Vec<NodeId>> {
        self.require_select(id)?;
        let all = self.options(id);
        let length = length as usize;
        if length > 4096 {
            return Err("select option length limit exceeded".into());
        }
        if length == all.len() {
            return Ok(Vec::new());
        }
        self.materialize_select(id);
        let roots = if length > all.len() {
            self.grow_options(id, length - all.len())?
        } else {
            for &n in all[length..].iter().rev() {
                self.remove(n)?;
            }
            Vec::new()
        };
        self.reset_select_default(id, &roots);
        Ok(roots)
    }
    pub fn remove_option(&mut self, id: NodeId, index: i32) -> Result<()> {
        self.require_select(id)?;
        if index >= 0
            && let Some(&n) = self.options(id).get(index as usize)
        {
            self.materialize_select(id);
            self.remove(n)?;
            self.reset_select_default(id, &[]);
        }
        Ok(())
    }
    pub fn add_option(
        &mut self,
        id: NodeId,
        node: NodeId,
        before: Option<NodeId>,
        index: Option<i32>,
    ) -> Result<Vec<NodeId>> {
        self.require_select(id)?;
        if !self.is_html(node, "option") && !self.is_html(node, "optgroup") {
            return Err("Illegal option argument".into());
        }
        let mut p = Some(id);
        while let Some(n) = p {
            if n == node {
                return Err("HierarchyRequestError: option ancestor of select".into());
            }
            p = self.nodes[n].parent;
        }
        if let Some(n) = before {
            self.node(n)?;
            let mut p = self.nodes[n].parent;
            let mut descendant = false;
            while let Some(n) = p {
                if n == id {
                    descendant = true;
                    break;
                }
                p = self.nodes[n].parent;
            }
            if !descendant {
                return Err("NotFoundError: option reference outside select".into());
            }
        }
        if before == Some(node) {
            return Ok(Vec::new());
        }
        let reference = before.or_else(|| {
            index
                .filter(|n| *n >= 0)
                .and_then(|n| self.options(id).get(n as usize).copied())
        });
        let parent = reference.and_then(|n| self.nodes[n].parent).unwrap_or(id);
        self.materialize_select(id);
        let old = self.option_select(node).filter(|&s| s != id);
        if let Some(old) = old {
            self.materialize_select(old);
        }
        self.insert_before(parent, node, reference)?;
        self.reset_select_default(id, &[node]);
        if let Some(old) = old {
            self.reset_select_default(old, &[]);
        }
        Ok(vec![node])
    }
    pub fn set_option_index(
        &mut self,
        id: NodeId,
        index: u32,
        node: Option<NodeId>,
    ) -> Result<Vec<NodeId>> {
        self.require_select(id)?;
        let Some(node) = node else {
            if index <= i32::MAX as u32 {
                self.remove_option(id, index as i32)?;
            }
            return Ok(Vec::new());
        };
        if !self.is_html(node, "option") {
            return Err("Illegal HTMLOptionElement argument".into());
        }
        let index = index as usize;
        let all = self.options(id);
        if all.get(index) == Some(&node) {
            return Ok(Vec::new());
        }
        self.materialize_select(id);
        let old_select = self.option_select(node).filter(|&s| s != id);
        if let Some(old) = old_select {
            self.materialize_select(old);
        }
        let mut roots = Vec::new();
        if index >= all.len() {
            if index >= 4096 {
                return Err("select option index limit exceeded".into());
            }
            roots = self.grow_options(id, index - all.len())?;
            self.append(id, node)?;
            roots.push(node);
        } else {
            let old = all[index];
            let parent = self.nodes[old].parent.ok_or("missing option parent")?;
            roots.extend(self.replace_child(parent, node, old)?);
        }
        self.reset_select_default(id, &roots);
        if let Some(old) = old_select {
            self.reset_select_default(old, &[]);
        }
        Ok(roots)
    }
}
