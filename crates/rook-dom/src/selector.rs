use crate::form::{FormSelector, FormSelectorCache};
use crate::{Document, Kind, NodeId, Result};
use rook_css::{Kind as TokenKind, Token, tokenize};
use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, HashMap};

mod attributes;
mod positions;
use attributes::AttributeTest;
use positions::{FilteredPositions, PositionSelector, SiblingPositions};

#[derive(Debug)]
enum Test {
    Pseudo(String),
    Scope,
    Form(FormSelector),
    Position(Box<PositionSelector>),
    Logical(Logic, Vec<Vec<Part>>),
    Has(Vec<Vec<Part>>),
    Host(Option<Vec<Test>>),
    Tag { normal: String, html: String },
    Id(String),
    Class(String),
    Attr(AttributeTest),
}
#[derive(Debug)]
struct Part {
    tests: Vec<Test>,
    combinator: Combinator,
    allows_host: bool,
    requires_host: bool,
    pseudo_element: Option<PseudoElement>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Logic {
    Is,
    Where,
    Not,
}

#[derive(Clone, Copy, Debug)]
enum Combinator {
    Descendant,
    Child,
    Adjacent,
    Subsequent,
}

impl Combinator {
    fn parse(kind: &TokenKind) -> Option<Self> {
        match kind {
            TokenKind::Delim('>') => Some(Self::Child),
            TokenKind::Delim('+') => Some(Self::Adjacent),
            TokenKind::Delim('~') => Some(Self::Subsequent),
            _ => None,
        }
    }
}

const BYTE_LIMIT: usize = 1024;
const QUERY_WORK_LIMIT: usize = 1_000_000;
const STYLE_WORK_LIMIT: usize = 4_000_000;

pub fn query(document: &Document, root: NodeId, source: &str) -> Result<Vec<NodeId>> {
    query_parsed(document, root, &parse_dom_selectors(source)?)
}

pub(super) fn query_first(
    document: &Document,
    root: NodeId,
    source: &str,
) -> Result<Option<NodeId>> {
    let selectors = parse_dom_selectors(source)?;
    if let [group] = selectors.as_slice()
        && let [part] = group.as_slice()
        && part.pseudo_element.is_none()
        && matches!(
            &part.tests[..],
            [Test::Tag { .. } | Test::Id(_) | Test::Class(_)]
        )
    {
        // These tests need neither relationships nor focus. A direct scan
        // charges the existing test budget and stops at the first match.
        let context = SelectorContext::default();
        let mut work = 0;
        let mut matcher = Matcher::new(document, None, None, &context, &mut work, QUERY_WORK_LIMIT);
        for id in document.descendant_ids(root) {
            if matcher.matches_tests(id, &part.tests, false)? {
                return Ok(Some(id));
            }
        }
        return Ok(None);
    }
    Ok(query_parsed(document, root, &selectors)?.into_iter().next())
}

fn query_parsed(document: &Document, root: NodeId, selectors: &[Vec<Part>]) -> Result<Vec<NodeId>> {
    if root == 0
        && document.focused().is_none()
        && document.len() >= 1024
        && selectors
            .iter()
            .flatten()
            .all(|p| p.pseudo_element.is_none() && matches!(p.tests.as_slice(), [Test::Class(_)]))
        && let Some(index) = document
            .query_classes
            .get_or_init(|| QueryClasses::build(document))
    {
        return index.query(document, selectors);
    }
    let descendants = document.descendants(root);
    if selectors.len() == 1 {
        let mut selected = Vec::new();
        visit_dom_matches(document, root, selectors, &descendants, |id| {
            selected.push(id)
        })?;
        return Ok(selected);
    }
    let mut selected = vec![false; document.len()];
    visit_dom_matches(document, root, selectors, &descendants, |id| {
        selected[id] = true;
    })?;
    Ok(descendants.into_iter().filter(|&id| selected[id]).collect())
}

pub fn matches(document: &Document, element: NodeId, source: &str) -> Result<bool> {
    document.tag(element)?;
    let selectors = parse_dom_selectors(source)?;
    let mut matched = false;
    visit_dom_matches(document, element, &selectors, &[element], |_| {
        matched = true;
    })?;
    Ok(matched)
}

pub fn closest(document: &Document, element: NodeId, source: &str) -> Result<Option<NodeId>> {
    document.tag(element)?;
    let selectors = parse_dom_selectors(source)?;
    let mut ancestors = Vec::new();
    let mut current = Some(element);
    while let Some(id) = current {
        let node = document.node(id)?;
        if matches!(node.kind, Kind::Element(_)) {
            ancestors.push(id);
        }
        current = node.parent;
    }
    let mut matched = Vec::new();
    visit_dom_matches(document, element, &selectors, &ancestors, |id| {
        matched.push(id);
    })?;
    Ok(ancestors.into_iter().find(|id| matched.contains(id)))
}

fn parse_dom_selectors(source: &str) -> Result<Vec<Vec<Part>>> {
    if source.len() > BYTE_LIMIT {
        return Err("QuotaExceededError: selector byte limit exceeded".into());
    }
    tokenize(source)
        .and_then(|tokens| {
            split_groups(&tokens, false)?
                .into_iter()
                .map(parse)
                .collect()
        })
        .map_err(|error| format!("SyntaxError: {error}"))
}

fn visit_dom_matches(
    document: &Document,
    reference: NodeId,
    selectors: &[Vec<Part>],
    subjects: &[NodeId],
    mut visit: impl FnMut(NodeId),
) -> Result<()> {
    let mut context = if document.focused().is_some() {
        SelectorContext::new(document, &crate::FlatTree::build(document)?)
    } else {
        SelectorContext::default()
    };
    context.tree_member = Some(reference);
    context.reference = match document.node(reference)?.kind {
        Kind::Element(_) => Some(reference),
        Kind::Document => document_element(document, reference),
        _ => None,
    };
    let mut work = 0;
    for parts in selectors {
        if parts
            .last()
            .is_some_and(|part| part.pseudo_element.is_some())
        {
            continue;
        }
        let mut matcher = Matcher::new(document, None, None, &context, &mut work, QUERY_WORK_LIMIT);
        matcher.visit_matches(parts, Some(subjects), &mut visit)?;
    }
    Ok(())
}
// Document queries can repeat class lookups across many selector groups.
// Retain only ordered element IDs and a bounded set of folded class keys.
// Tags, relative selectors and queries in other roots keep their normal path.
#[derive(Debug, Default)]
pub(super) struct QueryClasses {
    elements: Vec<NodeId>,
    classes: HashMap<Box<str>, Vec<NodeId>>,
    descendants: usize,
}

impl QueryClasses {
    fn build(doc: &Document) -> Option<Box<Self>> {
        let mut index = Box::<Self>::default();
        let mut remaining = 32 * 1024usize;
        let mut entries = 0;
        for id in doc.descendants(0) {
            index.descendants += 1;
            let n = &doc.nodes[id];
            if !matches!(n.kind, Kind::Element(_)) {
                continue;
            }
            index.elements.push(id);
            let Some(classes) = n.attributes.get("class") else {
                continue;
            };
            for token in classes.split_ascii_whitespace() {
                entries += 1;
                if entries > 16_384 || token.len() > 1024 {
                    return None;
                }
                let key = fold_ascii(token);
                if let Some(list) = index.classes.get_mut(key.as_ref()) {
                    if list.last() != Some(&id) {
                        list.push(id);
                    }
                } else {
                    if index.classes.len() >= 1024 {
                        return None;
                    }
                    remaining = remaining.checked_sub(key.len())?;
                    index
                        .classes
                        .insert(key.into_owned().into_boxed_str(), vec![id]);
                }
            }
        }
        Some(index)
    }

