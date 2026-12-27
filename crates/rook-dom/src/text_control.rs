//! Native UTF-16 text-control values, selection and atomic replacement.
use crate::{Document, NodeId, Result};
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

pub const MAX_VALUE_UNITS: usize = 64 * 1024;
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Forward,
    Backward,
    #[default]
    None,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub start: u32,
    pub end: u32,
    pub direction: Direction,
}
impl Direction {
    pub fn parse(value: &str) -> Self {
        match value {
            "forward" => Self::Forward,
            "backward" => Self::Backward,
            _ => Self::None,
        }
    }
}
impl Document {
    pub fn selection_supported(&self, id: NodeId) -> bool {
        self.is_html(id, "textarea")
            || self.is_html(id, "input")
                && !matches!(
                    self.attr_ns(id, "", "type")
                        .ok()
                        .flatten()
                        .unwrap_or("text")
                        .to_ascii_lowercase()
                        .as_str(),
                    "hidden"
                        | "email"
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
                )
    }
    pub fn editable(&self, id: NodeId) -> bool {
        self.selection_supported(id)
            && self.action_available(id)
            && self.attr_ns(id, "", "readonly").ok().flatten().is_none()
    }
    fn normalize_value(&self, id: NodeId, input: Vec<u16>) -> Vec<u16> {
        if self.is_html(id, "textarea") {
            let mut value = Vec::with_capacity(input.len());
            let mut at = 0;
            while at < input.len() {
                let c = input[at];
                if c == 13 {
                    value.push(10);
                    if input.get(at + 1) == Some(&10) {
                        at += 1;
                    }
                } else {
                    value.push(c);
                }
                at += 1;
            }
            value
        } else if self.is_html(id, "input") && self.selection_supported(id) {
            let value: Vec<u16> = input
                .into_iter()
                .filter(|c| !matches!(c, 10 | 13))
                .collect();
            if self
                .attr_ns(id, "", "type")
                .ok()
                .flatten()
                .is_some_and(|v| v.eq_ignore_ascii_case("url"))
            {
                let start = value
                    .iter()
                    .position(|c| !matches!(c, 9 | 10 | 12 | 13 | 32))
                    .unwrap_or(value.len());
                let end = value
                    .iter()
                    .rposition(|c| !matches!(c, 9 | 10 | 12 | 13 | 32))
                    .map_or(start, |i| i + 1);
                value[start..end].to_vec()
            } else {
                value
            }
        } else {
            input
        }
    }
    pub fn value_units(&self, id: NodeId) -> Result<Vec<u16>> {
        let node = self.node(id)?;
        if self.is_html(id, "select") {
            return Ok(self
                .selected_options(id)
                .first()
                .map(|&n| self.option_value(n))
                .transpose()?
                .unwrap_or_default()
                .encode_utf16()
                .collect());
        }
        if self.is_html(id, "option") {
            return Ok(self.option_value(id)?.encode_utf16().collect());
        }
        if self.is_html(id, "input") && matches!(self.input_type(id).as_str(), "checkbox" | "radio")
        {
            return Ok(self
                .attr_ns(id, "", "value")?
                .unwrap_or("on")
                .encode_utf16()
                .collect());
        }
        let value = if let Some(value) = &node.value {
            value.clone()
        } else {
            let raw = if self.is_html(id, "textarea") {
                self.text_content(id)?
            } else {
                node.attributes.get("value").cloned().unwrap_or_default()
            };
            self.normalize_value(id, raw.encode_utf16().collect())
        };
        if value.len() > MAX_VALUE_UNITS {
            return Err("text control value limit exceeded".into());
        }
        Ok(value)
    }
    pub fn set_value_units(&mut self, id: NodeId, input: Vec<u16>) -> Result<()> {
        self.tag(id)?;
        if input.len() > MAX_VALUE_UNITS {
            return Err("text control value limit exceeded".into());
        }
        if self.is_html(id, "select") {
            return self.set_select_value(id, &String::from_utf16_lossy(&input));
        }
        if self.is_html(id, "option")
            || self.is_html(id, "button")
            || self.is_html(id, "input")
                && matches!(
                    self.input_type(id).as_str(),
                    "hidden" | "checkbox" | "radio" | "submit" | "image" | "reset" | "button"
                )
        {
            return self.set_attr_ns(id, "", "value", &String::from_utf16_lossy(&input));
        }
        let value = self.normalize_value(id, input);
        let previous = self.value_units(id)?;
        if self.nodes[id].value.is_some() && value == previous {
            self.nodes[id].value_dirty = true;
            return Ok(());
        }
        self.charge(value.len() * 2)?;
        if value != previous {
            let end = value.len() as u32;
            self.nodes[id].selection = Selection {
                start: end,
                end,
                direction: Direction::None,
            };
        }
        self.nodes[id].value = Some(value);
        self.nodes[id].value_dirty = true;
        Ok(())
    }
    pub fn selection(&self, id: NodeId) -> Result<Option<Selection>> {
        self.node(id)?;
        if !self.selection_supported(id) {
            return Ok(None);
        }
        let mut selection = self.nodes[id].selection;
        let len = self.value_units(id)?.len() as u32;
        selection.start = selection.start.min(len);
        selection.end = selection.end.min(len);
        Ok(Some(selection))
    }
    pub fn set_selection(
        &mut self,
        id: NodeId,
        start: u32,
        end: u32,
        direction: Direction,
    ) -> Result<bool> {
        let old = self
            .selection(id)?
            .ok_or("InvalidStateError: selection does not apply to this control")?;
        let len = self.value_units(id)?.len() as u32;
        let end = end.min(len);
        let next = Selection {
            start: start.min(end),
            end,
            direction,
        };
        if old == next {
            return Ok(false);
        }
        self.nodes[id].selection = next;
        self.changed();
        Ok(true)
    }
    pub(super) fn fix_selection(&mut self, id: NodeId) {
        if let Ok(Some(selection)) = self.selection(id) {
            self.nodes[id].selection = selection;
        } else if let Some(node) = self.nodes.get_mut(id) {
            node.selection = Selection::default();
        }
    }
    pub(super) fn fix_selection_ancestors(&mut self, id: NodeId) {
        if !self.has_textarea {
            return;
        }
        let mut current = Some(id);
        while let Some(node) = current {
            if self.is_html(node, "textarea") {
                if !self.nodes[node].value_dirty {
                    self.nodes[node].value = None;
                }
                self.fix_selection(node);
                break;
            }
            current = self.nodes[node].parent;
        }
    }
    pub fn replace_range(
        &mut self,
        id: NodeId,
        replacement: Vec<u16>,
        start: u32,
        end: u32,
        mode: &str,
    ) -> Result<bool> {
        let old = self
            .selection(id)?
            .ok_or("InvalidStateError: selection does not apply to this control")?;
        if start > end {
            self.set_value_units(id, self.value_units(id)?)?;
            return Err("IndexSizeError: range start exceeds end".into());
        }
        if !matches!(mode, "select" | "start" | "end" | "preserve") {
            return Err("invalid selection mode".into());
        }
        let value = self.value_units(id)?;
        let start = (start as usize).min(value.len());
        let end = (end as usize).min(value.len());
        if replacement.len() > MAX_VALUE_UNITS
            || value.len() - (end - start) + replacement.len() > MAX_VALUE_UNITS
        {
            return Err("text control value limit exceeded".into());
        }
        let mut next = Vec::with_capacity(value.len() - (end - start) + replacement.len());
        next.extend_from_slice(&value[..start]);
        next.extend_from_slice(&replacement);
        next.extend_from_slice(&value[end..]);
        let new_end = start + replacement.len();
        let delta = replacement.len() as i64 - (end - start) as i64;
        let adjust = |at: u32, is_end: bool| {
            let at = at as usize;
            if at > end {
                (at as i64 + delta) as u32
            } else if at > start {
                if is_end { new_end as u32 } else { start as u32 }
            } else {
                at as u32
            }
        };
        let (a, b) = match mode {
            "select" => (start as u32, new_end as u32),
            "start" => (start as u32, start as u32),
            "end" => (new_end as u32, new_end as u32),
            _ => (adjust(old.start, false), adjust(old.end, true)),
        };
        // Charge and normalize before committing either value or selection.
        self.set_value_units(id, next)?;
        // setRangeText's internal value change does not count as an intermediate
        // cursor move for the select-event comparison.
        self.nodes[id].selection = old;
        self.set_selection(id, a, b, Direction::None)?;
        Ok(self.nodes[id].selection != old)
    }
    pub fn edit_plan(
        &self,
        id: NodeId,
        key: &str,
    ) -> Result<Option<(&'static str, Option<String>)>> {
        if self.focused() != Some(id) || !self.selection_supported(id) || !self.action_available(id)
        {
            return Ok(None);
        }
        Ok(match key {
            "Backspace" => Some(("deleteContentBackward", None)),
            "Delete" => Some(("deleteContentForward", None)),
            "Enter" if self.is_html(id, "textarea") => Some(("insertLineBreak", None)),
            _ if key.chars().count() == 1 && key.chars().all(|c| !c.is_control()) => {
                Some(("insertText", Some(key.into())))
            }
            _ => None,
        })
    }
    fn grapheme_edge(value: &[u16], at: u32, forward: bool) -> u32 {
        let text = String::from_utf16_lossy(value);
        let mut cursor = 0u32;
        let mut previous = 0;
        for part in text.graphemes(true) {
            cursor += part.encode_utf16().count() as u32;
            if forward && cursor > at {
                return cursor;
            }
            if !forward && cursor >= at {
                return previous;
            }
            previous = cursor;
        }
        if forward {
            value.len() as u32
        } else {
            previous
        }
    }
    pub fn edit_key(&mut self, id: NodeId, key: &str) -> Result<(bool, bool)> {
        if !self.editable(id) {
            return Ok((false, false));
        }
        let Some((kind, data)) = self.edit_plan(id, key)? else {
            return Ok((false, false));
        };
        let old = self.selection(id)?.ok_or("invalid edit target")?;
        let value = self.value_units(id)?;
        let (mut start, mut end) = (old.start, old.end);
        if start == end {
            if key == "Backspace" {
                start = crate::backspace::edge(&value, start);
            }
            if key == "Delete" {
                end = Self::grapheme_edge(&value, end, true);
            }
        }
        let replacement: Vec<u16> = if kind == "insertLineBreak" {
            vec![10]
        } else {
            data.unwrap_or_default().encode_utf16().collect()
        };
        let next_len = value.len() - (end - start) as usize + replacement.len();
        if !replacement.is_empty()
            && self
                .attr_ns(id, "", "maxlength")?
                .and_then(|v| v.trim().parse::<usize>().ok())
                .is_some_and(|max| next_len > max)
        {
            return Ok((false, false));
        }
        let mut next = Vec::with_capacity(next_len);
        next.extend_from_slice(&value[..start as usize]);
        next.extend_from_slice(&replacement);
        next.extend_from_slice(&value[end as usize..]);
        let next = self.normalize_value(id, next);
        if next == value {
            return Ok((false, false));
        }
        self.set_value_units(id, next)?;
        let at = start + replacement.len() as u32;
        self.set_selection(id, at, at, Direction::None)?;
        self.user_edited = true;
        Ok((true, self.nodes[id].selection != old))
    }
    pub fn commit_control(&mut self, id: NodeId) -> Result<bool> {
        if self.focused() != Some(id) || self.focused_value.is_none() {
            return Ok(false);
        }
        let value = self.value_units(id)?;
        let changed = self.user_edited && self.focused_value.as_deref() != Some(value.as_slice());
        self.focused_value = Some(value);
        self.user_edited = false;
        Ok(changed)
    }
    pub fn move_caret(&mut self, id: NodeId, key: &str) -> Result<bool> {
        if self.focused() != Some(id) || !self.selection_supported(id) || !self.action_available(id)
        {
            return Ok(false);
        }
        let old = self.selection(id)?.ok_or("invalid caret target")?;
        let value = self.value_units(id)?;
        let at = match key {
            "ArrowLeft" => {
                if old.start != old.end {
                    old.start
                } else {
                    Self::grapheme_edge(&value, old.start, false)
                }
            }
            "ArrowRight" => {
                if old.start != old.end {
                    old.end
                } else {
                    Self::grapheme_edge(&value, old.end, true)
                }
            }
            "Home" => value[..old.start as usize]
                .iter()
                .rposition(|c| *c == 10)
                .map_or(0, |i| i as u32 + 1),
            "End" => value[old.end as usize..]
                .iter()
                .position(|c| *c == 10)
                .map_or(value.len() as u32, |i| old.end + i as u32),
            _ => return Ok(false),
        };
        self.set_selection(id, at, at, Direction::None)
    }

