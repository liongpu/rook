use super::{
    Matcher, ParseContext, Part, is_space, parse_in, split_groups, without_pseudo_elements,
};
use crate::{Document, Kind, NodeId, Result};
use rook_css::{Kind as TokenKind, Token};
use std::collections::{BTreeMap, HashMap};

const _: () = assert!(crate::MAX_NODES <= u16::MAX as usize);

#[derive(Debug)]
pub(super) struct PositionSelector {
    step: i64,
    offset: i64,
    reverse: bool,
    only: bool,
    of_type: bool,
    pub(super) filter: Vec<Vec<Part>>,
}

impl PositionSelector {
    pub(super) fn parse(name: &str, tokens: &[Token], context: ParseContext) -> Result<Self> {
        let of_type = name.ends_with("of-type");
        let filter_at = tokens.iter().position(|token| {
            matches!(&token.kind, TokenKind::Ident(word) if word.eq_ignore_ascii_case("of"))
        });
        let filter = if let Some(at) = filter_at {
            if of_type {
                return Err("of-type selectors do not take an of filter".into());
            }
            let context = if context == ParseContext::Relative {
                ParseContext::InsideHas
            } else {
                context
            };
            split_groups(&tokens[at + 1..], false)?
                .into_iter()
                .map(|branch| parse_in(branch, context).and_then(without_pseudo_elements))
                .collect::<Result<_>>()?
        } else {
            Vec::new()
        };
        let formula_tokens = &tokens[..filter_at.unwrap_or(tokens.len())];
        let adjacent_leading_sign = formula_tokens
            .iter()
            .skip_while(|token| is_space(token))
            .nth(1)
            .is_some_and(|token| !is_space(token));
        let formula = formula_tokens
            .iter()
            .filter(|token| !is_space(token))
            .collect::<Vec<_>>();
        let (step, offset) = parse_formula(&formula, adjacent_leading_sign)
            .ok_or("invalid selector An+B formula")?;
        Ok(Self {
            step,
            offset,
            reverse: name.starts_with("nth-last-"),
            only: false,
            of_type,
            filter,
        })
    }

    pub(super) fn edge_of_type(name: &str) -> Self {
        Self {
            step: 0,
            offset: 1,
            reverse: name == "last-of-type",
            only: name == "only-of-type",
            of_type: true,
            filter: Vec::new(),
        }
    }

    fn matches_rank(&self, rank: u16) -> bool {
        if rank == 0 {
            return false;
        }
        let delta = i128::from(rank) - i128::from(self.offset);
        let step = i128::from(self.step);
        if step == 0 {
            delta == 0
        } else {
            delta % step == 0 && delta / step >= 0
        }
    }
}

fn parse_formula(tokens: &[&Token], adjacent_leading_sign: bool) -> Option<(i64, i64)> {
    let (first, rest) = tokens.split_first()?;
    let (step, unit, rest) = match (&first.kind, rest) {
        (TokenKind::Ident(word), []) if word.eq_ignore_ascii_case("odd") => return Some((2, 1)),
        (TokenKind::Ident(word), []) if word.eq_ignore_ascii_case("even") => return Some((2, 0)),
        (TokenKind::Number(value), []) => return Some((0, value.parse().ok()?)),
        (TokenKind::Dimension(value, unit), rest) => (value.parse().ok()?, unit.as_str(), rest),
        (TokenKind::Ident(unit), rest) => match unit.strip_prefix('-') {
            Some(unit) => (-1, unit, rest),
            None => (1, unit.as_str(), rest),
        },
        (TokenKind::Delim('+'), [ident, rest @ ..]) if adjacent_leading_sign => {
            let TokenKind::Ident(unit) = &ident.kind else {
                return None;
            };
            (1, unit.as_str(), rest)
        }
        _ => return None,
    };
    let suffix = unit.strip_prefix(['n', 'N'])?;
    let offset = match (suffix, rest) {
        ("", []) => 0,
        ("", [token]) => match &token.kind {
            TokenKind::Number(value) if value.starts_with(['+', '-']) => value.parse().ok()?,
            _ => return None,
        },
        ("", [sign, number]) => match &sign.kind {
            TokenKind::Delim(sign @ ('+' | '-')) => signed_offset(*sign, number)?,
            _ => return None,
        },
        ("-", [number]) => signed_offset('-', number)?,
        (suffix, []) if suffix.starts_with('-') => suffix.parse().ok()?,
        _ => return None,
    };
    Some((step, offset))
}