    fn query(&self, document: &Document, groups: &[Vec<Part>]) -> Result<Vec<NodeId>> {
        let context = SelectorContext::default();
        let mut work = 0;
        let mut result = Vec::new();
        let mut selected = if groups.len() > 1 {
            vec![false; document.len()]
        } else {
            Vec::new()
        };
        for group in groups {
            let mut matcher =
                Matcher::new(document, None, None, &context, &mut work, QUERY_WORK_LIMIT);
            matcher.dom_classes = Some(self);
            matcher.visit_matches(group, Some(&self.elements), |id| {
                if selected.is_empty() {
                    result.push(id);
                } else {
                    selected[id] = true;
                }
            })?;
        }
        if !selected.is_empty() {
            result.extend(self.elements.iter().copied().filter(|&id| selected[id]));
        }
        Ok(result)
    }
}

// Shared by the rules in one stylesheet scope. Final matching still checks
// exact case, namespace and document mode.
#[derive(Default)]
struct CandidateList {
    ids: Vec<NodeId>,
    mixed_case: bool,
}

#[derive(Default)]
pub(crate) struct CandidateIndex<'a> {
    elements: Vec<NodeId>,
    tags: HashMap<Cow<'a, str>, CandidateList>,
    ids: HashMap<Cow<'a, str>, CandidateList>,
    classes: Option<HashMap<Cow<'a, str>, CandidateList>>,
}

impl<'a> CandidateIndex<'a> {
    pub fn new(document: &'a Document, candidates: &[NodeId], work: &mut usize) -> Result<Self> {
        const MAX_CLASS_ENTRIES: usize = 32_768;
        let mut index = Self {
            classes: Some(HashMap::new()),
            ..Default::default()
        };
        let mut class_entries = 0;
        *work += candidates.len();
        for &id in candidates {
            let Kind::Element(tag) = &document.node(id)?.kind else {
                continue;
            };
            index.elements.push(id);
            insert_candidate(&mut index.tags, tag, id);
            if let Some(value) = document.attr_ns(id, "", "id")? {
                insert_candidate(&mut index.ids, value, id);
            }
            if let Some(classes) = index.classes.as_mut()
                && let Some(value) = document.attr_ns(id, "", "class")?
            {
                for class in value.split_ascii_whitespace() {
                    if class_entries == MAX_CLASS_ENTRIES {
                        index.classes = None;
                        break;
                    }
                    class_entries += 1;
                    insert_candidate(classes, class, id);
                }
            }
        }
        *work += class_entries;
        if *work > STYLE_WORK_LIMIT {
            return Err("selector work limit exceeded".into());
        }
        Ok(index)
    }

    // A single lowercase selector names an exact bucket when every
    // recorded spelling is lowercase. Mixed buckets still filter per node.
    fn exact(&self, tests: &[Test]) -> Option<&[NodeId]> {
        let list = match tests {
            [Test::Tag { normal, html }] if normal == html => self.tags.get(normal.as_str())?,
            [Test::Id(value)] => self.ids.get(value.as_str())?,
            [Test::Class(value)] => self.classes.as_ref()?.get(value.as_str())?,
            _ => return None,
        };
        (!list.mixed_case).then_some(list.ids.as_slice())
    }

    fn narrow(&self, tests: &[Test]) -> &[NodeId] {
        let mut candidates = self.elements.as_slice();
        for test in tests {
            let keyed = match test {
                Test::Tag { html, .. } => self.tags.get(html.as_str()),
                Test::Id(value) => self.ids.get(fold_ascii(value).as_ref()),
                Test::Class(value) => {
                    let Some(classes) = &self.classes else {
                        continue;
                    };
                    classes.get(fold_ascii(value).as_ref())
                }
                _ => continue,
            }
            .map_or(&[][..], |list| list.ids.as_slice());
            if keyed.len() < candidates.len() {
                candidates = keyed;
            }
        }
        candidates
    }
}

