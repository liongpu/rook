//! Bounded native focus authority and explicit computed-style eligibility.
use crate::{Document, Namespace, NodeId, Result, Styles};

/// Parse the leading signed HTML integer with a bounded `i32` result.
pub fn signed_integer(raw: &str) -> Option<i32> {
    let s = raw
        .trim_start_matches([' ', '\t', '\n', '\r', '\x0c'])
        .as_bytes();
    let mut at = usize::from(matches!(s.first(), Some(b'+' | b'-')));
    let start = at;
    while s.get(at).is_some_and(u8::is_ascii_digit) {
        at += 1;
    }
    if at == start {
        return None;
    }
    std::str::from_utf8(&s[..at]).ok()?.parse().ok()
}

impl Document {
    pub fn action_available(&self, id: NodeId) -> bool {
        if !self.connected(id) || self.tag(id).is_err() {
            return false;
        }
        let mut ancestor = Some(id);
        let mut child = None;
        while let Some(node) = ancestor {
            if self.attr_ns(node, "", "hidden").ok().flatten().is_some()
                || self.attr_ns(node, "", "inert").ok().flatten().is_some()
                || self.is_html(node, "template")
                || (self.nodes[node].namespace == Namespace::Html
                    && matches!(
                        self.tag(node),
                        Ok("button" | "input" | "select" | "textarea" | "option" | "optgroup")
                    )
                    && self.attr_ns(node, "", "disabled").ok().flatten().is_some())
                || (self.is_html(node, "fieldset")
                    && self.attr_ns(node, "", "disabled").ok().flatten().is_some()
                    && (child.is_none() || child != self.first_legend(node)))
            {
                return false;
            }
            child = Some(node);
            ancestor = self.shadow_including_parent(node);
        }
        self.attr_ns(id, "", "disabled").ok().flatten().is_none()
    }

    pub fn focusable(&self, id: NodeId) -> bool {
        if !self.action_available(id)
            || !matches!(self.nodes[id].namespace, Namespace::Html | Namespace::Svg)
        {
            return false;
        }
        if self.nodes[id].namespace == Namespace::Svg
            && !matches!(
                self.tag(id),
                Ok("svg"
                    | "g"
                    | "a"
                    | "rect"
                    | "circle"
                    | "ellipse"
                    | "line"
                    | "polyline"
                    | "polygon"
                    | "path"
                    | "use")
            )
        {
            return false;
        }
        if self.is_html(id, "input")
            && self
                .attr_ns(id, "", "type")
                .ok()
                .flatten()
                .is_some_and(|v| v.eq_ignore_ascii_case("hidden"))
        {
            return false;
        }
        if self
            .attr_ns(id, "", "tabindex")
            .ok()
            .flatten()
            .and_then(signed_integer)
            .is_some()
        {
            return true;
        }
        self.nodes[id].namespace == Namespace::Html
            && (matches!(self.tag(id), Ok("input" | "textarea" | "button" | "select"))
                || (self.is_html(id, "a") && self.attr_ns(id, "", "href").ok().flatten().is_some()))
    }

    pub fn tab_index(&self, id: NodeId) -> i32 {
        if let Ok(Some(raw)) = self.attr_ns(id, "", "tabindex")
            && let Some(n) = signed_integer(raw)
        {
            return n;
        }
        if self
            .nodes
            .get(id)
            .is_some_and(|n| n.namespace == Namespace::Html)
            && (matches!(self.tag(id), Ok("input" | "textarea" | "button" | "select"))
                || self.is_html(id, "a") && self.attr_ns(id, "", "href").ok().flatten().is_some())
        {
            0
        } else {
            -1
        }
    }

    pub fn focusable_with_styles(&self, styles: &mut Styles, id: NodeId) -> Result<bool> {
        if !self.focusable(id) {
            return Ok(false);
        }
        if styles.computed_property(self, id, "visibility")? != "visible" {
            return Ok(false);
        }
        let flat = styles.flat_tree(self)?;
        if flat.parent(self, id)?.is_none() {
            return Ok(false);
        }
        let mut n = Some(id);
        while let Some(id) = n {
            let node = self.node(id)?;
            if matches!(node.kind, crate::Kind::Element(_)) {
                if self.attr_ns(id, "", "inert")?.is_some() {
                    return Ok(false);
                }
                if node.namespace == Namespace::Svg
                    && matches!(
                        self.tag(id)?,
                        "defs" | "symbol" | "title" | "desc" | "metadata" | "style" | "script"
                    )
                {
                    return Ok(false);
                }
                if styles.computed_property(self, id, "display")? == "none" {
                    return Ok(false);
                }
            }
            n = flat.parent(self, id)?;
        }
        Ok(true)
    }

