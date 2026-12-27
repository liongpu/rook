use super::{MAX_STYLE_BYTES, Result, charge};
use rook_css::{Declaration, Kind, Token};
use std::{collections::BTreeMap, rc::Rc};

const MAX_CUSTOM_PROPERTIES: usize = 1024;

#[derive(Debug, Default)]
pub(super) struct CustomProperties {
    pub values: BTreeMap<String, String>,
    bytes: usize,
}

impl CustomProperties {
    pub fn from_values(values: BTreeMap<String, String>) -> Result<Self> {
        check_count(values.len())?;
        let bytes = values
            .iter()
            .map(|(name, value)| name.len() + value.len())
            .sum();
        check_bytes(bytes)?;
        Ok(Self { values, bytes })
    }

    pub fn retained_bytes(&self) -> usize {
        self.bytes + 64 * self.values.len()
    }
}

pub(super) fn cascade<'a>(
    inherited: &Rc<CustomProperties>,
    declarations: impl Iterator<Item = &'a Declaration>,
    work: &mut usize,
) -> Result<Rc<CustomProperties>> {
    let edits: BTreeMap<&str, Option<&str>> = declarations
        .filter_map(|d| {
            if !d.name.starts_with("--")
                || ["inherit", "unset", "revert"]
                    .iter()
                    .any(|keyword| d.value.eq_ignore_ascii_case(keyword))
            {
                return None;
            }
            let value = (!d.value.eq_ignore_ascii_case("initial")).then_some(d.value.as_str());
            (inherited.values.get(d.name.as_str()).map(String::as_str) != value)
                .then_some((d.name.as_str(), value))
        })
        .collect();
    if edits.is_empty() {
        return Ok(Rc::clone(inherited));
    }

    let authored: BTreeMap<&str, &str> = edits
        .iter()
        .filter_map(|(&name, &value)| value.map(|value| (name, value)))
        .collect();
    charge(work, inherited.values.len() + edits.len())?;
    let kept: Vec<_> = inherited
        .values
        .iter()
        .filter(|(name, _)| !edits.contains_key(name.as_str()))
        .collect();
    check_count(kept.len() + authored.len())?;
    let mut bytes = kept
        .iter()
        .map(|(name, value)| name.len() + value.len())
        .sum();
    let input_bytes = authored
        .iter()
        .map(|(name, value)| name.len() + value.len())
        .sum::<usize>();
    check_bytes(bytes + input_bytes)?;
    charge(work, bytes)?;
    let mut values: BTreeMap<_, _> = kept
        .into_iter()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();

    // Computed values inherited from the parent have already resolved their var()
    // references. Only local declarations contribute vertices to this graph.
    let index: BTreeMap<_, _> = authored
        .keys()
        .enumerate()
        .map(|(id, &name)| (name, id))
        .collect();
    let mut forward = vec![Vec::new(); index.len()];
    let mut reverse = vec![Vec::new(); index.len()];
    let mut parsed = Vec::with_capacity(index.len());
    for (id, (name, value)) in authored.into_iter().enumerate() {
        let tokens = tokenize(value, work)?;
        charge(work, tokens.len())?;
        for (at, token) in tokens.iter().enumerate() {
            if is_var(token)
                && let Some(Token {
                    kind: Kind::Ident(key),
                    ..
                }) = tokens[at + 1..].iter().find(|t| t.kind != Kind::Space)
                && let Some(&dependency) = index.get(key.as_str())
            {
                forward[id].push(dependency);
                reverse[dependency].push(id);
            }
        }
        parsed.push((name, tokens));
    }

    let (order, cyclic) = dependencies(&forward, &reverse, work)?;
    for id in order {
        if cyclic[id] {
            continue;
        }
        let (name, tokens) = &parsed[id];
        if let Some(value) = resolve(tokens, &values, work)? {
            bytes += name.len() + value.len();
            check_bytes(bytes)?;
            values.insert((*name).into(), value);
        }
    }
    Ok(Rc::new(CustomProperties { values, bytes }))
}

fn check_count(count: usize) -> Result<()> {
    if count > MAX_CUSTOM_PROPERTIES {
        return Err("CSS custom property count limit exceeded".into());
    }
    Ok(())
}

fn check_bytes(bytes: usize) -> Result<()> {
    if bytes > MAX_STYLE_BYTES {
        return Err("CSS variable byte expansion limit exceeded".into());
    }
    Ok(())
}