fn fold_ascii(value: &str) -> Cow<'_, str> {
    if value.bytes().any(|byte| byte.is_ascii_uppercase()) {
        Cow::Owned(value.to_ascii_lowercase())
    } else {
        Cow::Borrowed(value)
    }
}

fn insert_candidate<'a>(
    index: &mut HashMap<Cow<'a, str>, CandidateList>,
    value: &'a str,
    id: NodeId,
) {
    let folded = fold_ascii(value);
    let mixed_case = matches!(folded, Cow::Owned(_));
    let list = index.entry(folded).or_default();
    list.mixed_case |= mixed_case;
    let nodes = &mut list.ids;
    if nodes.last() != Some(&id) {
        nodes.push(id);
    }
}

const BITS_PER_WORD: usize = u64::BITS as usize;

struct NodeSet(Vec<u64>);

impl NodeSet {
    fn contains(&self, id: NodeId) -> bool {
        self.0[id / BITS_PER_WORD] & (1 << (id % BITS_PER_WORD)) != 0
    }

    fn insert(&mut self, id: NodeId) {
        self.0[id / BITS_PER_WORD] |= 1 << (id % BITS_PER_WORD);
    }

    fn clear(&mut self) {
        self.0.fill(0);
    }
}

struct RelationshipMatches {
    known: NodeSet,
    matched: NodeSet,
    path: Vec<NodeId>,
}

struct SiblingIndex {
    indexed: Vec<bool>,
    previous: Vec<u16>,
    has_next: Vec<bool>,
}

struct Matcher<'a> {
    document: &'a Document,
    host: Option<(NodeId, NodeId)>,
    index: Option<&'a CandidateIndex<'a>>,
    dom_classes: Option<&'a QueryClasses>,
    context: &'a SelectorContext,
    work: &'a mut usize,
    limit: usize,
    // Keys are identities of immutable, nonempty branches of this selector.
    branches: BTreeMap<*const Part, NodeSet>,
    siblings: Option<SiblingIndex>,
    filtered_positions: FilteredPositions,
}

impl<'a> Matcher<'a> {
    fn new(
        document: &'a Document,
        host: Option<(NodeId, NodeId)>,
        index: Option<&'a CandidateIndex<'a>>,
        context: &'a SelectorContext,
        work: &'a mut usize,
        limit: usize,
    ) -> Self {
        Self {
            document,
            host,
            index,
            dom_classes: None,
            context,
            work,
            limit,
            branches: BTreeMap::new(),
            siblings: None,
            filtered_positions: BTreeMap::new(),
        }
    }

    fn charge(&mut self, cost: usize) -> Result<()> {
        *self.work += cost;
        if *self.work > self.limit {
            return Err("selector work limit exceeded".into());
        }
        Ok(())
    }

    fn node_sets<const COUNT: usize>(&mut self) -> Result<[NodeSet; COUNT]> {
        let nodes = self.document.len();
        let words = nodes.div_ceil(BITS_PER_WORD);
        // Preserve the query work allowance. Stylesheet preparation accounts
        // for the words initialized, in addition to matching and traversal.
        self.charge(if self.index.is_some() {
            words * COUNT
        } else {
            nodes
        })?;
        Ok(std::array::from_fn(|_| NodeSet(vec![0; words])))
    }

    fn visit_matches(
        &mut self,
        parts: &[Part],
        subjects: Option<&[NodeId]>,
        visit: impl FnMut(NodeId),
    ) -> Result<()> {
        let (last, prefix) = parts.split_last().ok_or("empty parsed selector")?;
        // A keyed compound with no possible element or shadow host makes the
        // entire chain impossible, regardless of its combinators.
        if let Some(index) = self.index.filter(|_| !prefix.is_empty()) {
            for part in parts.iter().rev() {
                if part.allows_host && self.host.is_some() {
                    continue;
                }
                self.charge(part.tests.len().max(1))?;
                if part.requires_host || index.narrow(&part.tests).is_empty() {
                    return Ok(());
                }
            }
        }
        let mut previous = None;
        for part in prefix {
            let [mut current] = self.node_sets()?;
            let mut any = false;
            self.visit_part(part, previous.as_ref(), None, |id| {
                current.insert(id);
                any = true;
            })?;
            if !any {
                return Ok(());
            }
            previous = Some(current);
        }
        self.visit_part(last, previous.as_ref(), subjects, visit)
    }

    fn visit_part(
        &mut self,
        part: &Part,
        previous: Option<&NodeSet>,
        subjects: Option<&[NodeId]>,
        mut visit: impl FnMut(NodeId),
    ) -> Result<()> {
        let mut relationships = None;
        if !part.requires_host {
            if subjects.is_none()
                && !part.allows_host
                && let Some(ids) = self.index.and_then(|index| index.exact(&part.tests))
            {
                self.charge(ids.len())?;
                if let Some(previous) = previous {
                    for &id in ids {
                        if self.matches_relationship(id, part, previous, &mut relationships)? {
                            visit(id);
                        }
                    }
                } else {
                    ids.iter().copied().for_each(visit);
                }
                return Ok(());
            }
            let candidates = if let (Some(index), [Test::Class(name)]) =
                (self.dom_classes, part.tests.as_slice())
            {
                let ids = index
                    .classes
                    .get(fold_ascii(name).as_ref())
                    .map_or(&[][..], Vec::as_slice);
                // Prefix traversal includes the Document. Charge the same
                // tests as a complete scan, even when a key is absent.
                self.charge(index.descendants + usize::from(subjects.is_none()) - ids.len())?;
                ids
            } else {
                subjects.unwrap_or_else(|| self.candidates(&part.tests))
            };
            for &id in candidates {
                if self.matches_part(id, part, previous, &mut relationships, false)? {
                    visit(id);
                }
            }
        }
        if let Some((host, _)) = self.host
            && part.allows_host
            && self.matches_part(host, part, previous, &mut relationships, true)?
        {
            visit(host);
        }
        Ok(())
    }

