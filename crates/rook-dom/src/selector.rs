use crate::form::{FormSelector, FormSelectorCache};
use crate::{Document, Kind, NodeId, Result};
use rook_css::{FastHashMap, Kind as TokenKind, Token, check_execution_deadline, tokenize};
use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::time::Instant;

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

pub(crate) fn charge_style_match(work: &mut usize, cost: usize) -> Result<()> {
    *work += cost;
    if *work > STYLE_WORK_LIMIT {
        return Err("selector work limit exceeded".into());
    }
    Ok(())
}

pub fn query(document: &Document, root: NodeId, source: &str) -> Result<Vec<NodeId>> {
    query_parsed(document, root, &parse_dom_selectors(source)?)
}

fn is_simple_element_tests(tests: &[Test]) -> bool {
    !tests.is_empty()
        && tests.iter().all(|t| {
            matches!(
                t,
                Test::Tag { .. } | Test::Id(_) | Test::Class(_) | Test::Attr(_)
            )
        })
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
        && !part.requires_host
        && !part.allows_host
        && is_simple_element_tests(&part.tests)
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
        && document.hovered().is_none()
        && document.len() >= 1024
        && selectors
            .iter()
            .flatten()
            .all(|p| p.pseudo_element.is_none() && matches!(p.tests.as_slice(), [Test::Class(_)]))
    {
        // The regular matcher charges two class passes, two sets sized to
        // the document and one memoized ancestor pass per group. Let it
        // decide the result when that upper bound crosses its work limit.
        if document.query_classes.get().is_none()
            && 5 * document.len() * selectors.len() <= QUERY_WORK_LIMIT
            && let Some(query) = SharedDescendantClass::parse(selectors)
            && let Some(selected) = query.query(document)
        {
            return Ok(selected);
        }
        // One class on an otherwise cold document needs just one traversal.
        // Promote to the shared index when another class or a chain needs it.
        if document.query_classes.get().is_none()
            && let [group] = selectors
            && let [part] = group.as_slice()
            && let [Test::Class(class)] = part.tests.as_slice()
        {
            match document.first_class_query.get() {
                Some(candidates) if candidates.name.as_ref() == class => {
                    return candidates.query(document, part);
                }
                None => {
                    let candidates = FirstClassQuery::build(document, class)?;
                    let result = candidates.query(document, part)?;
                    let _ = document.first_class_query.set(candidates);
                    return Ok(result);
                }
                _ => {}
            }
        }
        if let Some(index) = document
            .query_classes
            .get_or_init(|| QueryClasses::build(document))
        {
            return index.query(document, selectors);
        }
    }
    if let [group] = selectors
        && let [part] = group.as_slice()
        && part.pseudo_element.is_none()
        && !part.requires_host
        && !part.allows_host
        && is_simple_element_tests(&part.tests)
    {
        let context = SelectorContext::default();
        let mut work = 0;
        let mut matcher = Matcher::new(document, None, None, &context, &mut work, QUERY_WORK_LIMIT);
        let mut selected = Vec::new();
        for id in document.descendant_ids(root) {
            if matcher.matches_tests(id, &part.tests, false)? {
                selected.push(id);
            }
        }
        return Ok(selected);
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

struct SharedDescendantClass<'a> {
    subject: &'a str,
    ancestors: HashSet<&'a str>,
    quirks_ancestors: HashSet<Cow<'a, str>>,
}

impl<'a> SharedDescendantClass<'a> {
    fn parse(groups: &'a [Vec<Part>]) -> Option<Self> {
        fn classes(parts: &[Part]) -> Option<(&str, &str)> {
            let [left, right] = parts else { return None };
            let ([Test::Class(ancestor)], [Test::Class(subject)]) =
                (left.tests.as_slice(), right.tests.as_slice())
            else {
                return None;
            };
            (matches!(right.combinator, Combinator::Descendant)
                && left.pseudo_element.is_none()
                && right.pseudo_element.is_none())
            .then_some((ancestor.as_str(), subject.as_str()))
        }

        if groups.len() < 2 {
            return None;
        }
        let (_, subject) = classes(&groups[0])?;
        let mut ancestors = HashSet::with_capacity(groups.len());
        for group in groups {
            let (ancestor, other) = classes(group)?;
            if subject != other {
                return None;
            }
            ancestors.insert(ancestor);
        }
        let quirks_ancestors = ancestors.iter().map(|class| fold_ascii(class)).collect();
        Some(Self {
            subject,
            ancestors,
            quirks_ancestors,
        })
    }

    fn query(&self, document: &Document) -> Option<Vec<NodeId>> {
        // The preorder traversal visits each parent before its children. A
        // strict ancestor's match satisfies the whole selector list for the
        // subject; matching the ancestor class on the subject itself does not.
        let mut in_branch = vec![false; document.len()];
        let mut selected = Vec::new();
        let mut tokens = 0;
        let main_quirks = document.mode_for(0) == crate::Mode::Quirks;
        for id in document.descendant_ids(0) {
            let node = &document.nodes[id];
            let inherited = node.parent.is_some_and(|parent| in_branch[parent]);
            in_branch[id] = inherited;
            let Kind::Element(_) = &node.kind else {
                continue;
            };
            let Some(value) = node.attributes.get("class") else {
                continue;
            };
            let quirks = if node.owner_document == 0 {
                main_quirks
            } else {
                document.mode_for(id) == crate::Mode::Quirks
            };
            for class in value.split_ascii_whitespace() {
                tokens += 1;
                if tokens > QUERY_WORK_LIMIT {
                    return None;
                }
                if inherited {
                    if class == self.subject || quirks && class.eq_ignore_ascii_case(self.subject) {
                        selected.push(id);
                        break;
                    }
                } else if self.ancestors.contains(class)
                    || quirks && self.quirks_ancestors.contains(fold_ascii(class).as_ref())
                {
                    in_branch[id] = true;
                    break;
                }
            }
        }
        Some(selected)
    }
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
    let mut context = if document.focused().is_some() || document.hovered().is_some() {
        SelectorContext::new(document, &crate::FlatTree::build(document)?, None)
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
        matcher.visit_matches(parts, Some(subjects), false, &mut visit)?;
    }
    Ok(())
}
/// Keep candidates for the first class and apply the current owner document's
/// quirks mode when matching, including after a native owner change.
#[derive(Debug)]
pub(super) struct FirstClassQuery {
    name: Box<str>,
    ids: Vec<NodeId>,
    descendants: usize,
}

impl FirstClassQuery {
    fn build(document: &Document, name: &str) -> Result<Self> {
        let mut ids = Vec::new();
        let mut descendants = 0;
        for id in document.descendant_ids(0) {
            descendants += 1;
            if matches!(document.nodes[id].kind, Kind::Element(_))
                && document.attr_ns(id, "", "class")?.is_some_and(|class| {
                    class
                        .split_ascii_whitespace()
                        .any(|value| value.eq_ignore_ascii_case(name))
                })
            {
                ids.push(id);
            }
        }
        Ok(Self {
            name: name.into(),
            ids,
            descendants,
        })
    }

    fn query(&self, document: &Document, part: &Part) -> Result<Vec<NodeId>> {
        let context = SelectorContext::default();
        let mut work = self.descendants - self.ids.len();
        let mut matcher = Matcher::new(document, None, None, &context, &mut work, QUERY_WORK_LIMIT);
        matcher.charge(0)?;
        let mut matches = Vec::new();
        for &id in &self.ids {
            if matcher.matches_tests(id, &part.tests, false)? {
                matches.push(id);
            }
        }
        Ok(matches)
    }
}

// Document queries can repeat class lookups across many selector groups.
// Retain only ordered element IDs and a bounded set of folded class keys.
// Tags, relative selectors and queries in other roots keep their normal path.
#[derive(Debug, Default)]
pub(super) struct QueryClasses {
    elements: Vec<NodeId>,
    classes: FastHashMap<Box<str>, Vec<NodeId>>,
    descendants: usize,
}

impl QueryClasses {
    fn build(doc: &Document) -> Option<Box<Self>> {
        let mut index = Box::<Self>::default();
        let mut remaining = 32 * 1024usize;
        let mut entries = 0;
        for id in doc.descendant_ids(0) {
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
            matcher.visit_matches(group, Some(&self.elements), false, |id| {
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
    tags: FastHashMap<Cow<'a, str>, CandidateList>,
    ids: FastHashMap<Cow<'a, str>, CandidateList>,
    classes: Option<FastHashMap<Cow<'a, str>, CandidateList>>,
    child_edges: OnceCell<ChildEdges>,
    descendant_sets: RefCell<FastHashMap<(u8, usize), NodeSet>>,
}

struct ChildEdges {
    first: Vec<(NodeId, NodeId)>,
    last: Vec<(NodeId, NodeId)>,
    sibling_work: usize,
}

impl<'a> CandidateIndex<'a> {
    pub fn new(
        document: &'a Document,
        candidates: &[NodeId],
        work: &mut usize,
        deadline: Option<Instant>,
    ) -> Result<Self> {
        const MAX_CLASS_ENTRIES: usize = 32_768;
        let mut index = Self {
            elements: Vec::with_capacity(candidates.len() / 2),
            tags: FastHashMap::with_capacity_and_hasher(64, Default::default()),
            ids: FastHashMap::with_capacity_and_hasher(64, Default::default()),
            classes: Some(FastHashMap::with_capacity_and_hasher(
                128,
                Default::default(),
            )),
            child_edges: OnceCell::new(),
            descendant_sets: RefCell::new(FastHashMap::default()),
        };
        let mut class_entries: usize = 0;
        *work += candidates.len();
        for (position, &id) in candidates.iter().enumerate() {
            if position.is_multiple_of(256) {
                check_execution_deadline(deadline)?;
            }
            let node = document.node(id)?;
            let Kind::Element(tag) = &node.kind else {
                continue;
            };
            index.elements.push(id);
            insert_candidate(&mut index.tags, tag, id);
            let mut id_attr: Option<&str> = None;
            let mut class_attr: Option<&str> = None;
            for attr in &node.attributes.entries {
                if attr.namespace == crate::Namespace::None {
                    if id_attr.is_none() && attr.local == "id" {
                        id_attr = Some(attr.value.as_str());
                    } else if class_attr.is_none() && attr.local == "class" {
                        class_attr = Some(attr.value.as_str());
                    }
                }
            }
            if let Some(value) = id_attr {
                insert_candidate(&mut index.ids, value, id);
            }
            if let Some(classes) = index.classes.as_mut()
                && let Some(value) = class_attr
            {
                for class in value.split_ascii_whitespace() {
                    if class_entries.is_multiple_of(256) {
                        check_execution_deadline(deadline)?;
                    }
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

    fn exact_key(&self, tests: &[Test]) -> Option<(u8, usize, &[NodeId])> {
        let (kind, list) = match tests {
            [Test::Tag { normal, html }] if normal == html => {
                (0u8, self.tags.get(normal.as_str())?)
            }
            [Test::Id(value)] => (1u8, self.ids.get(value.as_str())?),
            [Test::Class(value)] => (2u8, self.classes.as_ref()?.get(value.as_str())?),
            _ => return None,
        };
        if list.mixed_case {
            return None;
        }
        Some((kind, list.ids.as_ptr() as usize, list.ids.as_slice()))
    }

    fn ensure_descendants(
        &self,
        document: &Document,
        key: (u8, usize),
        ancestors: &[NodeId],
    ) -> bool {
        let mut cache = self.descendant_sets.borrow_mut();
        if cache.contains_key(&key) {
            return true;
        }
        if cache.len() >= 64 {
            return false;
        }
        let words = document.len().div_ceil(BITS_PER_WORD);
        let mut set = NodeSet(vec![0; words]);
        let mut stack = Vec::new();
        for &ancestor in ancestors {
            if set.contains(ancestor) {
                continue;
            }
            stack.extend(document.nodes[ancestor].children.iter().copied());
            while let Some(child) = stack.pop() {
                if !set.contains(child) {
                    set.insert(child);
                    stack.extend(document.nodes[child].children.iter().copied());
                }
            }
        }
        cache.insert(key, set);
        true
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

    fn child_edges(&self, document: &Document, deadline: Option<Instant>) -> Result<&ChildEdges> {
        if let Some(edges) = self.child_edges.get() {
            return Ok(edges);
        }
        let mut edges = ChildEdges {
            first: Vec::new(),
            last: Vec::new(),
            sibling_work: 0,
        };
        let mut last = vec![None; document.len()];
        for (position, &id) in self.elements.iter().enumerate() {
            if position.is_multiple_of(256) {
                check_execution_deadline(deadline)?;
            }
            if let Some(parent) = document.nodes[id].parent
                && last[parent].replace(id).is_none()
            {
                edges.first.push((parent, id));
                edges.sibling_work += document.nodes[parent].children.len();
            }
        }
        // Keep the same document order as the regular stylesheet matcher,
        // including when an edge child contains more matching edge children.
        for (position, &id) in self.elements.iter().enumerate() {
            if position.is_multiple_of(256) {
                check_execution_deadline(deadline)?;
            }
            if let Some(parent) = document.nodes[id].parent
                && last[parent] == Some(id)
            {
                edges.last.push((parent, id));
            }
        }
        Ok(self.child_edges.get_or_init(|| edges))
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
    index: &mut FastHashMap<Cow<'a, str>, CandidateList>,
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
    charged_siblings: Option<NodeSet>,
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
            charged_siblings: None,
            filtered_positions: BTreeMap::new(),
        }
    }

    fn charge(&mut self, cost: usize) -> Result<()> {
        let previous = *self.work;
        *self.work += cost;
        if previous / 256 != *self.work / 256 {
            check_execution_deadline(self.context.deadline)?;
        }
        if *self.work > self.limit {
            return Err("selector work limit exceeded".into());
        }
        Ok(())
    }

    fn take_node_set(&self, words: usize) -> NodeSet {
        let mut pool = self.context.node_set_pool.borrow_mut();
        if let Some(mut words_vec) = pool.pop() {
            words_vec.resize(words, 0);
            words_vec.fill(0);
            NodeSet(words_vec)
        } else {
            NodeSet(vec![0; words])
        }
    }

    fn return_node_set(&self, set: NodeSet) {
        let mut pool = self.context.node_set_pool.borrow_mut();
        if pool.len() < 16 {
            pool.push(set.0);
        }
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
        Ok(std::array::from_fn(|_| self.take_node_set(words)))
    }

    fn visit_matches(
        &mut self,
        parts: &[Part],
        subjects: Option<&[NodeId]>,
        allow_stylesheet_positions: bool,
        visit: impl FnMut(NodeId),
    ) -> Result<()> {
        let (last, prefix) = parts.split_last().ok_or("empty parsed selector")?;
        if allow_stylesheet_positions
            && let (Some(index), [Test::Pseudo(pseudo)]) = (self.index, last.tests.as_slice())
            && prefix.is_empty()
            && self.host.is_none()
            && subjects.is_none()
            && pseudo == "root"
        {
            self.charge(index.elements.len())?;
            if let Some(root) = document_element(self.document, 0) {
                let mut visit = visit;
                visit(root);
            }
            return Ok(());
        }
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
        // Fast path for 2-part descendant selectors with a simple exact prefix
        // (e.g. `.highlight .k`, `div.body p`, `dl dt`). Cache the strict
        // descendant bitset once per scope so repeated rules check in O(1).
        if let Some(index) = self.index
            && self.host.is_none()
            && subjects.is_none()
            && let [first] = prefix
            && !first.requires_host
            && !first.allows_host
            && first.pseudo_element.is_none()
            && !last.requires_host
            && !last.allows_host
            && matches!(last.combinator, Combinator::Descendant)
            && let Some((kind, ptr, prefix_ids)) = index.exact_key(&first.tests)
            && !prefix_ids.is_empty()
            && index.ensure_descendants(self.document, (kind, ptr), prefix_ids)
        {
            let mut visit = visit;
            if let Some(last_ids) = index.exact(&last.tests) {
                self.charge(prefix_ids.len() + last_ids.len())?;
                let cache = index.descendant_sets.borrow();
                let descendants = &cache[&(kind, ptr)];
                for &id in last_ids {
                    if descendants.contains(id) {
                        visit(id);
                    }
                }
                return Ok(());
            }
            let candidates = index.narrow(&last.tests);
            self.charge(prefix_ids.len() + candidates.len())?;
            let mut hits = Vec::new();
            {
                let cache = index.descendant_sets.borrow();
                let descendants = &cache[&(kind, ptr)];
                for &id in candidates {
                    if descendants.contains(id) {
                        hits.push(id);
                    }
                }
            }
            for id in hits {
                if self.matches_tests(id, &last.tests, false)? {
                    visit(id);
                }
            }
            return Ok(());
        }
        let mut previous = None;
        for part in prefix {
            let [mut current] = self.node_sets()?;
            let mut any = false;
            let result = self.visit_part(part, previous.as_ref(), None, |id| {
                current.insert(id);
                any = true;
            });
            if let Some(old) = previous.take() {
                self.return_node_set(old);
            }
            if let Err(err) = result {
                self.return_node_set(current);
                return Err(err);
            }
            if !any {
                self.return_node_set(current);
                return Ok(());
            }
            previous = Some(current);
        }
        if allow_stylesheet_positions
            && let (Some(index), Some(prev), Combinator::Child, [Test::Pseudo(pseudo)]) = (
                self.index,
                previous.as_ref(),
                last.combinator,
                last.tests.as_slice(),
            )
            && self.host.is_none()
            && subjects.is_none()
            && matches!(pseudo.as_str(), "first-child" | "last-child")
        {
            let edges = index.child_edges(self.document, self.context.deadline)?;
            let candidates = if pseudo == "first-child" {
                &edges.first
            } else {
                &edges.last
            };
            // The usual path checks every element, charges siblings once per
            // parent and checks the child relationship at each relevant edge.
            // Preserve those charges even when no new index work is needed.
            let mut work = index.elements.len() + candidates.len() + edges.sibling_work;
            if let Some(charged) = &self.charged_siblings {
                for (position, &(parent, _)) in candidates.iter().enumerate() {
                    if position.is_multiple_of(256) {
                        check_execution_deadline(self.context.deadline)?;
                    }
                    if charged.contains(parent) {
                        work -= self.document.nodes[parent].children.len();
                    }
                }
            } else if !candidates.is_empty() {
                work += self.document.len();
            }
            self.charge(work)?;
            let mut visit = visit;
            for (position, &(parent, id)) in candidates.iter().enumerate() {
                if position.is_multiple_of(256) {
                    check_execution_deadline(self.context.deadline)?;
                }
                if prev.contains(parent) {
                    visit(id);
                }
            }
            if let Some(old) = previous {
                self.return_node_set(old);
            }
            return Ok(());
        }
        let result = self.visit_part(last, previous.as_ref(), subjects, visit);
        if let Some(old) = previous {
            self.return_node_set(old);
        }
        result
    }

    fn visit_part(
        &mut self,
        part: &Part,
        previous: Option<&NodeSet>,
        subjects: Option<&[NodeId]>,
        mut visit: impl FnMut(NodeId),
    ) -> Result<()> {
        let mut relationships: Option<RelationshipMatches> = None;
        let result = (|| -> Result<()> {
            if !part.requires_host {
                if subjects.is_none()
                    && !part.allows_host
                    && let Some(ids) = self.index.and_then(|index| index.exact(&part.tests))
                {
                    self.charge(ids.len())?;
                    if let Some(previous) = previous {
                        let memoize = ids.len() > 8;
                        for &id in ids {
                            if self.matches_relationship(
                                id,
                                part,
                                previous,
                                &mut relationships,
                                memoize,
                            )? {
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
                let memoize = candidates.len() > 8;
                for &id in candidates {
                    if self.matches_part(id, part, previous, &mut relationships, false, memoize)? {
                        visit(id);
                    }
                }
            }
            if let Some((host, _)) = self.host
                && part.allows_host
                && self.matches_part(host, part, previous, &mut relationships, true, false)?
            {
                visit(host);
            }
            Ok(())
        })();
        if let Some(rel) = relationships {
            self.return_node_set(rel.known);
            self.return_node_set(rel.matched);
        }
        result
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
        memoize: bool,
    ) -> Result<bool> {
        if !self.matches_tests(id, &part.tests, featureless)? {
            return Ok(false);
        }
        let Some(previous) = previous else {
            return Ok(true);
        };
        self.matches_relationship(id, part, previous, relationships, memoize)
    }
    fn matches_relationship(
        &mut self,
        id: NodeId,
        part: &Part,
        previous: &NodeSet,
        relationships: &mut Option<RelationshipMatches>,
        memoize: bool,
    ) -> Result<bool> {
        match part.combinator {
            Combinator::Child | Combinator::Adjacent => {
                self.charge(1)?;
                Ok(self
                    .related(id, part.combinator)?
                    .is_some_and(|related| previous.contains(related)))
            }
            Combinator::Descendant | Combinator::Subsequent => {
                if !memoize && relationships.is_none() {
                    let mut cursor = id;
                    loop {
                        self.charge(1)?;
                        let Some(related) = self.related(cursor, part.combinator)? else {
                            return Ok(false);
                        };
                        if previous.contains(related) {
                            return Ok(true);
                        }
                        cursor = related;
                    }
                }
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
                    "hover" => self.context.hover_chain.contains(&id),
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
                            let (previous, has_next) = self.element_siblings(parent, id)?;
                            let first = previous.is_none();
                            let last = !has_next;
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
                Test::Id(value) => node
                    .attributes
                    .entries
                    .iter()
                    .find(|a| a.namespace == crate::Namespace::None && a.local == "id")
                    .is_some_and(|actual| {
                        actual.value == *value
                            || (actual.value.eq_ignore_ascii_case(value)
                                && self.document.mode_for(id) == crate::Mode::Quirks)
                    }),
                Test::Class(value) => node
                    .attributes
                    .entries
                    .iter()
                    .find(|a| a.namespace == crate::Namespace::None && a.local == "class")
                    .is_some_and(|classes| {
                        classes.value.split_ascii_whitespace().any(|class| {
                            class == value
                                || (class.eq_ignore_ascii_case(value)
                                    && self.document.mode_for(id) == crate::Mode::Quirks)
                        })
                    }),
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
            self.visit_matches(parts, None, false, |id| matches.insert(id))?;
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
                Ok(self.element_siblings(parent, id)?.0)
            }
            _ => Ok(None),
        }
    }

    fn element_siblings(&mut self, parent: NodeId, id: NodeId) -> Result<(Option<NodeId>, bool)> {
        let nodes = self.document.len();
        // Preserve the logical work per matcher even when the DOM order is
        // already cached for another selector in the same context.
        if self.charged_siblings.is_none() {
            self.charge(nodes)?;
            self.charged_siblings = Some(NodeSet(vec![0; nodes.div_ceil(BITS_PER_WORD)]));
        }
        let children = &self.document.node(parent)?.children;
        if !self.charged_siblings.as_ref().unwrap().contains(parent) {
            self.charge(children.len())?;
            self.charged_siblings.as_mut().unwrap().insert(parent);
        }
        let mut cached = self.context.siblings.borrow_mut();
        let siblings = cached.get_or_insert_with(|| SiblingIndex {
            indexed: vec![false; nodes],
            previous: vec![0; nodes],
            has_next: vec![false; nodes],
        });
        if !siblings.indexed[parent] {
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
        Ok((
            usize::from(siblings.previous[id]).checked_sub(1),
            siblings.has_next[id],
        ))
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
    pub(crate) fn has_relationship(&self) -> bool {
        self.parts.len() > 1
    }

    pub(crate) fn has_reusable_matches(&self) -> bool {
        // These tests charge the same work on each match in an immutable
        // scope. Form, state and structural pseudo-classes can use scratch
        // caches whose accounting depends on the selectors run before them.
        self.parts.iter().all(|part| {
            matches!(part.combinator, Combinator::Child | Combinator::Descendant)
                && part
                    .tests
                    .iter()
                    .all(|test| matches!(test, Test::Tag { .. } | Test::Id(_) | Test::Class(_)))
        })
    }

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

    pub fn collect_matches(
        &self,
        document: &Document,
        host: Option<(NodeId, NodeId)>,
        index: &CandidateIndex<'_>,
        context: &SelectorContext,
        work: &mut usize,
        matched: &mut Vec<NodeId>,
    ) -> Result<()> {
        if *work == 0 {
            check_execution_deadline(context.deadline)?;
        }
        Matcher::new(document, host, Some(index), context, work, STYLE_WORK_LIMIT).visit_matches(
            &self.parts,
            None,
            true,
            |id| matched.push(id),
        )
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
                        | "focus" | "focus-within" | "hover"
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
    deadline: Option<Instant>,
    tree_member: Option<NodeId>,
    reference: Option<NodeId>,
    candidates: OnceCell<Vec<NodeId>>,
    focused: Option<NodeId>,
    document_target: Option<NodeId>,
    focus_within: std::collections::BTreeSet<NodeId>,
    hover_chain: std::collections::BTreeSet<NodeId>,
    form: RefCell<FormSelectorCache>,
    positions: RefCell<SiblingPositions>,
    siblings: RefCell<Option<SiblingIndex>>,
    node_set_pool: RefCell<Vec<Vec<u64>>>,
}
impl SelectorContext {
    pub fn new(doc: &Document, flat: &crate::FlatTree, deadline: Option<Instant>) -> Self {
        let node = doc.focused();
        let mut cursor = node;
        let mut within = std::collections::BTreeSet::new();
        while let Some(id) = cursor {
            if !within.insert(id) {
                break;
            }
            cursor = flat.parent(doc, id).ok().flatten();
        }
        let mut hover_chain = std::collections::BTreeSet::new();
        let mut hcursor = doc.hovered();
        while let Some(id) = hcursor {
            if !hover_chain.insert(id) {
                break;
            }
            hcursor = flat.parent(doc, id).ok().flatten();
        }
        Self {
            deadline,
            focused: node,
            document_target: node.map(|id| doc.document_target(id)),
            focus_within: within,
            hover_chain,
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
mod sibling_queries {
    use super::*;

    #[test]
    fn selector_work_observes_the_cutoff_on_a_boundary_crossing() -> Result<()> {
        let document = Document::parse("<p></p>")?;
        let context = SelectorContext {
            deadline: Some(Instant::now()),
            ..Default::default()
        };
        let mut work = 255;
        let mut matcher =
            Matcher::new(&document, None, None, &context, &mut work, STYLE_WORK_LIMIT);
        assert_eq!(
            matcher.charge(1025).unwrap_err(),
            "execution deadline exceeded"
        );
        assert_eq!(work, 1280);
        Ok(())
    }

    #[test]
    fn shared_siblings_preserve_order_and_charge_each_matcher() -> Result<()> {
        let document = Document::parse("<main><i></i> text <b></b></main>")?;
        let parent = document.query(0, "main")?[0];
        let first = document.query(0, "i")?[0];
        let last = document.query(0, "b")?[0];
        let context = SelectorContext::default();
        let cost = document.len() + document.node(parent)?.children.len();
        for _ in 0..2 {
            let mut work = 0;
            let mut matcher = Matcher::new(&document, None, None, &context, &mut work, cost);
            assert_eq!(matcher.element_siblings(parent, first)?, (None, true));
            assert_eq!(
                matcher.element_siblings(parent, last)?,
                (Some(first), false)
            );
            assert_eq!(work, cost);
        }
        let mut work = 0;
        let mut matcher = Matcher::new(&document, None, None, &context, &mut work, cost - 1);
        assert!(
            matcher
                .element_siblings(parent, last)
                .unwrap_err()
                .contains("work limit")
        );
        Ok(())
    }
}

#[cfg(test)]
mod stylesheet_child_edges {
    use super::*;

    #[test]
    fn child_edge_index_preserves_stylesheet_order_and_work() -> Result<()> {
        let document = Document::parse(
            "<!doctype html><html id=page><main id=host> lead <!-- comment -->\n\
             <section class=container id=outer>\n\
             <div class=container id=inner><b id=deep></b> trailing</div>\n\
             <span id=after></span><!----></section>\n\
             <ul><li id=li-first>one<i>nested</i></li>\n\
             <li id=li-last><em id=nested-edge></em>two</li></ul>\n\
             <article class=container><p id=single></p></article></main>",
        )?;
        let flat = crate::FlatTree::build(&document)?;
        let context = SelectorContext::new(&document, &flat, None);
        let index = CandidateIndex::new(&document, &document.descendants(0), &mut 0, None)?;
        for (selector, expected) in [
            (":root", vec!["page"]),
            (".container > :first-child", vec!["inner", "deep", "single"]),
            (".container > :last-child", vec!["deep", "after", "single"]),
            ("ul > :first-child", vec!["li-first"]),
            ("ul > :last-child", vec!["li-last"]),
            (
                "main > ul > li:last-child > :first-child",
                vec!["nested-edge"],
            ),
            (
                "main > ul > li:last-child > :last-child",
                vec!["nested-edge"],
            ),
        ] {
            let parsed = css_selectors(selector)?;
            let run = |enabled, mut work, limit| {
                let mut ids = Vec::new();
                let result =
                    Matcher::new(&document, None, Some(&index), &context, &mut work, limit)
                        .visit_matches(&parsed[0].parts, None, enabled, |id| ids.push(id));
                (result, ids, work)
            };
            let (result, regular, work) = run(false, 0, STYLE_WORK_LIMIT);
            result?;
            let (result, indexed, charged) = run(true, 0, STYLE_WORK_LIMIT);
            result?;
            assert_eq!(regular, indexed, "{selector}");
            assert_eq!(work, charged, "{selector}");
            assert_eq!(
                indexed
                    .iter()
                    .filter_map(|&node| document.attr(node, "id").unwrap())
                    .collect::<Vec<_>>(),
                expected,
                "{selector}"
            );
            for enabled in [false, true] {
                assert!(run(enabled, 0, work - 1).0.is_err(), "{selector}");
            }
        }
        assert!(index.child_edges.get().is_some());
        Ok(())
    }
}

#[cfg(test)]
mod class_queries {
    use super::*;

    fn compare_scan(doc: &mut Document, source: &str) -> Result<Vec<NodeId>> {
        doc.query_classes.get_or_init(|| QueryClasses::build(doc));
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
    fn grouped_descendant_classes_share_a_walk_without_matching_the_ancestor_itself() -> Result<()>
    {
        for prefix in ["<!doctype html>", ""] {
            let mut document = Document::parse(&format!(
                "{prefix}<main class='root needle' id=parent>\
                 <span class='needle needle' id=first></span>\
                 <div class=panel><span class=needle id=nested></span></div></main>\
                 <div class=PANEL><span class=Needle id=upper></span></div>\
                 <div class=panel><span id=foreign></span></div>\
                 <span class=needle id=unrelated></span>{}",
                "<i></i>".repeat(1024),
            ))?;
            let first = document.find_id("first").unwrap();
            let nested = document.find_id("nested").unwrap();
            let upper = document.find_id("upper").unwrap();
            let foreign = document.find_id("foreign").unwrap();
            document.set_attr_ns(foreign, "urn:test", "test:class", "needle")?;
            let selector = ".root .needle, .panel .needle, .root .needle";
            let expected = if prefix.is_empty() {
                vec![first, nested, upper]
            } else {
                vec![first, nested]
            };
            assert_eq!(document.query(0, selector)?, expected);
            assert!(document.query_classes.get().is_none());
            assert_eq!(compare_scan(&mut document, selector)?, expected);

            let parent = document.find_id("parent").unwrap();
            document.insert_before(parent, nested, Some(first))?;
            assert!(document.query_classes.get().is_none());
            let mut moved = vec![nested, first];
            if prefix.is_empty() {
                moved.push(upper);
            }
            assert_eq!(document.query(0, selector)?, moved);
            let owner = document.template_document(0)?;
            document.adopt_into(upper, owner)?;
            assert_eq!(document.query(0, selector)?, vec![nested, first]);
        }
        Ok(())
    }

    #[test]
    fn large_grouped_queries_keep_the_regular_matcher_work_limit() -> Result<()> {
        let document = Document::parse(&format!(
            "<!doctype html><main class=a>{}</main>",
            "<i class=b></i>".repeat(15_000)
        ))?;
        let selector = ".a .b,".repeat(15) + ".a .b";
        assert_eq!(
            document.query(0, &selector),
            Err("selector work limit exceeded".into())
        );
        assert!(matches!(document.query_classes.get(), Some(Some(_))));
        Ok(())
    }

    #[test]
    fn first_class_query_caches_only_one_class_until_promotion() -> Result<()> {
        for prefix in ["<!doctype html>", ""] {
            let mut doc = Document::parse(&format!(
                "{prefix}<i class='S s S' id=both></i><b class=S id=upper></b><u class=t id=other></u>{}",
                "<br>".repeat(1024),
            ))?;
            let both = doc.find_id("both").unwrap();
            let upper = doc.find_id("upper").unwrap();
            let other = doc.find_id("other").unwrap();
            let owner = doc.template_document(0)?;
            let expected = if prefix.is_empty() {
                vec![both, upper]
            } else {
                vec![both]
            };
            assert_eq!(doc.query(0, ".s")?, expected);
            assert!(doc.query_classes.get().is_none());
            assert_eq!(doc.first_class_query.get().unwrap().ids, vec![both, upper]);
            doc.notify_style_changed();
            assert_eq!(doc.query(0, ".s")?, expected);
            assert!(doc.query_classes.get().is_none());
            doc.adopt_into(upper, owner)?;
            assert!(doc.first_class_query.get().is_some());
            assert_eq!(doc.query(0, ".s")?, vec![both]);
            assert!(doc.query_classes.get().is_none());
            assert_eq!(doc.query(0, ".t")?, vec![other]);
            assert!(matches!(doc.query_classes.get(), Some(Some(_))));
            doc.notify_style_changed();
            assert!(matches!(doc.query_classes.get(), Some(Some(_))));
            doc.set_attr(both, "class", "w")?;
            assert!(doc.first_class_query.get().is_none() && doc.query_classes.get().is_none());
            assert_eq!(doc.query(0, ".w")?, vec![both]);
        }
        Ok(())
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
        assert_eq!(doc.query(0, ".absent,.z")?, vec![id]);
        assert!(matches!(doc.query_classes.get(), Some(None)));
        doc.set_attr(id, "class", "y")?;
        assert_eq!(compare_scan(&mut doc, ".y")?, vec![id]);
        Ok(())
    }
}