    /// Document focus order only: no browser chrome, frame or shadow scopes.
    pub fn next_focus(&self, styles: &mut Styles, reverse: bool) -> Result<Option<NodeId>> {
        let nodes = self.descendants(0);
        let mut stops = Vec::new();
        let mut radios: std::collections::BTreeMap<(Option<NodeId>, String), Vec<NodeId>> =
            std::collections::BTreeMap::new();
        for (index, id) in nodes.iter().copied().enumerate() {
            if self.tab_index(id) < 0 || !self.focusable_with_styles(styles, id)? {
                continue;
            }
            stops.push((self.tab_index(id), index, id));
            if self.is_html(id, "input")
                && self.input_type(id) == "radio"
                && let Some(name) = self.attr_ns(id, "", "name")?.filter(|s| !s.is_empty())
            {
                radios
                    .entry((self.form_owner(id)?, name.into()))
                    .or_default()
                    .push(id);
            }
        }
        let mut skipped = std::collections::BTreeSet::new();
        for group in radios.values() {
            let selected = group
                .iter()
                .copied()
                .find(|&n| self.checked(n).unwrap_or(false))
                .or_else(|| {
                    if reverse {
                        group.last().copied()
                    } else {
                        group.first().copied()
                    }
                });
            for &id in group {
                if Some(id) != selected {
                    skipped.insert(id);
                }
            }
        }
        stops.retain(|(_, _, id)| !skipped.contains(id));
        stops.sort_by_key(|(tab, index, _)| {
            (if *tab == 0 { i64::MAX } else { i64::from(*tab) }, *index)
        });
        let current = self.focused();
        if let Some(at) = stops.iter().position(|(_, _, id)| Some(*id) == current) {
            return Ok(if reverse {
                at.checked_sub(1).and_then(|i| stops.get(i))
            } else {
                stops.get(at + 1)
            }
            .map(|(_, _, id)| *id));
        }
        if let Some(current) = current
            && let Some(at) = nodes.iter().position(|&n| n == current)
        {
            return Ok(stops
                .iter()
                .filter(|(_, index, _)| if reverse { *index < at } else { *index > at })
                .min_by_key(|(_, index, _)| if reverse { usize::MAX - *index } else { *index })
                .map(|(_, _, id)| *id));
        }
        Ok(if reverse { stops.last() } else { stops.first() }.map(|(_, _, id)| *id))
    }