    pub fn select_all(&mut self, id: NodeId) -> Result<bool> {
        if self.focused() != Some(id) || !self.selection_supported(id) || !self.action_available(id)
        {
            return Ok(false);
        }
        let len = self.value_units(id)?.len() as u32;
        self.set_selection(id, 0, len, Direction::Forward)
    }

    pub fn extend_caret(&mut self, id: NodeId, key: &str) -> Result<bool> {
        if self.focused() != Some(id) || !self.selection_supported(id) || !self.action_available(id)
        {
            return Ok(false);
        }
        let old = self.selection(id)?.ok_or("invalid caret target")?;
        let value = self.value_units(id)?;
        let (anchor, focus) = if old.direction == Direction::Backward {
            (old.end, old.start)
        } else {
            (old.start, old.end)
        };
        let at = match key {
            "ArrowLeft" => Self::grapheme_edge(&value, focus, false),
            "ArrowRight" => Self::grapheme_edge(&value, focus, true),
            "Home" => value[..focus as usize]
                .iter()
                .rposition(|c| *c == 10)
                .map_or(0, |i| i as u32 + 1),
            "End" => value[focus as usize..]
                .iter()
                .position(|c| *c == 10)
                .map_or(value.len() as u32, |i| focus + i as u32),
            _ => return Ok(false),
        };
        self.set_selection(
            id,
            at.min(anchor),
            at.max(anchor),
            if at < anchor {
                Direction::Backward
            } else {
                Direction::Forward
            },
        )
    }
}