    fn candidates(&self, tests: &[Test]) -> &'a [NodeId] {
        if tests.iter().any(|test| matches!(test, Test::Scope)) {
            // A direct scope test identifies at most one candidate. In
            // particular, :scope > child does not need to visit the whole tree.
            return if self.host.is_none() {
                self.context.reference.as_slice()
            } else {
                &[]
            };
        }
        if let Some(index) = self.index {
            return index.narrow(tests);
        }
        self.context.candidates.get_or_init(|| {
            let member = self.context.tree_member.expect("DOM selector tree member");
            self.document.tree_order(self.document.tree_root(member))
        })
    }

    fn matches_part(
        &mut self,
        id: NodeId,
        part: &Part,
        previous: Option<&NodeSet>,
        relationships: &mut Option<RelationshipMatches>,
        featureless: bool,
    ) -> Result<bool> {
        if !self.matches_tests(id, &part.tests, featureless)? {
            return Ok(false);
        }
        let Some(previous) = previous else {
            return Ok(true);
        };
        self.matches_relationship(id, part, previous, relationships)
    }
    fn matches_relationship(
        &mut self,
        id: NodeId,
        part: &Part,
        previous: &NodeSet,
        relationships: &mut Option<RelationshipMatches>,
    ) -> Result<bool> {
        match part.combinator {
            Combinator::Child | Combinator::Adjacent => {
                self.charge(1)?;
                Ok(self
                    .related(id, part.combinator)?
                    .is_some_and(|related| previous.contains(related)))
            }
            Combinator::Descendant | Combinator::Subsequent => {
                let relationships = match relationships {
                    Some(relationships) => relationships,
                    None => {
                        let [known, matched] = self.node_sets()?;
                        relationships.insert(RelationshipMatches {
                            known,
                            matched,
                            path: Vec::new(),
                        })
                    }
                };
                let mut cursor = id;
                let matched = loop {
                    if relationships.known.contains(cursor) {
                        break relationships.matched.contains(cursor);
                    }
                    relationships.path.push(cursor);
                    self.charge(1)?;
                    let Some(related) = self.related(cursor, part.combinator)? else {
                        break false;
                    };
                    if previous.contains(related) {
                        break true;
                    }
                    cursor = related;
                };
                for visited in relationships.path.drain(..) {
                    relationships.known.insert(visited);
                    if matched {
                        relationships.matched.insert(visited);
                    }
                }
                Ok(matched)
            }
        }
    }

    fn matches_tests(&mut self, id: NodeId, tests: &[Test], featureless: bool) -> Result<bool> {
        self.charge(tests.len().max(1))?;
        let node = self.document.node(id)?;
        let Kind::Element(tag) = &node.kind else {
            return Ok(false);
        };
        for test in tests {
            let found = match test {
                Test::Logical(logic, groups) => {
                    let mut any = false;
                    for parts in groups {
                        self.charge(1)?;
                        if featureless && !parts.last().unwrap().allows_host {
                            continue;
                        }
                        if self.matches_branch(id, parts, featureless)? {
                            any = true;
                            break;
                        }
                    }
                    any != (*logic == Logic::Not)
                }
                Test::Has(groups) => self.matches_relative(id, groups)?,
                Test::Host(argument) => {
                    featureless
                        && match argument {
                            Some(tests) => self.matches_tests(id, tests, false)?,
                            None => true,
                        }
                }
                Test::Pseudo(p) => match p.as_str() {
                    "focus" => {
                        self.context.focused == Some(id) || self.context.document_target == Some(id)
                    }
                    "focus-within" => self.context.focus_within.contains(&id),
                    "root" => node.parent.is_some_and(|parent| {
                        matches!(self.document.nodes[parent].kind, Kind::Document)
                    }),
                    "empty" => {
                        let mut empty = true;
                        for &child in &node.children {
                            self.charge(1)?;
                            empty = match &self.document.node(child)?.kind {
                                Kind::Comment(_) | Kind::ProcessingInstruction(_) => true,
                                Kind::Text(value) => value.is_empty(),
                                _ => false,
                            };
                            if !empty {
                                break;
                            }
                        }
                        empty
                    }
                    "first-child" | "last-child" | "only-child" => {
                        if let Some(parent) = node.parent {
                            let siblings = self.index_siblings(parent)?;
                            let first = siblings.previous[id] == 0;
                            let last = !siblings.has_next[id];
                            match p.as_str() {
                                "first-child" => first,
                                "last-child" => last,
                                _ => first && last,
                            }
                        } else {
                            true
                        }
                    }
                    _ => false,
                },
                Test::Scope => self.host.is_none() && self.context.reference == Some(id),
                Test::Position(test) => self.matches_position(id, test)?,
                Test::Form(selector) => {
                    let context = self.context;
                    let document = self.document;
                    context
                        .form
                        .borrow_mut()
                        .matches(document, id, *selector, |cost| self.charge(cost))?
                }
                Test::Tag { normal, html } => {
                    tag == if node.namespace == crate::Namespace::Html {
                        html
                    } else {
                        normal
                    }
                }
                Test::Id(value) => self.document.attr_ns(id, "", "id")?.is_some_and(|actual| {
                    actual == value
                        || (actual.eq_ignore_ascii_case(value)
                            && self.document.mode_for(id) == crate::Mode::Quirks)
                }),
                Test::Class(value) => {
                    self.document
                        .attr_ns(id, "", "class")?
                        .is_some_and(|classes| {
                            classes.split_ascii_whitespace().any(|class| {
                                class == value
                                    || (class.eq_ignore_ascii_case(value)
                                        && self.document.mode_for(id) == crate::Mode::Quirks)
                            })
                        })
                }
                Test::Attr(test) => test.matches(node, |cost| self.charge(cost))?,
            };
            if !found {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn matches_branch(&mut self, id: NodeId, parts: &[Part], featureless: bool) -> Result<bool> {
        if parts.len() == 1 {
            return self.matches_tests(id, &parts[0].tests, featureless);
        }
        let key = parts.as_ptr();
        if !self.branches.contains_key(&key) {
            let [mut matches] = self.node_sets()?;
            self.visit_matches(parts, None, |id| matches.insert(id))?;
            self.branches.insert(key, matches);
        }
        Ok(self.branches[&key].contains(id))
    }

    fn matches_relative(&mut self, id: NodeId, groups: &[Vec<Part>]) -> Result<bool> {
        for parts in groups {
            self.charge(1)?;
            let key = parts.as_ptr();
            if !self.branches.contains_key(&key) {
                let anchors = self.relative_anchors(parts)?;
                self.branches.insert(key, anchors);
            }
            if self.branches[&key].contains(id) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn relative_anchors(&mut self, parts: &[Part]) -> Result<NodeSet> {
        let [mut eligible, mut projected] = self.node_sets()?;
        let mut rightmost = true;
        // Project witnesses toward the anchor. Each step uses the previous
        // projection to keep the two ends of every relationship on one path.
        for part in parts.iter().rev() {
            let candidates = self.candidates(&part.tests);
            let mut any = false;
            let transitive = matches!(
                part.combinator,
                Combinator::Descendant | Combinator::Subsequent
            );
            for &candidate in candidates {
                self.charge(1)?;
                if (!rightmost && !eligible.contains(candidate))
                    || !self.matches_tests(candidate, &part.tests, false)?
                {
                    continue;
                }
                let mut cursor = candidate;
                loop {
                    self.charge(1)?;
                    let Some(previous) = self.related(cursor, part.combinator)? else {
                        break;
                    };
                    if projected.contains(previous) {
                        break;
                    }
                    projected.insert(previous);
                    any = true;
                    if !transitive {
                        break;
                    }
                    cursor = previous;
                }
            }
            if !any {
                return Ok(projected);
            }
            self.charge(projected.0.len())?;
            std::mem::swap(&mut eligible, &mut projected);
            projected.clear();
            rightmost = false;
        }
        Ok(eligible)
    }

    fn related(&mut self, id: NodeId, combinator: Combinator) -> Result<Option<NodeId>> {
        let parent = self.document.node(id)?.parent;
        if matches!(combinator, Combinator::Child | Combinator::Descendant) {
            return Ok(match self.host {
                Some((host, _)) if id == host => None,
                Some((host, root)) if parent == Some(root) => Some(host),
                _ => parent,
            });
        }
        match parent {
            Some(parent) if self.host.is_none_or(|(host, _)| host != id) => {
                Ok(usize::from(self.index_siblings(parent)?.previous[id]).checked_sub(1))
            }
            _ => Ok(None),
        }
    }

    fn index_siblings(&mut self, parent: NodeId) -> Result<&SiblingIndex> {
        let nodes = self.document.len();
        if self.siblings.is_none() {
            self.charge(nodes)?;
            self.siblings = Some(SiblingIndex {
                indexed: vec![false; nodes],
                previous: vec![0; nodes],
                has_next: vec![false; nodes],
            });
        }
        if !self.siblings.as_ref().unwrap().indexed[parent] {
            let children = &self.document.node(parent)?.children;
            self.charge(children.len())?;
            let siblings = self.siblings.as_mut().unwrap();
            let mut previous: Option<usize> = None;
            for &child in children {
                if matches!(self.document.node(child)?.kind, Kind::Element(_)) {
                    if let Some(id) = previous {
                        const {
                            assert!(crate::MAX_NODES <= u16::MAX as usize);
                        }
                        siblings.previous[child] = (id + 1) as u16;
                        siblings.has_next[id] = true;
                    }
                    previous = Some(child);
                }
            }
            siblings.indexed[parent] = true;
        }
        Ok(self.siblings.as_ref().unwrap())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum GeneratedPseudo {
    Before,
    After,
}

impl GeneratedPseudo {
    pub const ALL: [Self; 2] = [Self::Before, Self::After];

    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            ":before" | "::before" => Some(Self::Before),
            ":after" | "::after" => Some(Self::After),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum PseudoElement {
    Generated(GeneratedPseudo),
    Other,
}

pub(crate) type Specificity = (u16, u16, u16);
pub(crate) struct CssSelector {
    parts: Vec<Part>,
    pub specificity: Specificity,
    pub pseudo: Option<GeneratedPseudo>,
}
pub(crate) fn css_selectors(source: &str) -> Result<Vec<CssSelector>> {
    if source.len() > BYTE_LIMIT {
        return Err("selector byte limit exceeded".into());
    }
    let mut selectors = Vec::new();
    let tokens = tokenize(source)?;
    for group in split_groups(&tokens, false)? {
        let parts = parse(group)?;
        let pseudo = match parts.last().and_then(|part| part.pseudo_element) {
            Some(PseudoElement::Generated(pseudo)) => Some(pseudo),
            Some(PseudoElement::Other) => continue,
            None => None,
        };
        let specificity = add_specificity(
            parts_specificity(&parts),
            (0, 0, u16::from(pseudo.is_some())),
        );
        selectors.push(CssSelector {
            parts,
            specificity,
            pseudo,
        });
    }
    Ok(selectors)
}
impl CssSelector {
    // Allocations owned by an immutable selector retained across DOM revisions.
    pub(crate) fn heap_bytes(&self) -> usize {
        fn groups(items: &Vec<Vec<Part>>) -> usize {
            items.capacity() * size_of::<Vec<Part>>() + items.iter().map(parts).sum::<usize>()
        }
        fn parts(items: &Vec<Part>) -> usize {
            items.capacity() * size_of::<Part>()
                + items.iter().map(|part| tests(&part.tests)).sum::<usize>()
        }
        fn tests(items: &Vec<Test>) -> usize {
            items.capacity() * size_of::<Test>()
                + items
                    .iter()
                    .map(|test| match test {
                        Test::Pseudo(s) | Test::Id(s) | Test::Class(s) => s.capacity(),
                        Test::Tag { normal, html } => normal.capacity() + html.capacity(),
                        Test::Attr(attr) => attr.heap_bytes(),
                        Test::Position(p) => size_of::<PositionSelector>() + groups(&p.filter),
                        Test::Logical(_, list) | Test::Has(list) => groups(list),
                        Test::Host(Some(inner)) => tests(inner),
                        Test::Scope | Test::Form(_) | Test::Host(None) => 0,
                    })
                    .sum::<usize>()
        }
        parts(&self.parts)
    }

    pub fn matches(
        &self,
        document: &Document,
        host: Option<(NodeId, NodeId)>,
        index: &CandidateIndex<'_>,
        context: &SelectorContext,
        work: &mut usize,
    ) -> Result<Vec<NodeId>> {
        let mut matched = Vec::new();
        Matcher::new(document, host, Some(index), context, work, STYLE_WORK_LIMIT).visit_matches(
            &self.parts,
            None,
            |id| matched.push(id),
        )?;
        Ok(matched)
    }
}
#[derive(Default)]
struct SelectorBlocks {
    closers: [char; 8],
    depth: usize,
}

impl SelectorBlocks {
    fn at_boundary(&self) -> bool {
        self.depth == 0
    }

    fn scan(&mut self, kind: &TokenKind) -> Result<()> {
        if let Some(closer) = match kind {
            TokenKind::Open('(') | TokenKind::Function(_) => Some(')'),
            TokenKind::Open('[') => Some(']'),
            TokenKind::Open('{') => Some('}'),
            _ => None,
        } {
            *self
                .closers
                .get_mut(self.depth)
                .ok_or("selector block depth limit exceeded")? = closer;
            self.depth += 1;
        } else if self.depth > 0 && *kind == TokenKind::Close(self.closers[self.depth - 1]) {
            self.depth -= 1;
        }
        Ok(())
    }
}

fn split_groups(tokens: &[Token], forgiving: bool) -> Result<Vec<&[Token]>> {
    let mut groups = Vec::new();
    let mut start = 0;
    let mut blocks = SelectorBlocks::default();
    for (index, token) in tokens.iter().enumerate() {
        if token.kind == TokenKind::Comma && blocks.at_boundary() {
            if groups.len() == 15 {
                return Err("selector group limit exceeded".into());
            }
            groups.push(&tokens[start..index]);
            start = index + 1;
        } else {
            blocks.scan(&token.kind)?;
        }
    }
    if !blocks.at_boundary() {
        return Err("unclosed selector".into());
    }
    groups.push(&tokens[start..]);
    if !forgiving && groups.iter().any(|group| group.iter().all(is_space)) {
        return Err("empty selector group".into());
    }
    Ok(groups)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ParseContext {
    Selector,
    Relative,
    InsideHas,
}

fn is_space(token: &Token) -> bool {
    token.kind == TokenKind::Space
}

fn parse(tokens: &[Token]) -> Result<Vec<Part>> {
    parse_in(tokens, ParseContext::Selector)
}

fn parse_in(tokens: &[Token], context: ParseContext) -> Result<Vec<Part>> {
    let mut at = 0;
    let mut parts = Vec::new();
    let mut pending = None;
    while at < tokens.len() {
        while tokens.get(at).is_some_and(is_space) {
            at += 1;
        }
        let Some(token) = tokens.get(at) else {
            break;
        };
        if let Some(combinator) = Combinator::parse(&token.kind) {
            if (parts.is_empty() && context != ParseContext::Relative) || pending.is_some() {
                return Err("invalid selector combinator".into());
            }
            pending = Some(combinator);
            at += 1;
            continue;
        }
        let start = at;
        let mut tests = Vec::new();
        let mut pseudo_element = None;
        let universal = token.kind == TokenKind::Delim('*');
        if universal {
            at += 1;
        } else if let TokenKind::Ident(value) = &token.kind {
            at += 1;
            tests.push(Test::Tag {
                normal: value.clone(),
                html: value.to_ascii_lowercase(),
            });
        }
        while let Some(token) = tokens.get(at) {
            if is_space(token) || Combinator::parse(&token.kind).is_some() {
                break;
            }
            match &token.kind {
                TokenKind::Colon => {
                    at += 1;
                    let explicit_pseudo_element = tokens
                        .get(at)
                        .is_some_and(|token| token.kind == TokenKind::Colon);
                    if explicit_pseudo_element {
                        at += 1;
                    }
                    let (value, function) = match tokens.get(at).map(|token| &token.kind) {
                        Some(TokenKind::Ident(value)) => (value.to_ascii_lowercase(), false),
                        Some(TokenKind::Function(value)) => (value.to_ascii_lowercase(), true),
                        _ => return Err("selector pseudo-class name expected".into()),
                    };
                    if !function {
                        at += 1;
                    }
                    let legacy = matches!(
                        value.as_str(),
                        "before" | "after" | "first-line" | "first-letter"
                    );
                    if legacy || explicit_pseudo_element {
                        if !legacy
                            && !matches!(
                                value.as_str(),
                                "marker"
                                    | "placeholder"
                                    | "selection"
                                    | "file-selector-button"
                                    | "backdrop"
                            )
                        {
                            return Err("unsupported pseudo-element selector".into());
                        }
                        if function || !tokens[at..].iter().all(is_space) {
                            return Err("unsupported selector after pseudo-element".into());
                        }
                        pseudo_element = Some(match value.as_str() {
                            "before" => PseudoElement::Generated(GeneratedPseudo::Before),
                            "after" => PseudoElement::Generated(GeneratedPseudo::After),
                            _ => PseudoElement::Other,
                        });
                        break;
                    }
                    tests.push(match value.as_str() {
                        "is" | "where" | "not" if function => {
                            let logic = match value.as_str() {
                                "is" => Logic::Is,
                                "where" => Logic::Where,
                                _ => Logic::Not,
                            };
                            let inner = block_content(tokens, &mut at)?;
                            let forgiving = logic != Logic::Not;
                            let branch_context = if context == ParseContext::Selector {
                                context
                            } else {
                                ParseContext::InsideHas
                            };
                            let mut groups = Vec::new();
                            for branch in split_groups(inner, forgiving)? {
                                match parse_in(branch, branch_context)
                                    .and_then(without_pseudo_elements)
                                {
                                    Ok(parts) => groups.push(parts),
                                    Err(_) if forgiving => {}
                                    Err(error) => return Err(error),
                                }
                            }
                            Test::Logical(logic, groups)
                        }
                        "has" if function && context == ParseContext::Selector => {
                            let inner = block_content(tokens, &mut at)?;
                            let groups = split_groups(inner, false)?
                                .into_iter()
                                .map(|branch| {
                                    parse_in(branch, ParseContext::Relative)
                                        .and_then(without_pseudo_elements)
                                })
                                .collect::<Result<_>>()?;
                            Test::Has(groups)
                        }
                        "host" if function => {
                            let inner = block_content(tokens, &mut at)?;
                            Test::Host(Some(compound_argument(inner, context)?))
                        }
                        "host" => Test::Host(None),
                        "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type"
                            if function =>
                        {
                            let inner = block_content(tokens, &mut at)?;
                            Test::Position(Box::new(PositionSelector::parse(
                                &value, inner, context,
                            )?))
                        }
                        "first-of-type" | "last-of-type" | "only-of-type" if !function => {
                            Test::Position(Box::new(PositionSelector::edge_of_type(&value)))
                        }
                        "scope" if !function => Test::Scope,
                        "root" | "empty" | "first-child" | "last-child" | "only-child"
                        | "focus" | "focus-within"
                            if !function =>
                        {
                            Test::Pseudo(value)
                        }
                        _ => Test::Form(
                            FormSelector::parse(&value)
                                .filter(|_| !function)
                                .ok_or("selector pseudo-class not supported yet")?,
                        ),
                    });
                }
                TokenKind::Hash(value, true) => {
                    at += 1;
                    tests.push(Test::Id(value.clone()));
                }
                TokenKind::Delim('.') => {
                    at += 1;
                    let Some(TokenKind::Ident(value)) = tokens.get(at).map(|token| &token.kind)
                    else {
                        return Err("invalid class selector".into());
                    };
                    at += 1;
                    tests.push(Test::Class(value.clone()));
                }
                TokenKind::Open('[') => tests.push(Test::Attr(AttributeTest::parse(
                    block_content(tokens, &mut at)?,
                )?)),
                _ => return Err("selector syntax not supported yet".into()),
            }
        }
        if at == start {
            return Err("invalid selector compound".into());
        }
        let allows_host = !universal
            && tests.iter().any(|test| !matches!(test, Test::Has(_)))
            && tests.iter().all(|test| match test {
                Test::Host(_) | Test::Has(_) => true,
                Test::Logical(_, groups) => {
                    groups.iter().any(|parts| parts.last().unwrap().allows_host)
                }
                _ => false,
            });
        let requires_host = tests.iter().any(|test| matches!(test, Test::Host(_)));
        parts.push(Part {
            tests,
            combinator: pending.take().unwrap_or(Combinator::Descendant),
            allows_host,
            requires_host,
            pseudo_element,
        });
        if parts.len() > 32 {
            return Err("selector depth limit exceeded".into());
        }
    }
    if parts.is_empty() || pending.is_some() {
        return Err("invalid selector".into());
    }
    Ok(parts)
}
#[derive(Default)]
pub(crate) struct SelectorContext {
    tree_member: Option<NodeId>,
    reference: Option<NodeId>,
    candidates: OnceCell<Vec<NodeId>>,
    focused: Option<NodeId>,
    document_target: Option<NodeId>,
    focus_within: std::collections::BTreeSet<NodeId>,
    form: RefCell<FormSelectorCache>,
    positions: RefCell<SiblingPositions>,
}
impl SelectorContext {
    pub fn new(doc: &Document, flat: &crate::FlatTree) -> Self {
        let node = doc.focused();
        let mut cursor = node;
        let mut within = std::collections::BTreeSet::new();
        while let Some(id) = cursor {
            if !within.insert(id) {
                break;
            }
            cursor = flat.parent(doc, id).ok().flatten();
        }
        Self {
            focused: node,
            document_target: node.map(|id| doc.document_target(id)),
            focus_within: within,
            reference: document_element(doc, 0),
            ..Self::default()
        }
    }
}

fn document_element(doc: &Document, root: NodeId) -> Option<NodeId> {
    doc.nodes[root]
        .children
        .iter()
        .copied()
        .find(|&child| matches!(doc.nodes[child].kind, Kind::Element(_)))
}

fn parts_specificity(parts: &[Part]) -> Specificity {
    parts.iter().fold(Specificity::default(), |total, part| {
        add_specificity(total, specificity(&part.tests))
    })
}

fn specificity(tests: &[Test]) -> Specificity {
    tests.iter().fold((0, 0, 0), |total, test| {
        let value = match test {
            Test::Id(_) => (1, 0, 0),
            Test::Tag { .. } => (0, 0, 1),
            Test::Logical(Logic::Where, _) => (0, 0, 0),
            Test::Logical(_, groups) | Test::Has(groups) => groups
                .iter()
                .map(|parts| parts_specificity(parts))
                .max()
                .unwrap_or_default(),
            Test::Host(Some(tests)) => add_specificity((0, 1, 0), specificity(tests)),
            Test::Position(test) => add_specificity(
                (0, 1, 0),
                test.filter
                    .iter()
                    .map(|parts| parts_specificity(parts))
                    .max()
                    .unwrap_or_default(),
            ),
            _ => (0, 1, 0),
        };
        add_specificity(total, value)
    })
}

fn add_specificity(a: Specificity, b: Specificity) -> Specificity {
    (a.0 + b.0, a.1 + b.1, a.2 + b.2)
}

fn without_pseudo_elements(parts: Vec<Part>) -> Result<Vec<Part>> {
    if parts
        .last()
        .is_some_and(|part| part.pseudo_element.is_some())
    {
        return Err("pseudo-element is not allowed in selector function".into());
    }
    Ok(parts)
}

fn compound_argument(tokens: &[Token], context: ParseContext) -> Result<Vec<Test>> {
    fn has_only_local_tests(tests: &[Test]) -> bool {
        tests.iter().all(|test| match test {
            Test::Host(_) | Test::Has(_) => false,
            Test::Logical(_, groups) => groups
                .iter()
                .all(|parts| parts.len() == 1 && has_only_local_tests(&parts[0].tests)),
            Test::Position(test) => test
                .filter
                .iter()
                .all(|parts| parts.len() == 1 && has_only_local_tests(&parts[0].tests)),
            _ => true,
        })
    }

    let context = if context == ParseContext::Relative {
        ParseContext::InsideHas
    } else {
        context
    };
    let mut parts = without_pseudo_elements(parse_in(tokens, context)?)?;
    if parts.len() != 1 || !has_only_local_tests(&parts[0].tests) {
        return Err("selector function requires a supported compound selector".into());
    }
    Ok(parts.pop().unwrap().tests)
}

fn block_content<'a>(tokens: &'a [Token], at: &mut usize) -> Result<&'a [Token]> {
    let start = *at + 1;
    let mut blocks = SelectorBlocks::default();
    blocks.scan(&tokens[*at].kind)?;
    for (index, token) in tokens.iter().enumerate().skip(start) {
        blocks.scan(&token.kind)?;
        if blocks.at_boundary() {
            *at = index + 1;
            return Ok(&tokens[start..index]);
        }
    }
    Err("unclosed selector block".into())
}

#[cfg(test)]
mod class_queries {
    use super::*;

    fn compare_scan(doc: &mut Document, source: &str) -> Result<Vec<NodeId>> {
        let indexed = doc.query(0, source);
        let saved = doc.query_classes.take();
        assert!(matches!(saved, Some(Some(_))));
        doc.query_classes.set(None).unwrap();
        let scanned = doc.query(0, source);
        doc.query_classes.take();
        doc.query_classes.set(saved.unwrap()).unwrap();
        assert_eq!(indexed, scanned, "{source}");
        indexed
    }

    #[test]
    fn class_queries_preserve_tree_order_across_edits_and_case_modes() -> Result<()> {
        for prefix in ["<!doctype html>", ""] {
            let mut doc = Document::parse(&format!(
                "{prefix}<main class='parent'><i class='A a A'></i> text <b class='b'></b><u class='A'></u></main>{}",
                "<br>".repeat(1024)
            ))?;
            let parent = doc.query(0, "main")?[0];
            let i = doc.query(0, "i")?[0];
            let b = doc.query(0, "b")?[0];
            let u = doc.query(0, "u")?[0];
            assert_eq!(
                compare_scan(&mut doc, ".a")?,
                if prefix.is_empty() {
                    vec![i, u]
                } else {
                    vec![i]
                }
            );
            assert_eq!(compare_scan(&mut doc, ".b,.A,.parent .a")?, vec![i, b, u]);
            assert_eq!(compare_scan(&mut doc, ".parent > .a + .b ~ .A")?, vec![u]);
            doc.insert_before(parent, u, Some(i))?;
            assert_eq!(compare_scan(&mut doc, ".A,.b")?, vec![u, i, b]);
            doc.remove_attr(u, "class")?;
            doc.set_attr_ns(u, "urn:test", "x:class", "A")?;
            assert_eq!(compare_scan(&mut doc, ".A")?, vec![i]);
            doc.set_attr(b, "class", "a a")?;
            assert_eq!(compare_scan(&mut doc, ".a")?, vec![i, b]);
            doc.remove(i)?;
            assert_eq!(compare_scan(&mut doc, ".a")?, vec![b]);
            doc.append(parent, i)?;
            assert_eq!(compare_scan(&mut doc, ".a")?, vec![b, i]);
        }
        Ok(())
    }

    #[test]
    fn class_queries_preserve_work_limits_and_fall_back_when_full() -> Result<()> {
        let mut doc = Document::parse(&format!(
            "<main class=x><b class=x></b></main>{}",
            "<i></i>".repeat(13000)
        ))?;
        let groups = |count| vec![".x>.x>.z"; count].join(",");
        assert!(compare_scan(&mut doc, &groups(15))?.is_empty());
        assert!(
            compare_scan(&mut doc, &groups(16))
                .unwrap_err()
                .contains("limit")
        );
        let id = doc.query(0, "i")?[0];
        doc.set_attr(id, "class", &format!("z {}", "a ".repeat(16384)))?;
        assert_eq!(doc.query(0, ".z")?, vec![id]);
        assert!(matches!(doc.query_classes.get(), Some(None)));
        doc.set_attr(id, "class", "y")?;
        assert_eq!(compare_scan(&mut doc, ".y")?, vec![id]);
        Ok(())
    }
}