    pub(super) fn fix_focus(&mut self) {
        if self.focused.is_some_and(|id| !self.focusable(id)) {
            self.focused = None;
            self.focused_value = None;
            self.user_edited = false;
        }
        if self.hovered.is_some_and(|id| !self.connected(id)) {
            self.hovered = None;
        }
    }
    pub fn hovered(&self) -> Option<NodeId> {
        self.hovered
            .filter(|&id| id < self.nodes.len() && self.connected(id))
    }
    pub fn set_hover(&mut self, node: Option<NodeId>) -> Result<()> {
        if let Some(id) = node {
            self.node(id)?;
            if !self.connected(id) || self.tag(id).is_err() {
                return Err("invalid hover target".into());
            }
        }
        if self.hovered != node {
            self.hovered = node;
            self.changed();
        }
        Ok(())
    }
    pub fn focused(&self) -> Option<NodeId> {
        self.focused.filter(|&id| self.focusable(id))
    }
    pub fn set_focus(&mut self, node: Option<NodeId>) -> Result<()> {
        if let Some(id) = node {
            self.node(id)?;
            if !self.focusable(id) {
                return Err("invalid focus target".into());
            }
        }
        if self.focused != node {
            let initial = if let Some(id) = node
                && self.selection_supported(id)
            {
                Some(self.value_units(id)?)
            } else {
                None
            };
            self.focused = node;
            self.focused_value = initial;
            self.user_edited = false;
            self.changed();
        }
        Ok(())
    }
    pub fn active_element(&self) -> Option<NodeId> {
        self.focused()
            .map(|id| self.document_target(id))
            .or_else(|| {
                let root = self.nodes[0]
                    .children
                    .iter()
                    .copied()
                    .find(|&id| self.tag(id).is_ok())?;
                self.nodes[root]
                    .children
                    .iter()
                    .copied()
                    .find(|&id| self.is_html(id, "body"))
                    .or(Some(root))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn html_tabindex_parsing_does_not_wrap_and_foreign_names_cannot_forge_controls() {
        for (s, want) in [
            ("1x", Some(1)),
            (" +2 abc", Some(2)),
            ("1.4", Some(1)),
            ("2147483648", None),
            ("-2147483649", None),
            ("", None),
        ] {
            assert_eq!(signed_integer(s), want);
        }
        let d=Document::parse("<input id=a disabled><svg><input id=f tabindex=0/><rect id=r tabindex=0 width=10 height=10 /></svg>").unwrap();
        assert_eq!(d.tab_index(d.find_id("a").unwrap()), 0);
        assert!(!d.focusable(d.find_id("f").unwrap()));
        assert!(d.focusable(d.find_id("r").unwrap()));
    }
    #[test]
    fn css_hidden_stops_and_radio_owner_groups_are_native() {
        let d=Document::parse("<input id=a tabindex=2><input id=b tabindex=1><div style='display:none'><input tabindex=1></div><input id=c type=radio name=q><input id=d type=radio name=q checked><input id=e>").unwrap();
        let mut d = d;
        let mut styles = Styles::default();
        for name in ["b", "a", "d", "e"] {
            let n = d.next_focus(&mut styles, false).unwrap().unwrap();
            assert_eq!(d.attr(n, "id").unwrap(), Some(name));
            d.set_focus(Some(n)).unwrap();
        }
        assert_eq!(d.next_focus(&mut styles, false).unwrap(), None);
    }
    #[test]
    fn extended_caret_retains_anchor_across_direction_changes_and_utf16_pairs() {
        let mut d = Document::parse("<input id=x value='a😀b'>").unwrap();
        let x = d.find_id("x").unwrap();
        d.set_focus(Some(x)).unwrap();
        d.set_selection(x, 1, 1, crate::Direction::None).unwrap();
        d.extend_caret(x, "ArrowRight").unwrap();
        let s = d.selection(x).unwrap().unwrap();
        assert_eq!((s.start, s.end), (1, 3));
        d.extend_caret(x, "ArrowLeft").unwrap();
        d.extend_caret(x, "ArrowLeft").unwrap();
        let s = d.selection(x).unwrap().unwrap();
        assert_eq!(
            (s.start, s.end, s.direction),
            (0, 1, crate::Direction::Backward)
        );
        d.select_all(x).unwrap();
        assert_eq!(d.selection(x).unwrap().unwrap().end, 4);
    }
    #[test]
    fn disabled_html_ancestors_cannot_be_bypassed_by_foreign_svg_descendants() {
        let d =
            Document::parse("<button disabled><svg><path id=x d='M0 0H10V10Z'/></svg></button>")
                .unwrap();
        let x = d.query(0, "#x").unwrap()[0];
        assert!(!d.action_available(x));
    }
    #[test]
    fn native_focus_authority_and_detach_never_resurrects() {
        let mut doc = Document::parse("<input id=a><div id=b tabindex=-1></div><button id=c disabled>C</button><input id=h type=HIDDEN><div id=i inert><input id=x></div>").unwrap();
        let a = doc.find_id("a").unwrap();
        assert!(doc.focusable(a));
        assert!(doc.focusable(doc.find_id("b").unwrap()));
        for name in ["c", "h", "x"] {
            assert!(!doc.focusable(doc.find_id(name).unwrap()));
        }
        doc.set_focus(Some(a)).unwrap();
        let revision = doc.revision();
        doc.set_focus(Some(a)).unwrap();
        assert_eq!(doc.revision(), revision);
        doc.remove(a).unwrap();
        doc.append(3, a).unwrap();
        assert_eq!(doc.focused(), None);
        assert_eq!(doc.active_element(), Some(3));
        let fake = doc.element_ns("urn:page", "input").unwrap();
        doc.set_attr(fake, "tabindex", "0").unwrap();
        doc.append(3, fake).unwrap();
        assert!(!doc.focusable(fake));
    }
    #[test]
    fn namespace_attributes_and_ancestor_state_cannot_forge_focus() {
        let mut doc = Document::parse("<div id=p><input id=a></div>").unwrap();
        let a = doc.find_id("a").unwrap();
        let p = doc.find_id("p").unwrap();
        doc.set_attr_ns(a, "urn:page", "disabled", "").unwrap();
        doc.set_focus(Some(a)).unwrap();
        assert_eq!(doc.focused(), Some(a));
        doc.set_attr(p, "inert", "").unwrap();
        doc.remove_attr(p, "inert").unwrap();
        assert_eq!(doc.focused(), None);
    }
}