fn dependencies(
    forward: &[Vec<usize>],
    reverse: &[Vec<usize>],
    work: &mut usize,
) -> Result<(Vec<usize>, Vec<bool>)> {
    // The first walk finishes dependencies before their dependents. The reverse
    // walk partitions strongly connected components, including cycles with branches.
    let mut finished = Vec::with_capacity(forward.len());
    let mut seen = vec![false; forward.len()];
    for root in 0..forward.len() {
        if std::mem::replace(&mut seen[root], true) {
            continue;
        }
        let mut stack = vec![(root, forward[root].iter())];
        while let Some((node, edges)) = stack.last_mut() {
            charge(work, 1)?;
            if let Some(&next) = edges.next() {
                if !std::mem::replace(&mut seen[next], true) {
                    stack.push((next, forward[next].iter()));
                }
            } else {
                finished.push(*node);
                stack.pop();
            }
        }
    }

    seen.fill(false);
    let mut cyclic = vec![false; forward.len()];
    for &root in finished.iter().rev() {
        if std::mem::replace(&mut seen[root], true) {
            continue;
        }
        let mut component = vec![root];
        let mut at = 0;
        while at < component.len() {
            let edges = &reverse[component[at]];
            charge(work, edges.len() + 1)?;
            for &next in edges {
                if !std::mem::replace(&mut seen[next], true) {
                    component.push(next);
                }
            }
            at += 1;
        }
        if component.len() > 1 || forward[root].contains(&root) {
            for node in component {
                cyclic[node] = true;
            }
        }
    }
    Ok((finished, cyclic))
}

fn is_var(token: &Token) -> bool {
    matches!(&token.kind, Kind::Function(name) if name.eq_ignore_ascii_case("var"))
}

fn tokenize(value: &str, work: &mut usize) -> Result<Vec<Token>> {
    charge(work, value.len())?;
    rook_css::tokenize(value)
}

pub(super) fn substitute(
    value: &str,
    values: &BTreeMap<String, String>,
    work: &mut usize,
) -> Result<Option<String>> {
    resolve(&tokenize(value, work)?, values, work)
}

fn resolve(
    tokens: &[Token],
    values: &BTreeMap<String, String>,
    work: &mut usize,
) -> Result<Option<String>> {
    let mut out = Expanded::default();
    if !out.expand(tokens, values, work, 0)? {
        return Ok(None);
    }
    let value = rook_css::serialize(&out.tokens);
    check_bytes(value.len())?;
    Ok(Some(value))
}

#[derive(Default)]
struct Expanded {
    tokens: Vec<Token>,
    source_bytes: usize,
}

impl Expanded {
    fn reserve(&mut self, bytes: usize, tokens: usize) -> Result<()> {
        self.source_bytes += bytes;
        check_bytes(self.source_bytes)?;
        if self.tokens.len() + tokens > rook_css::MAX_TOKENS {
            return Err("CSS variable token expansion limit exceeded".into());
        }
        Ok(())
    }

    fn expand(
        &mut self,
        tokens: &[Token],
        values: &BTreeMap<String, String>,
        work: &mut usize,
        depth: usize,
    ) -> Result<bool> {
        if depth > rook_css::MAX_DEPTH {
            return Err("CSS variable depth limit exceeded".into());
        }
        let mut at = 0;
        while let Some(token) = tokens.get(at) {
            charge(work, 1)?;
            if !is_var(token) {
                self.reserve(token.end - token.start, 1)?;
                self.tokens.push(token.clone());
                at += 1;
                continue;
            }

            let mut end = at + 1;
            let mut level = 1;
            while end < tokens.len() {
                charge(work, 1)?;
                match tokens[end].kind {
                    Kind::Function(_) | Kind::Open('(') => level += 1,
                    Kind::Close(')') => {
                        level -= 1;
                        if level == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                end += 1;
            }
            if end == tokens.len() {
                return Ok(false);
            }
            let args = &tokens[at + 1..end];
            let mut significant = args
                .iter()
                .enumerate()
                .filter(|(_, t)| t.kind != Kind::Space);
            let Some((
                _,
                Token {
                    kind: Kind::Ident(name),
                    ..
                },
            )) = significant.next()
            else {
                return Ok(false);
            };
            if let Some(value) = values.get(name) {
                self.reserve(value.len(), 0)?;
                let replacement = tokenize(value, work)?;
                charge(work, replacement.len())?;
                self.reserve(0, replacement.len())?;
                self.tokens.extend(replacement);
            } else if let Some((
                comma,
                Token {
                    kind: Kind::Comma, ..
                },
            )) = significant.next()
            {
                if !self.expand(&args[comma + 1..], values, work, depth + 1)? {
                    return Ok(false);
                }
            } else {
                return Ok(false);
            }
            at = end + 1;
        }
        Ok(true)
    }
}