fn signed_offset(sign: char, token: &Token) -> Option<i64> {
    let TokenKind::Number(value) = &token.kind else {
        return None;
    };
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if sign == '-' {
        format!("-{value}").parse().ok()
    } else {
        value.parse().ok()
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Rank {
    forward: u16,
    reverse: u16,
}

#[derive(Default)]
pub(super) struct SiblingPositions {
    indexed: Vec<bool>,
    child: Vec<Rank>,
    typed: Vec<Rank>,
}

impl SiblingPositions {
    fn rank(
        &mut self,
        document: &Document,
        parent: NodeId,
        id: NodeId,
        of_type: bool,
        mut charge: impl FnMut(usize) -> Result<()>,
    ) -> Result<Rank> {
        if self.indexed.is_empty() {
            let len = document.len();
            charge(len)?;
            self.indexed.resize(len, false);
            self.child.resize(len, Rank::default());
            self.typed.resize(len, Rank::default());
        }
        if !self.indexed[parent] {
            self.index_parent(document, parent, charge)?;
        }
        Ok(if of_type {
            self.typed[id]
        } else {
            self.child[id]
        })
    }

    fn index_parent(
        &mut self,
        document: &Document,
        parent: NodeId,
        mut charge: impl FnMut(usize) -> Result<()>,
    ) -> Result<()> {
        let children = &document.nodes[parent].children;
        charge(children.len() * 2)?;
        let mut count = 0u16;
        let mut types = HashMap::<(Option<&str>, &str), u16>::new();
        for &child in children {
            let node = &document.nodes[child];
            if let Kind::Element(name) = &node.kind {
                count += 1;
                let typed = types.entry((node.namespace.uri(), name)).or_default();
                *typed += 1;
                self.child[child].forward = count;
                self.typed[child].forward = *typed;
            }
        }
        for &child in children {
            let node = &document.nodes[child];
            if let Kind::Element(name) = &node.kind {
                self.child[child].reverse = count - self.child[child].forward + 1;
                let total = types[&(node.namespace.uri(), name.as_str())];
                self.typed[child].reverse = total - self.typed[child].forward + 1;
            }
        }
        self.indexed[parent] = true;
        Ok(())
    }
}

pub(super) type FilteredPositions =
    BTreeMap<(*const PositionSelector, NodeId), HashMap<NodeId, Rank>>;

impl Matcher<'_> {
    pub(super) fn matches_position(&mut self, id: NodeId, test: &PositionSelector) -> Result<bool> {
        let rank = match self.document.node(id)?.parent {
            None => {
                if !test.filter.is_empty() && !self.matches_position_filter(id, &test.filter)? {
                    return Ok(false);
                }
                Rank {
                    forward: 1,
                    reverse: 1,
                }
            }
            Some(parent) if test.filter.is_empty() => {
                let context = self.context;
                context.positions.borrow_mut().rank(
                    self.document,
                    parent,
                    id,
                    test.of_type,
                    |cost| self.charge(cost),
                )?
            }
            Some(parent) => {
                let key = (std::ptr::from_ref(test), parent);
                if !self.filtered_positions.contains_key(&key) {
                    self.cache_filtered_positions(parent, key, &test.filter)?;
                }
                self.filtered_positions[&key]
                    .get(&id)
                    .copied()
                    .unwrap_or_default()
            }
        };
        let position = if test.reverse {
            rank.reverse
        } else {
            rank.forward
        };
        Ok(test.matches_rank(position) && (!test.only || rank.reverse == 1))
    }

    fn cache_filtered_positions(
        &mut self,
        parent: NodeId,
        key: (*const PositionSelector, NodeId),
        filter: &[Vec<Part>],
    ) -> Result<()> {
        let children = &self.document.node(parent)?.children;
        self.charge(children.len())?;
        let mut rows = HashMap::new();
        for &id in children {
            if matches!(self.document.nodes[id].kind, Kind::Element(_))
                && self.matches_position_filter(id, filter)?
            {
                let forward = rows.len() as u16 + 1;
                rows.insert(
                    id,
                    Rank {
                        forward,
                        reverse: 0,
                    },
                );
            }
        }
        self.charge(rows.len())?;
        let count = rows.len() as u16;
        for rank in rows.values_mut() {
            rank.reverse = count - rank.forward + 1;
        }
        self.filtered_positions.insert(key, rows);
        Ok(())
    }

    fn matches_position_filter(&mut self, id: NodeId, filter: &[Vec<Part>]) -> Result<bool> {
        for parts in filter {
            self.charge(1)?;
            if self.matches_branch(id, parts, false)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
