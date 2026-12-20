//! Native style declarations, cascade/inheritance and bounded revision caches.
//! No resource loading or OS authority. Layout/paint are separate future layers.
use crate::selector::{CandidateIndex, SelectorContext, Specificity, css_selectors};
use crate::{Document, FlatTree, GeneratedPseudo, Kind, Namespace, NodeId, Result};
use rook_css::{Declaration, Declarations};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{BuildHasher, Hash, Hasher, RandomState};
use std::rc::{Rc, Weak};

mod custom;
mod sheets;
use custom::CustomProperties;
const MAX_STYLE_BYTES: usize = 256 * 1024;
const MAX_WORK: usize = 4_000_000;
const MAX_CACHE_BYTES: usize = 1024 * 1024;
const CACHE_ENTRY_BYTES: usize = 128;
// Importance, encapsulation context, inline precedence, specificity, source order.
type CascadeWeight = (bool, bool, bool, Specificity, usize);
#[derive(Default)]
struct Chosen {
    declarations: BTreeMap<String, (CascadeWeight, Declaration)>,
    mask_base: Option<Rc<url::Url>>,
}

impl Chosen {
    fn put(
        &mut self,
        declaration: &Declaration,
        weight: CascadeWeight,
        base: Option<&Rc<url::Url>>,
    ) {
        if self
            .declarations
            .get(&declaration.name)
            .is_none_or(|(old, _)| weight >= *old)
        {
            if declaration.name == "mask-image" {
                self.mask_base = base.cloned();
            }
            self.declarations
                .insert(declaration.name.clone(), (weight, declaration.clone()));
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct StyleSource {
    pub text: String,
    pub url: Option<Rc<url::Url>>,
    may_have_mask: bool,
}
impl StyleSource {
    pub fn new(text: String, url: Option<Rc<url::Url>>) -> Self {
        Self {
            may_have_mask: can_contain_mask(&text),
            text,
            url,
        }
    }
}

fn can_contain_mask(source: &str) -> bool {
    source
        .as_bytes()
        .windows(10)
        .any(|word| word.eq_ignore_ascii_case(b"mask-image"))
        || source.contains('\\')
}
#[derive(Clone, Default, Debug, serde::Serialize)]
pub struct StyleData<V> {
    pub values: V,
    #[serde(skip)]
    line_height_number: Option<f64>,
    #[serde(skip)]
    root_font: Option<f64>,
    #[serde(skip)]
    paint_current: [bool; 2],
}

pub type ComputedStyle = StyleData<BTreeMap<String, String>>;
type SharedComputed = StyleData<Rc<BTreeMap<String, String>>>;

impl<V> StyleData<V> {
    fn map_values<U>(self, map: impl FnOnce(V) -> U) -> StyleData<U> {
        StyleData {
            values: map(self.values),
            line_height_number: self.line_height_number,
            root_font: self.root_font,
            paint_current: self.paint_current,
        }
    }
}

#[derive(Clone, Default)]
struct CascadedStyle {
    computed: SharedComputed,
    longhand_hash: std::cell::OnceCell<u64>,
    custom: Rc<CustomProperties>,
}

impl CascadedStyle {
    fn hash_longhands(&self) -> u64 {
        // Use one random seed across all cascade and layout caches. A hash
        // only selects a bucket. Both caches still compare complete maps.
        static SEED: std::sync::LazyLock<RandomState> = std::sync::LazyLock::new(RandomState::new);
        *self
            .longhand_hash
            .get_or_init(|| SEED.hash_one(&self.computed.values))
    }

    fn edit_longhands(&mut self) -> &mut BTreeMap<String, String> {
        self.longhand_hash.take();
        Rc::make_mut(&mut self.computed.values)
    }

    fn snapshot(self) -> ComputedStyle {
        let mut computed = self.computed.map_values(Rc::unwrap_or_clone);
        computed.values.extend(
            self.custom
                .values
                .iter()
                .map(|(name, value)| (name.clone(), value.clone())),
        );
        computed
    }

    fn property_bytes(&self) -> usize {
        self.computed
            .values
            .iter()
            .map(|(name, value)| CACHE_ENTRY_BYTES + name.capacity() + value.capacity())
            .sum()
    }
}

/// Match results are local to each flat tree. Stable rule ordinals let a
/// subsequent measurement reuse the cascade only after fresh selector matching.
#[derive(Hash, PartialEq, Eq)]
struct CascadeInputs {
    // For rows this is the direct DOM parent. Cells consult their table's
    // cellpadding, even when the flat-tree parent has a shared style.
    table_context: Option<NodeId>,
    tag: String,
    hidden: bool,
    inline: Option<String>,
    parent: *const CascadedStyle,
    root_font: u64,
    rules: Vec<u32>,
}

const MAX_CASCADE_BYTES: usize = 8 * 1024 * 1024;
const MAX_REUSE_BYTES: usize = 5 * 1024 * 1024;
type PseudoKey = (*const CascadedStyle, GeneratedPseudo, Vec<u32>);
type PseudoEntry = (Option<Rc<CascadedStyle>>, usize);

/// Node assignments expire with the flat tree. Interned styles can survive
/// one edit for a large scroll measurement. The unique set and initial style
/// keep every parent used as a key alive, including across that edit.
#[derive(Default)]
pub struct LayoutCascade {
    flat: Weak<FlatTree>,
    sheets: Weak<SheetIdentity>,
    initial: Rc<CascadedStyle>,
    nodes: Vec<Option<Rc<CascadedStyle>>>,
    shared: HashMap<CascadeInputs, Rc<CascadedStyle>>,
    unique: std::collections::HashSet<CanonicalStyle>,
    pseudos: BTreeMap<PseudoKey, PseudoEntry>,
    reused: bool,
    bytes: usize,
}

// Different selector paths (or UA defaults) can produce the same style.
// Compare all inherited state, including unitless line height and currentColor.
struct CanonicalStyle(Rc<CascadedStyle>);

impl PartialEq for CanonicalStyle {
    fn eq(&self, other: &Self) -> bool {
        let a = &self.0.computed;
        let b = &other.0.computed;
        Rc::ptr_eq(&self.0.custom, &other.0.custom)
            && a.paint_current == b.paint_current
            && a.line_height_number.map(f64::to_bits) == b.line_height_number.map(f64::to_bits)
            && a.root_font.map(f64::to_bits) == b.root_font.map(f64::to_bits)
            && a.values == b.values
    }
}
impl Eq for CanonicalStyle {}
impl Hash for CanonicalStyle {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Rc::as_ptr(&self.0.custom).hash(state);
        self.0.hash_longhands().hash(state);
    }
}

impl LayoutCascade {
    pub fn retained_bytes(&self) -> usize {
        self.bytes
    }

    /// Retain neither a node-to-style table nor table ancestry across an edit.
    /// Drop the whole cache after one reuse to bound the lifetime of old keys.
    pub fn finish_measurement(&mut self) {
        if self.reused || self.bytes > MAX_REUSE_BYTES || self.sheets.strong_count() == 0 {
            *self = Self::default();
            return;
        }
        self.flat = Weak::new();
        self.nodes = Vec::new();
        self.pseudos = BTreeMap::new();
        self.shared
            .retain(|k, _| !matches!(k.tag.as_str(), "tr" | "td" | "th"));
        // Conservatively keep charges for discarded entries until reset.
    }

    fn prepare(&mut self, flat: &Rc<FlatTree>, nodes: usize, sheets: &Rc<SheetIdentity>) {
        if self.flat.as_ptr() == Rc::as_ptr(flat) {
            return;
        }
        let slots = nodes * size_of::<Option<Rc<CascadedStyle>>>();
        if self.flat.strong_count() == 0
            && self.nodes.is_empty()
            && !self.reused
            && self.sheets.as_ptr() == Rc::as_ptr(sheets)
            && self.bytes + slots <= MAX_CASCADE_BYTES
        {
            self.reused = true;
            self.flat = Rc::downgrade(flat);
            self.bytes += slots;
            self.nodes = vec![None; nodes];
            return;
        }
        *self = Self {
            flat: Rc::downgrade(flat),
            sheets: Rc::downgrade(sheets),
            nodes: vec![None; nodes],
            bytes: slots + sheets.bytes,
            ..Self::default()
        };
    }

    fn remember(
        &mut self,
        id: NodeId,
        inputs: Option<CascadeInputs>,
        style: &mut Rc<CascadedStyle>,
    ) {
        let key = CanonicalStyle(style.clone());
        let added = if let Some(existing) = self.unique.get(&key) {
            *style = existing.0.clone();
            0
        } else {
            CACHE_ENTRY_BYTES + style.property_bytes() + style.custom.retained_bytes()
        };
        let bytes = added
            + inputs.as_ref().map_or(0, |key| {
                2 * CACHE_ENTRY_BYTES
                    + key.tag.capacity()
                    + key.inline.as_ref().map_or(0, String::capacity)
                    + key.rules.capacity() * size_of::<u32>()
            });
        // This scratch space is charged against the layout style budget.
        // Stop retaining new styles early to leave room for the render tree.
        if self.bytes + bytes <= MAX_CASCADE_BYTES {
            self.bytes += bytes;
            if added != 0 {
                self.unique.insert(key);
            }
            self.nodes[id] = Some(style.clone());
            if let Some(key) = inputs {
                self.shared.insert(key, style.clone());
            }
        }
    }
}

/// A revision-bound resolved style whose longhands can be borrowed by layout.
pub struct ResolvedProperties(Rc<CascadedStyle>);

impl ResolvedProperties {
    pub fn values(&self) -> &BTreeMap<String, String> {
        &self.0.computed.values
    }

    /// Retain immutable longhands without retaining the custom-property scope.
    pub fn shared_values(&self) -> Rc<BTreeMap<String, String>> {
        self.0.computed.values.clone()
    }

    /// Reuse the cascade's hash when interning the same map for layout.
    pub fn longhand_key(&self) -> LonghandKey {
        LonghandKey {
            values: self.shared_values(),
            hash: self.0.hash_longhands(),
        }
    }

    pub fn identity(&self) -> ResolvedStyleIdentity {
        ResolvedStyleIdentity(Rc::downgrade(&self.0))
    }
}

/// Immutable key for the resolved longhands, independent of custom properties.
#[derive(PartialEq, Eq)]
pub struct LonghandKey {
    values: Rc<BTreeMap<String, String>>,
    hash: u64,
}

impl Hash for LonghandKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.hash.hash(state);
    }
}

/// A weak identity reserves the allocation address without retaining longhands.
pub struct ResolvedStyleIdentity(Weak<CascadedStyle>);

impl PartialEq for ResolvedStyleIdentity {
    fn eq(&self, other: &Self) -> bool {
        self.0.ptr_eq(&other.0)
    }
}
impl Eq for ResolvedStyleIdentity {}
impl Hash for ResolvedStyleIdentity {
    fn hash<H: Hasher>(&self, hasher: &mut H) {
        self.0.as_ptr().hash(hasher);
    }
}

#[derive(Default)]
pub struct Styles {
    parsed: sheets::SheetCache,
    signature: Rc<SheetIdentity>,
    environment: rook_css::Environment,
    blocked_style_elements: bool,
    blocked_style_attributes: bool,
    revision: Option<(u64, u64)>,
    flat: Rc<FlatTree>,
    inline_document: Option<u64>,
    sheet_document: Option<u64>,
    sheets: BTreeMap<NodeId, Vec<StyleSource>>,
    asset_base: Option<Rc<url::Url>>,
    mask_candidates: BTreeSet<(NodeId, Option<GeneratedPseudo>)>,
    inline: BTreeMap<NodeId, (u64, Declarations)>,
    rules: RuleIndex,
    pseudo_rules: [RuleIndex; 2],
    cache: BTreeMap<NodeId, Rc<CascadedStyle>>,
    cached_styles: BTreeSet<*const CascadedStyle>,
    cached_custom: BTreeSet<*const CustomProperties>,
    cache_bytes: usize,
    work: usize,
}
/// Exact source order, scope and base URLs matter. Keep only a bounded
/// copy of active sources. Overflow disables reuse, never stylesheet parsing.
#[derive(Default, PartialEq)]
struct SheetIdentity {
    doc: u64,
    env: rook_css::Environment,
    base: Option<Rc<url::Url>>,
    blocked: bool,
    sheets: Vec<(Option<NodeId>, StyleSource)>,
    bytes: usize,
}
impl SheetIdentity {
    fn append(&mut self, host: Option<NodeId>, source: StyleSource) {
        if self.bytes > MAX_STYLE_BYTES {
            return;
        }
        self.bytes +=
            source.text.capacity() + source.url.as_ref().map_or(0, |u| u.as_str().len()) + 256;
        if self.bytes <= MAX_STYLE_BYTES {
            self.sheets.push((host, source));
        }
    }
}
struct Rule {
    ordinal: u32,
    host: Option<NodeId>,
    specificity: Specificity,
    declarations: Rc<Declarations>,
    base: Option<Rc<url::Url>>,
}
#[derive(Default)]
struct RuleIndex {
    rules: Vec<Rule>,
    // Entries are appended in source order. Zero-match selectors retain no rule.
    by_node: Vec<Vec<u32>>,
}

impl RuleIndex {
    fn clear(&mut self) {
        self.rules.clear();
        self.by_node.clear();
    }

    fn push(&mut self, rule: Rule, matched: Vec<NodeId>, nodes: usize) {
        if self.by_node.is_empty() {
            self.by_node.resize_with(nodes, Vec::new);
        }
        let index = self.rules.len() as u32;
        self.rules.push(rule);
        for id in matched {
            self.by_node[id].push(index);
        }
    }

    fn matching(&self, id: NodeId) -> impl Iterator<Item = &Rule> {
        self.by_node
            .get(id)
            .into_iter()
            .flatten()
            .map(|&index| &self.rules[index as usize])
    }
}

fn charge(work: &mut usize, n: usize) -> Result<()> {
    *work = work.saturating_add(n);
    if *work > MAX_WORK {
        Err("CSS cascade work limit exceeded".into())
    } else {
        Ok(())
    }
}
impl Styles {
    pub fn environment(&self) -> rook_css::Environment {
        self.environment
    }
    pub fn set_environment(
        &mut self,
        doc: &mut Document,
        environment: rook_css::Environment,
    ) -> Result<bool> {
        environment.validate()?;
        if self.environment == environment {
            return Ok(false);
        }
        self.parsed = Default::default();
        self.environment = environment;
        self.revision = None;
        doc.notify_style_changed();
        Ok(true)
    }
    pub fn inline_elements_allowed(&self) -> bool {
        !self.blocked_style_elements
    }
    pub fn set_inline_permissions(&mut self, doc: &mut Document, elements: bool, attributes: bool) {
        let blocked = (!elements, !attributes);
        if (self.blocked_style_elements, self.blocked_style_attributes) != blocked {
            (self.blocked_style_elements, self.blocked_style_attributes) = blocked;
            self.revision = None;
            doc.notify_style_changed();
        }
    }
    pub fn set_sheet(
        &mut self,
        doc: &mut Document,
        id: NodeId,
        sources: Option<Vec<String>>,
    ) -> Result<()> {
        self.set_sheet_sources(
            doc,
            id,
            sources.map(|sources| {
                sources
                    .into_iter()
                    .map(|text| StyleSource::new(text, None))
                    .collect()
            }),
        )
    }

    pub fn set_sheet_sources(
        &mut self,
        doc: &mut Document,
        id: NodeId,
        sources: Option<Vec<StyleSource>>,
    ) -> Result<()> {
        if self.sheet_document != Some(doc.identity()) {
            self.parsed = Default::default();
            self.sheets.clear();
            self.sheet_document = Some(doc.identity());
        }
        let changed = match sources {
            Some(sources) => {
                if self.sheets.get(&id) == Some(&sources) {
                    false
                } else {
                    self.sheets.insert(id, sources);
                    true
                }
            }
            None => self.sheets.remove(&id).is_some(),
        };
        if changed {
            doc.notify_style_changed();
        }
        Ok(())
    }
    pub fn inline(&mut self, doc: &Document, id: NodeId) -> Result<Declarations> {
        if self.inline_document != Some(doc.identity()) {
            self.inline.clear();
            self.inline_document = Some(doc.identity());
        }
        if let Some((epoch, d)) = self.inline.get(&id)
            && *epoch == doc.style_epoch(id)
        {
            return Ok(d.clone());
        }
        self.inline.remove(&id);
        Declarations::parse(doc.attr_ns(id, "", "style")?.unwrap_or(""))
    }
    pub fn write_inline(
        &mut self,
        doc: &mut Document,
        id: NodeId,
        declarations: Declarations,
    ) -> Result<()> {
        if self.inline_document != Some(doc.identity()) {
            self.inline.clear();
            self.inline_document = Some(doc.identity());
        }
        let source = declarations.css_text();
        let needs_state = Declarations::parse(&source)? != declarations;
        let bytes = |d: &Declarations| {
            d.entries
                .iter()
                .map(|d| d.name.len() + d.value.len() + d.pending.as_ref().map_or(0, String::len))
                .sum::<usize>()
        };
        let existing = self
            .inline
            .iter()
            .filter(|(node, (epoch, _))| **node != id && *epoch == doc.style_epoch(**node))
            .collect::<Vec<_>>();
        if needs_state
            && (existing.len() >= 128
                || existing.iter().map(|(_, (_, d))| bytes(d)).sum::<usize>()
                    + bytes(&declarations)
                    > MAX_STYLE_BYTES)
        {
            return Err("CSSOM retained state budget exceeded".into());
        }
        doc.set_attr_ns(id, "", "style", &source)?;
        self.inline
            .retain(|node, (epoch, _)| *epoch == doc.style_epoch(*node));
        if needs_state {
            self.inline.insert(id, (doc.style_epoch(id), declarations));
        } else {
            self.inline.remove(&id);
        }
        Ok(())
    }
    pub fn flat_tree(&mut self, doc: &Document) -> Result<Rc<FlatTree>> {
        self.prepare(doc)?;
        Ok(self.flat.clone())
    }

    fn prepare(&mut self, doc: &Document) -> Result<()> {
        if self.revision == Some((doc.identity(), doc.revision())) {
            return Ok(());
        }
        if self.sheet_document != Some(doc.identity()) {
            self.parsed = Default::default();
            self.sheets.clear();
            self.sheet_document = Some(doc.identity());
        }
        self.rules.clear();
        self.mask_candidates.clear();
        self.pseudo_rules.iter_mut().for_each(RuleIndex::clear);
        self.clear_computed();
        self.revision = None;
        self.work = 0;
        let mut bytes = 0;
        let mut rules = 0;
        let mut signature = SheetIdentity {
            doc: doc.identity(),
            env: self.environment,
            base: self.asset_base.clone(),
            blocked: self.blocked_style_attributes,
            sheets: Vec::new(),
            bytes: self.asset_base.as_ref().map_or(0, |u| u.as_str().len()) + 256,
        };
        let mut ordinal = 0u32;
        let flat = Rc::new(FlatTree::build(doc)?);
        let selector_context = SelectorContext::new(doc, &flat);
        let scopes = std::iter::once(None).chain(doc.shadow_scopes().map(Some));
        for scope in scopes {
            let candidates = doc.descendants(scope.map_or(0, |(_, root)| root));
            let mut candidate_index = None;
            for &id in &candidates {
                let inline = doc.is_html(id, "style")
                    || (doc.node(id)?.namespace == Namespace::Svg
                        && matches!(&doc.node(id)?.kind,Kind::Element(t) if t=="style"));
                let link = doc.is_html(id, "link");
                if inline && self.blocked_style_elements || !inline && !link {
                    continue;
                }
                if link
                    && (doc.attr_ns(id, "", "disabled")?.is_some()
                        || !doc
                            .attr_ns(id, "", "rel")?
                            .unwrap_or("")
                            .split_ascii_whitespace()
                            .any(|r| r.eq_ignore_ascii_case("stylesheet")))
                {
                    continue;
                }
                let ty = doc.attr_ns(id, "", "type")?.unwrap_or("");
                if !ty.is_empty() && !ty.eq_ignore_ascii_case("text/css") {
                    continue;
                }
                let media = doc.attr_ns(id, "", "media")?.unwrap_or("").trim();
                if !self.environment.matches(media)? {
                    continue;
                }
                let sources = if let Some(sources) = self.sheets.get(&id) {
                    sources.clone()
                } else if inline {
                    vec![StyleSource::new(
                        doc.text_content(id)?,
                        self.asset_base.clone(),
                    )]
                } else {
                    Vec::new()
                };
                for source in sources {
                    bytes += source.text.len();
                    if bytes > MAX_STYLE_BYTES {
                        return Err("CSS document source byte limit exceeded".into());
                    }
                    self.parsed.visit(
                        &source.text,
                        self.environment,
                        &mut rules,
                        |selectors, declarations| {
                            let has_mask =
                                declarations.entries.iter().any(|d| d.name == "mask-image");
                            let index = match &mut candidate_index {
                                Some(index) => index,
                                None => candidate_index.insert(CandidateIndex::new(
                                    doc,
                                    &candidates,
                                    &mut self.work,
                                )?),
                            };
                            for selector in selectors {
                                // Include selectors with zero matches. Otherwise inserting
                                // a node may renumber rules which still match old nodes.
                                ordinal += 1;
                                let matched = selector.matches(
                                    doc,
                                    scope,
                                    index,
                                    &selector_context,
                                    &mut self.work,
                                )?;
                                if matched.is_empty() {
                                    continue;
                                }
                                charge(&mut self.work, matched.len())?;
                                if has_mask {
                                    self.mask_candidates
                                        .extend(matched.iter().map(|&id| (id, selector.pseudo)));
                                }
                                let rules = match selector.pseudo {
                                    Some(pseudo) => &mut self.pseudo_rules[pseudo as usize],
                                    None => &mut self.rules,
                                };
                                rules.push(
                                    Rule {
                                        ordinal,
                                        host: scope.map(|(host, _)| host),
                                        specificity: selector.specificity,
                                        declarations: declarations.clone(),
                                        base: source.url.clone(),
                                    },
                                    matched,
                                    doc.len(),
                                );
                            }
                            Ok(())
                        },
                    )?;
                    signature.append(scope.map(|(host, _)| host), source);
                }
            }
        }
        if signature.bytes > MAX_STYLE_BYTES {
            // A fresh identity on every overflow prevents partial matches.
            self.signature = Rc::default();
        } else if *self.signature != signature {
            self.signature = Rc::new(signature);
        }
        self.flat = flat;
        self.revision = Some((doc.identity(), doc.revision()));
        Ok(())
    }
    pub fn computed(&mut self, doc: &Document, id: NodeId) -> Result<ComputedStyle> {
        self.computed_context(doc, id, None)
            .map(|style| Rc::unwrap_or_clone(style).snapshot())
    }

    /// The resolved longhands used by layout and paint, with custom variables already substituted.
    pub fn computed_properties(
        &mut self,
        doc: &Document,
        id: NodeId,
    ) -> Result<BTreeMap<String, String>> {
        Ok(Rc::unwrap_or_clone(
            self.computed_context(doc, id, None)?
                .computed
                .values
                .clone(),
        ))
    }

    pub fn resolved_properties(
        &mut self,
        doc: &Document,
        id: NodeId,
    ) -> Result<ResolvedProperties> {
        self.computed_context(doc, id, None).map(ResolvedProperties)
    }

    pub fn layout_properties(
        &mut self,
        doc: &Document,
        id: NodeId,
        layout: &mut LayoutCascade,
    ) -> Result<ResolvedProperties> {
        self.compute(doc, id, None, Some(layout))
            .map(ResolvedProperties)
    }

    pub fn ensure_computed(&mut self, doc: &Document, id: NodeId) -> Result<()> {
        self.cached_computed(doc, id).map(|_| ())
    }

    fn cached_computed(&mut self, doc: &Document, id: NodeId) -> Result<Option<Rc<CascadedStyle>>> {
        if !matches!(doc.node(id)?.kind, Kind::Element(_)) {
            return Err("CSS style requires an element".into());
        }
        if !doc.connected(id) {
            return Ok(None);
        }
        self.prepare(doc)?;
        if let Some(style) = self.cache.get(&id) {
            return Ok(Some(Rc::clone(style)));
        }
        self.computed_context(doc, id, None).map(Some)
    }

    pub fn computed_property(&mut self, doc: &Document, id: NodeId, name: &str) -> Result<String> {
        let Some(style) = self.cached_computed(doc, id)? else {
            return Ok(String::new());
        };
        Ok(resolved_property(&style, name))
    }

    pub fn computed_pseudo_property(
        &mut self,
        doc: &Document,
        id: NodeId,
        pseudo: GeneratedPseudo,
        name: &str,
    ) -> Result<String> {
        if !doc.connected(id) {
            return Ok(String::new());
        }
        self.cascaded_pseudo(doc, id, pseudo)
            .map(|style| resolved_property(&style, name))
    }

    pub fn computed_with_parent(
        &mut self,
        doc: &Document,
        id: NodeId,
        mut parent: ComputedStyle,
    ) -> Result<ComputedStyle> {
        let custom = CustomProperties::from_values(
            parent
                .values
                .extract_if(.., |name, _| name.starts_with("--"))
                .collect(),
        )?;
        self.computed_context(
            doc,
            id,
            Some(Rc::new(CascadedStyle {
                longhand_hash: Default::default(),
                computed: parent.map_values(Rc::new),
                custom: Rc::new(custom),
            })),
        )
        .map(|style| Rc::unwrap_or_clone(style).snapshot())
    }

    /// Valid after preparing the sheet via flat_tree or a computed-style read.
    pub fn has_generated_rules(&self) -> bool {
        self.pseudo_rules
            .iter()
            .any(|rules| !rules.rules.is_empty())
    }

    pub fn set_asset_base(&mut self, base: Option<url::Url>) {
        if self.asset_base.as_deref() != base.as_ref() {
            self.asset_base = base.map(Rc::new);
            self.revision = None;
        }
    }

    pub fn may_have_masks(&self, doc: &Document) -> Result<bool> {
        if self
            .sheets
            .values()
            .flatten()
            .any(|source| source.may_have_mask)
        {
            return Ok(true);
        }
        for id in 0..doc.len() {
            if !self.blocked_style_attributes
                && doc.attr_ns(id, "", "style")?.is_some_and(can_contain_mask)
            {
                return Ok(true);
            }
            if !self.blocked_style_elements
                && (doc.is_html(id, "style") || doc.tag(id).is_ok_and(|name| name == "style"))
                && can_contain_mask(&doc.text_content(id)?)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn mask_urls(&mut self, doc: &Document, limit: usize) -> Result<BTreeSet<String>> {
        self.prepare(doc)?;
        let mut candidates = self.mask_candidates.clone();
        if !self.blocked_style_attributes {
            for id in 0..doc.len() {
                if doc.attr_ns(id, "", "style")?.is_some_and(can_contain_mask)
                    && doc.connected(id)
                    && matches!(doc.node(id)?.kind, Kind::Element(_))
                {
                    candidates.insert((id, None));
                }
            }
        }
        let mut status = BTreeMap::new();
        let mut work = 0;
        let mut urls = BTreeSet::new();
        for (id, pseudo) in candidates {
            if urls.len() >= limit {
                break;
            }
            charge(&mut work, 1)?;
            let mut ancestor = Some(id);
            let mut path = Vec::new();
            let mut displayed = true;
            while let Some(node) = ancestor {
                charge(&mut work, 1)?;
                if let Some(&visible) = status.get(&node) {
                    displayed = visible;
                    break;
                }
                if node == 0 {
                    break;
                }
                if self.computed_property(doc, node, "display")? == "none" {
                    status.insert(node, false);
                    displayed = false;
                    break;
                }
                path.push(node);
                ancestor = self.flat.parent(doc, node)?;
                if ancestor.is_none() {
                    displayed = false;
                }
            }
            for node in path {
                status.insert(node, displayed);
            }
            if !displayed {
                continue;
            }
            let image = if let Some(pseudo) = pseudo {
                let Some(style) = self.generated_properties(doc, id, pseudo, &mut work)? else {
                    continue;
                };
                style["mask-image"].clone()
            } else {
                self.computed_property(doc, id, "mask-image")?
            };
            if let Some(url) = rook_css::mask_url_value(&image) {
                urls.insert(url);
            }
        }
        Ok(urls)
    }

    pub fn computed_pseudo(
        &mut self,
        doc: &Document,
        id: NodeId,
        pseudo: GeneratedPseudo,
    ) -> Result<ComputedStyle> {
        self.cascaded_pseudo(doc, id, pseudo)
            .map(CascadedStyle::snapshot)
    }

    fn cascaded_pseudo(
        &mut self,
        doc: &Document,
        id: NodeId,
        pseudo: GeneratedPseudo,
    ) -> Result<CascadedStyle> {
        if !matches!(doc.node(id)?.kind, Kind::Element(_)) {
            return Err("CSS style requires an element".into());
        }
        if !doc.connected(id) {
            return Ok(CascadedStyle::default());
        }
        self.prepare(doc)?;
        let mut work = 0;
        let chosen = self.pseudo_declarations(id, pseudo, &mut work)?;
        self.resolve_pseudo(doc, id, chosen, &mut work)
    }

    pub fn generated_properties(
        &mut self,
        doc: &Document,
        id: NodeId,
        pseudo: GeneratedPseudo,
        work: &mut usize,
    ) -> Result<Option<BTreeMap<String, String>>> {
        let chosen = self.pseudo_declarations(id, pseudo, work)?;
        if !chosen.declarations.contains_key("content") {
            return Ok(None);
        }
        let values = self.resolve_pseudo(doc, id, chosen, work)?.computed.values;
        Ok((!matches!(values["content"].as_str(), "none" | "normal")
            && values["display"] != "none")
            .then(|| Rc::unwrap_or_clone(values)))
    }

    /// Resolve generated content against the originating node's layout
    /// parent style. Attribute expansion remains per node, even through var().
    pub fn generated_layout(
        &mut self,
        doc: &Document,
        id: NodeId,
        pseudo: GeneratedPseudo,
        work: &mut usize,
        layout: &mut LayoutCascade,
    ) -> Result<Option<ResolvedProperties>> {
        self.prepare(doc)?;
        let index = &self.pseudo_rules[pseudo as usize];
        let Some(keys) = index.by_node.get(id).filter(|keys| !keys.is_empty()) else {
            return Ok(None);
        };
        let parent = layout.nodes.get(id).cloned().flatten().filter(|_| {
            self.revision == Some((doc.identity(), doc.revision()))
                && layout.flat.as_ptr() == Rc::as_ptr(&self.flat)
        });
        let key = parent
            .as_ref()
            .filter(|_| index.matching(id).all(|r| r.host.is_none()))
            .map(|p| (Rc::as_ptr(p), pseudo, keys.clone()));
        if let Some((hit, n)) = key.as_ref().and_then(|k| layout.pseudos.get(k)) {
            charge(work, *n)?;
            return Ok(hit.clone().map(ResolvedProperties));
        }
        let before = *work;
        let chosen = self.pseudo_declarations(id, pseudo, work)?;
        if !chosen.declarations.contains_key("content") {
            return Ok(None);
        }
        let parent = match parent {
            Some(p) => p,
            None => self.computed_context(doc, id, None)?,
        };
        let (mut style, independent) = self.resolve_pseudo_from(doc, id, chosen, work, &parent)?;
        let visible = !matches!(style.computed.values["content"].as_str(), "none" | "normal")
            && style.computed.values["display"] != "none";
        // A generated box has no element descendants. All variables are
        // resolved now. Do not retain its custom-property map with the box.
        style.custom = Rc::default();
        let result = visible.then(|| Rc::new(style));
        if independent && let Some(key) = key {
            let bytes = 256
                + key.2.capacity() * size_of::<u32>()
                + result
                    .as_ref()
                    .map_or(0, |s| s.property_bytes() + s.custom.retained_bytes());
            if bytes + layout.bytes <= MAX_CASCADE_BYTES {
                layout.bytes += bytes;
                layout.pseudos.insert(key, (result.clone(), *work - before));
            }
        }
        Ok(result.map(ResolvedProperties))
    }

    fn pseudo_declarations(
        &self,
        id: NodeId,
        pseudo: GeneratedPseudo,
        work: &mut usize,
    ) -> Result<Chosen> {
        let mut chosen = Chosen::default();
        let mut order = 0;
        for rule in self.pseudo_rules[pseudo as usize].matching(id) {
            charge(work, 1)?;
            for d in &rule.declarations.entries {
                charge(work, 1)?;
                let context = if rule.host == Some(id) {
                    d.important
                } else {
                    !d.important
                };
                let weight = (d.important, context, false, rule.specificity, order);
                chosen.put(d, weight, rule.base.as_ref());
                order += 1;
            }
        }
        Ok(chosen)
    }

    fn resolve_pseudo(
        &mut self,
        doc: &Document,
        id: NodeId,
        chosen: Chosen,
        work: &mut usize,
    ) -> Result<CascadedStyle> {
        let parent = self.computed_context(doc, id, None)?;
        self.resolve_pseudo_from(doc, id, chosen, work, &parent)
            .map(|(style, _)| style)
    }

    fn resolve_pseudo_from(
        &mut self,
        doc: &Document,
        id: NodeId,
        chosen: Chosen,
        work: &mut usize,
        parent: &CascadedStyle,
    ) -> Result<(CascadedStyle, bool)> {
        let mut independent = true;
        let mut style = resolve_cascade(
            inherited_values(&parent.computed),
            chosen,
            parent,
            parent.computed.root_font.unwrap_or(16.0),
            false,
            self.environment,
            work,
        )?;
        let value = &style.computed.values["content"];
        if value == "normal" {
            style
                .edit_longhands()
                .insert("content".into(), "none".into());
        } else if value != "none" {
            let tokens = rook_css::tokenize(value)?;
            let mut expanded = Vec::new();
            let mut pieces = tokens
                .into_iter()
                .filter(|t| t.kind != rook_css::Kind::Space);
            let mut bytes = 0usize;
            while let Some(mut token) = pieces.next() {
                if matches!(token.kind, rook_css::Kind::Function(_)) {
                    independent = false;
                    let Some(rook_css::Token {
                        kind: rook_css::Kind::Ident(name),
                        ..
                    }) = pieces.next()
                    else {
                        return Err("invalid generated content attribute".into());
                    };
                    pieces.next();
                    let name = if doc.node(id)?.namespace == Namespace::Html {
                        name.to_ascii_lowercase()
                    } else {
                        name
                    };
                    let value = doc.attr_ns(id, "", &name)?.unwrap_or("");
                    charge(work, value.len())?;
                    bytes = bytes.saturating_add(value.len());
                    if bytes > 8192 {
                        return Err("generated content text limit exceeded".into());
                    }
                    token.kind = rook_css::Kind::String(value.into());
                } else if let rook_css::Kind::String(value) = &token.kind {
                    bytes = bytes.saturating_add(value.len());
                    if bytes > 8192 {
                        return Err("generated content text limit exceeded".into());
                    }
                }
                if !expanded.is_empty() {
                    expanded.push(rook_css::Token {
                        kind: rook_css::Kind::Space,
                        start: 0,
                        end: 0,
                    });
                }
                expanded.push(token);
            }
            style
                .edit_longhands()
                .insert("content".into(), rook_css::serialize(&expanded));
        }
        Ok((style, independent))
    }

    fn clear_computed(&mut self) {
        self.cache.clear();
        self.cached_styles.clear();
        self.cached_custom.clear();
        self.cache_bytes = 0;
    }

    fn cascade_inputs(
        &self,
        doc: &Document,
        id: NodeId,
        parent: &Rc<CascadedStyle>,
        root_font: f64,
    ) -> Option<CascadeInputs> {
        let node = doc.node(id).ok()?;
        let Kind::Element(tag) = &node.kind else {
            return None;
        };
        let inline = if self.blocked_style_attributes {
            None
        } else {
            if self.inline_document == Some(doc.identity())
                && self
                    .inline
                    .get(&id)
                    .is_some_and(|(epoch, _)| *epoch == doc.style_epoch(id))
            {
                // Pending CSSOM shorthands can differ from the serialized attribute.
                return None;
            }
            let text = doc
                .attr_ns(id, "", "style")
                .ok()?
                .filter(|value| !value.is_empty());
            if text.is_some_and(|value| value.len() > 1024) {
                return None;
            }
            text
        };
        // These UA defaults consult element attributes or DOM ancestry beyond
        // the inherited style. SVG also supplies presentation attributes.
        if node.namespace != Namespace::Html
            || matches!(
                tag.as_str(),
                "input"
                    | "img"
                    | "iframe"
                    | "table"
                    | "col"
                    | "colgroup"
                    | "ol"
                    | "ul"
                    | "menu"
                    | "dir"
            )
            || (tag == "li" && doc.attr_ns(id, "", "type").ok()?.is_some())
            || self.rules.matching(id).any(|rule| rule.host.is_some())
        {
            return None;
        }
        let table_context = match tag.as_str() {
            "tr" => node.parent,
            "td" | "th" => {
                if doc.attr_ns(id, "", "width").ok()?.is_some()
                    || doc.attr_ns(id, "", "height").ok()?.is_some()
                {
                    return None;
                }
                cell_table(doc, node.parent)
            }
            _ => None,
        };
        Some(CascadeInputs {
            table_context,
            tag: tag.clone(),
            hidden: doc.attr_ns(id, "", "hidden").ok()?.is_some(),
            inline: inline.map(str::to_owned),
            parent: Rc::as_ptr(parent),
            root_font: root_font.to_bits(),
            rules: self.rules.matching(id).map(|r| r.ordinal).collect(),
        })
    }

    fn cache_style(&mut self, id: NodeId, style: &Rc<CascadedStyle>) {
        // Layout may resolve a node already in the CSSOM cache. Keep its
        // original allocation alive until the identity sets are cleared.
        if self.cache.contains_key(&id) {
            return;
        }
        let identity = Rc::as_ptr(style);
        let custom = Rc::as_ptr(&style.custom);
        let mut added = CACHE_ENTRY_BYTES;
        if !self.cached_styles.contains(&identity) {
            added += style.property_bytes();
        }
        if !self.cached_custom.contains(&custom) {
            added += style.custom.retained_bytes();
        }
        if self.cache.len() >= 128 || self.cache_bytes + added > MAX_CACHE_BYTES {
            let full = CACHE_ENTRY_BYTES + style.property_bytes() + style.custom.retained_bytes();
            if full > MAX_CACHE_BYTES {
                return;
            }
            self.clear_computed();
            added = full;
        }
        self.cached_styles.insert(identity);
        self.cached_custom.insert(custom);
        self.cache_bytes += added;
        self.cache.insert(id, style.clone());
    }

    fn computed_context(
        &mut self,
        doc: &Document,
        id: NodeId,
        inherited: Option<Rc<CascadedStyle>>,
    ) -> Result<Rc<CascadedStyle>> {
        self.compute(doc, id, inherited, None)
    }

    fn compute(
        &mut self,
        doc: &Document,
        id: NodeId,
        inherited: Option<Rc<CascadedStyle>>,
        mut layout: Option<&mut LayoutCascade>,
    ) -> Result<Rc<CascadedStyle>> {
        if !matches!(doc.node(id)?.kind, Kind::Element(_)) {
            return Err("CSS style requires an element".into());
        }
        // Entries are installed only for connected elements. A child whose
        // DOM parent already has an entry in this exact flat tree is connected
        // too. Never infer this across a revision, document or environment.
        let parent_connected = layout.as_ref().is_some_and(|cache| {
            self.revision == Some((doc.identity(), doc.revision()))
                && cache.flat.as_ptr() == Rc::as_ptr(&self.flat)
                && doc
                    .node(id)
                    .ok()
                    .and_then(|node| node.parent)
                    .and_then(|parent| cache.nodes.get(parent))
                    .is_some_and(Option::is_some)
        });
        if !parent_connected && !doc.connected(id) {
            return Ok(Rc::<CascadedStyle>::default());
        }
        self.prepare(doc)?;
        if let Some(cache) = layout.as_deref_mut() {
            cache.prepare(&self.flat, doc.len(), &self.signature);
        }
        let virtual_parent = inherited.is_some();
        // Layout normally visits a child immediately after its parent. Keep
        // that first element off the heap and walk only missing ancestors.
        let mut path = Vec::new();
        let mut node = if virtual_parent {
            None
        } else {
            let hit = match &layout {
                Some(cache) => cache.nodes[id].as_ref(),
                None => self.cache.get(&id),
            };
            if let Some(style) = hit {
                return Ok(style.clone());
            }
            self.flat
                .parent(doc, id)?
                .or_else(|| doc.shadow_including_parent(id))
        };
        let mut ancestor = inherited;
        while let Some(id) = node {
            let cached = match &layout {
                Some(cache) => cache.nodes[id].as_ref(),
                None => self.cache.get(&id),
            };
            if let Some(cached) = cached {
                ancestor = Some(cached.clone());
                break;
            }
            if matches!(doc.node(id)?.kind, Kind::Element(_)) {
                path.push(id);
            }
            node = self
                .flat
                .parent(doc, id)?
                .or_else(|| doc.shadow_including_parent(id));
        }
        let mut parent = ancestor.unwrap_or_else(|| {
            layout
                .as_ref()
                .map(|l| l.initial.clone())
                .unwrap_or_default()
        });
        let root_id = doc
            .node(0)?
            .children
            .iter()
            .copied()
            .find(|&id| matches!(doc.node(id).map(|n| &n.kind), Ok(Kind::Element(_))))
            .unwrap_or(1);
        let mut root_font = layout
            .as_ref()
            .and_then(|c| c.nodes.get(root_id)?.as_ref()?.computed.root_font)
            .or_else(|| self.cache.get(&root_id).and_then(|s| s.computed.root_font))
            .or(parent.computed.root_font)
            .unwrap_or(16.0);
        let mut operation_work = 0;
        for id in path.into_iter().rev().chain(std::iter::once(id)) {
            // The initial style owns the root key. Every other parent must
            // have a current node assignment in the layout's intern table.
            let inputs = if layout.as_ref().is_some_and(|cache| {
                if id == root_id {
                    return Rc::ptr_eq(&parent, &cache.initial);
                }
                self.flat
                    .parent(doc, id)
                    .ok()
                    .flatten()
                    .or_else(|| doc.shadow_including_parent(id))
                    .and_then(|p| cache.nodes[p].as_ref())
                    .is_some_and(|p| Rc::ptr_eq(p, &parent))
            }) {
                self.cascade_inputs(doc, id, &parent, root_font)
            } else {
                None
            };
            if let Some(cache) = layout.as_deref_mut()
                && let Some(entry) = inputs.as_ref().and_then(|key| cache.shared.get(key))
            {
                if id == root_id {
                    root_font = entry.computed.root_font.unwrap_or(16.);
                }
                parent = entry.clone();
                cache.nodes[id] = Some(parent.clone());
                // A layout hit already has an owning slot in the revision
                // table. Do not churn the small CSSOM cache for these hits.
                continue;
            }
            let mut chosen = Chosen::default();
            let mut order = 0;
            if doc.node(id)?.namespace == Namespace::Svg {
                for name in [
                    "width",
                    "height",
                    "color",
                    "opacity",
                    "visibility",
                    "display",
                    "font-family",
                    "font-size",
                    "font-style",
                    "font-weight",
                    "pointer-events",
                    "fill",
                    "fill-opacity",
                    "fill-rule",
                    "clip-rule",
                    "clip-path",
                    "mask",
                    "mask-type",
                    "stop-color",
                    "stop-opacity",
                    "stroke",
                    "stroke-opacity",
                    "stroke-width",
                    "stroke-dasharray",
                    "stroke-dashoffset",
                    "stroke-linecap",
                    "stroke-linejoin",
                    "stroke-miterlimit",
                ] {
                    if let Some(raw) = doc.attr_ns(id, "", name)? {
                        let raw = if matches!(name, "width" | "height")
                            && raw.trim().parse::<f64>().is_ok()
                        {
                            format!("{}px", raw.trim())
                        } else {
                            raw.into()
                        };
                        if let Some(value) = rook_css::normalize(name, &rook_css::tokenize(&raw)?)?
                        {
                            chosen.put(
                                &Declaration {
                                    name: name.into(),
                                    value,
                                    important: false,
                                    pending: None,
                                },
                                (false, true, false, (0, 0, 0), 0),
                                None,
                            );
                        }
                    }
                }
                order = 1;
            }
            for rule in self.rules.matching(id) {
                charge(&mut operation_work, 1)?;
                for d in &rule.declarations.entries {
                    charge(&mut operation_work, 1)?;
                    let context = if rule.host == Some(id) {
                        d.important
                    } else {
                        !d.important
                    };
                    let weight = (d.important, context, false, rule.specificity, order);
                    chosen.put(d, weight, rule.base.as_ref());
                    order += 1;
                }
            }
            if !self.blocked_style_attributes
                && matches!(
                    doc.node(id)?.namespace,
                    Namespace::Html | Namespace::Svg | Namespace::MathMl
                )
            {
                for d in self.inline(doc, id)?.entries {
                    charge(&mut operation_work, 1)?;
                    let weight = (d.important, !d.important, true, (0, 0, 0), order);
                    chosen.put(&d, weight, self.asset_base.as_ref());
                    order += 1;
                }
            }
            let values = ua_values(doc, id, &parent.computed);
            let mut resolved = resolve_cascade(
                values,
                chosen,
                &parent,
                root_font,
                id == root_id,
                self.environment,
                &mut operation_work,
            )?;
            if id == root_id {
                root_font = font(&resolved.computed.values);
                resolved.computed.root_font = Some(root_font);
            }
            let mut resolved = Rc::new(resolved);
            if let Some(cache) = layout.as_deref_mut() {
                cache.remember(id, inputs, &mut resolved);
            }
            parent = resolved;
            if !virtual_parent {
                self.cache_style(id, &parent);
            }
        }
        Ok(parent)
    }
}
fn resolved_property(style: &CascadedStyle, name: &str) -> String {
    if name.starts_with("--") {
        return style.custom.values.get(name).cloned().unwrap_or_default();
    }
    let name = name.to_ascii_lowercase();
    if let Some(value) = style.computed.values.get(&name) {
        return value.clone();
    }
    let declarations = Declarations {
        entries: style
            .computed
            .values
            .iter()
            .map(|(key, value)| Declaration {
                name: key.clone(),
                value: if name == "font" && key == "font-weight" && value == "400" {
                    "normal".into()
                } else {
                    value.clone()
                },
                important: false,
                pending: None,
            })
            .collect(),
    };
    declarations.get(&name)
}

fn resolve_cascade(
    mut values: BTreeMap<String, String>,
    chosen: Chosen,
    parent: &CascadedStyle,
    root_font: f64,
    is_root: bool,
    environment: rook_css::Environment,
    work: &mut usize,
) -> Result<CascadedStyle> {
    let custom = custom::cascade(
        &parent.custom,
        chosen.declarations.values().map(|(_, d)| d),
        work,
    )?;
    for (name, (weight, d)) in chosen.declarations {
        if name.starts_with("--") {
            continue;
        }
        let value = if let Some(group) = d.pending {
            custom::substitute(&d.value, &custom.values, work)?
                .and_then(|value| Declarations::parse(&format!("{group}:{value}")).ok())
                .map(|d| d.get(&name))
                .filter(|v| !v.is_empty())
        } else if !weight.2
            && !d
                .value
                .as_bytes()
                .windows(4)
                .any(|w| w.eq_ignore_ascii_case(b"var("))
        {
            // Rule and presentation values have already been normalized.
            // CSSOM overrides and values with variables still need validation here.
            Some(d.value)
        } else {
            custom::substitute(&d.value, &custom.values, work)?
                .and_then(|value| rook_css::tokenize(&value).ok())
                .map(|t| rook_css::normalize(&name, &t))
                .transpose()?
                .flatten()
        };
        let Some(value) = value else {
            apply_wide(&mut values, &name, "unset", &parent.computed);
            continue;
        };
        if matches!(value.as_str(), "initial" | "inherit" | "unset" | "revert") {
            apply_wide(&mut values, &name, &value, &parent.computed);
        } else {
            let value = if name == "mask-image"
                && let Some(base) = &chosen.mask_base
                && let Some(raw) = rook_css::mask_url_value(&value)
                && !raw.is_empty()
                && let Ok(url) = base.join(&raw)
            {
                rook_css::serialize_mask_url(url.as_str())
            } else {
                value
            };
            values.insert(name, value);
        }
    }
    let line_height_number = values["line-height"].parse::<f64>().ok();
    let paint_current = [
        values["fill"] == "currentcolor",
        values["stroke"] == "currentcolor",
    ];
    compute_values(
        &mut values,
        &parent.computed,
        root_font,
        is_root,
        environment,
    );
    if parent
        .computed
        .values
        .get("display")
        .is_some_and(|display| {
            matches!(
                display.as_str(),
                "flex" | "inline-flex" | "grid" | "inline-grid"
            )
        })
        && rook_css::table_display_is_internal(&values["display"])
    {
        values.insert("display".into(), "block".into());
    }
    Ok(CascadedStyle {
        longhand_hash: Default::default(),
        computed: StyleData {
            values: Rc::new(values),
            line_height_number,
            paint_current,
            root_font: Some(root_font),
        },
        custom,
    })
}

fn inherited(name: &str) -> bool {
    rook_css::inherited(name)
}
fn initial(name: &str) -> String {
    rook_css::property_defaults()
        .find(|(property, _, _)| *property == name)
        .map(|(_, value, _)| value.into())
        .unwrap_or_default()
}
fn apply_wide(
    values: &mut BTreeMap<String, String>,
    name: &str,
    value: &str,
    parent: &SharedComputed,
) {
    // There is only one winning declaration per property. Until that entry is
    // applied, `values` still contains its UA/inherited value.
    if value == "revert" {
        values.entry(name.into()).or_insert_with(|| initial(name));
        return;
    }
    if let Some(index) = ["fill", "stroke"].iter().position(|n| *n == name)
        && parent.paint_current[index]
        && matches!(value, "inherit" | "unset")
    {
        values.insert(name.into(), "currentcolor".into());
        return;
    }
    if name == "line-height"
        && (value == "inherit" || value == "unset")
        && let Some(n) = parent.line_height_number
    {
        values.insert(name.into(), rook_css::number(n));
        return;
    }
    let value = match value {
        "inherit" => parent
            .values
            .get(name)
            .cloned()
            .unwrap_or_else(|| initial(name)),
        "unset" if inherited(name) => parent
            .values
            .get(name)
            .cloned()
            .unwrap_or_else(|| initial(name)),
        _ => initial(name),
    };
    values.insert(name.into(), value);
}
fn inherited_values(parent: &SharedComputed) -> BTreeMap<String, String> {
    type Property = (&'static str, &'static str, bool);
    static SORTED: std::sync::OnceLock<Vec<Property>> = std::sync::OnceLock::new();
    let mut out: BTreeMap<String, String> = SORTED
        .get_or_init(|| {
            let mut props: Vec<_> = rook_css::property_defaults().collect();
            props.sort_by_key(|p| p.0);
            props
        })
        .iter()
        .copied()
        .map(|(name, initial, inherited)| {
            let value = if inherited {
                parent.values.get(name).map_or(initial, String::as_str)
            } else {
                initial
            };
            (name.into(), value.into())
        })
        .collect();
    for (i, name) in ["fill", "stroke"].iter().enumerate() {
        if parent.paint_current[i] {
            out.insert((*name).into(), "currentcolor".into());
        }
    }
    if let Some(n) = parent.line_height_number {
        out.insert("line-height".into(), rook_css::number(n));
    }
    out
}
fn cell_table(doc: &Document, row: Option<NodeId>) -> Option<NodeId> {
    let ancestor = doc.node(row?).ok()?.parent?;
    if doc.is_html(ancestor, "table") {
        Some(ancestor)
    } else {
        doc.node(ancestor)
            .ok()?
            .parent
            .filter(|t| doc.is_html(*t, "table"))
    }
}

fn ua_values(doc: &Document, id: NodeId, parent: &SharedComputed) -> BTreeMap<String, String> {
    let mut out = inherited_values(parent);
    let Ok(node) = doc.node(id) else {
        return out;
    };
    let Kind::Element(tag) = &node.kind else {
        return out;
    };
    if node.namespace == Namespace::Svg && tag == "svg" {
        out.insert("overflow-x".into(), "hidden".into());
        out.insert("overflow-y".into(), "hidden".into());
    }
    if node.namespace != Namespace::Html {
        return out;
    }
    let display = match tag.as_str() {
        "slot" => "contents",
        "html" | "body" | "div" | "p" | "section" | "article" | "header" | "footer" | "nav"
        | "main" | "aside" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "menu"
        | "dir" | "pre" | "form" | "blockquote" | "hr" | "dl" | "dt" | "dd" | "address"
        | "figure" | "figcaption" => "block",
        "head" | "style" | "script" | "title" | "meta" | "link" | "template" => "none",
        "li" => "list-item",
        "table" => "table",
        "tr" => "table-row",
        "td" | "th" => "table-cell",
        "tbody" => "table-row-group",
        "thead" => "table-header-group",
        "tfoot" => "table-footer-group",
        "col" => "table-column",
        "colgroup" => "table-column-group",
        "caption" => "table-caption",
        "button" | "input" | "select" | "textarea" => "inline-block",
        _ => "inline",
    };
    out.insert("display".into(), display.into());
    if doc.attr_ns(id, "", "hidden").ok().flatten().is_some() {
        out.insert("display".into(), "none".into());
    }
    if tag == "input" && doc.input_type(id) == "hidden" {
        out.insert("display".into(), "none".into());
    }
    if tag == "img" {
        for name in ["width", "height"] {
            if let Some(v) = doc
                .attr_ns(id, "", name)
                .ok()
                .flatten()
                .and_then(|s| s.trim().parse::<u32>().ok())
            {
                out.insert(name.into(), format!("{v}px"));
            }
        }
    }
    if tag == "iframe" {
        for name in ["width", "height"] {
            if let Some(value) = doc
                .attr_ns(id, "", name)
                .ok()
                .flatten()
                .and_then(html_dimension)
            {
                out.insert(name.into(), value);
            }
        }
        let framed = doc
            .attr_ns(id, "", "frameborder")
            .ok()
            .flatten()
            .is_none_or(|raw| {
                let text = raw.trim_start_matches([' ', '\t', '\n', '\r', '\x0c']);
                text.strip_prefix(['+', '-'])
                    .unwrap_or(text)
                    .bytes()
                    .take_while(u8::is_ascii_digit)
                    .any(|digit| digit != b'0')
            });
        for side in ["top", "right", "bottom", "left"] {
            out.insert(format!("border-{side}-style"), "inset".into());
            out.insert(
                format!("border-{side}-width"),
                if framed { "2px" } else { "0px" }.into(),
            );
        }
    }
    if matches!(tag.as_str(), "table" | "colgroup" | "col" | "td" | "th") {
        for name in ["width", "height"] {
            if let Some(value) = doc
                .attr_ns(id, "", name)
                .ok()
                .flatten()
                .and_then(html_dimension)
            {
                out.insert(name.into(), value);
            }
        }
    }
    match tag.as_str() {
        "table" => {
            out.insert("box-sizing".into(), "border-box".into());
            let space = doc
                .attr_ns(id, "", "cellspacing")
                .ok()
                .flatten()
                .and_then(html_dimension)
                .filter(|v| v.ends_with("px"));
            out.insert(
                "border-spacing".into(),
                space.unwrap_or_else(|| "2px".into()),
            );
            out.insert("border-collapse".into(), "separate".into());
        }
        "caption" => {
            out.insert("text-align".into(), "center".into());
        }
        "thead" | "tbody" | "tfoot" => {
            out.insert("vertical-align".into(), "middle".into());
        }
        "tr" | "td" | "th" => {
            let alignment = parent
                .values
                .get("vertical-align")
                .map(String::as_str)
                .unwrap_or("middle");
            let row_under_table =
                tag == "tr" && node.parent.is_some_and(|p| doc.is_html(p, "table"));
            out.insert(
                "vertical-align".into(),
                if row_under_table { "middle" } else { alignment }.into(),
            );
            if tag != "tr" {
                let table = cell_table(doc, node.parent);
                let pad = table
                    .and_then(|t| doc.attr_ns(t, "", "cellpadding").ok().flatten())
                    .and_then(html_dimension)
                    .filter(|v| v.ends_with("px"))
                    .unwrap_or_else(|| "1px".into());
                for name in [
                    "padding-top",
                    "padding-right",
                    "padding-bottom",
                    "padding-left",
                ] {
                    out.insert(name.into(), pad.clone());
                }
                if tag == "th" {
                    out.insert("font-weight".into(), "bold".into());
                    if out["text-align"] == "start" {
                        out.insert("text-align".into(), "center".into());
                    }
                }
            }
        }
        _ => {}
    }
    if tag == "body" {
        for side in ["top", "right", "bottom", "left"] {
            out.insert(format!("margin-{side}"), "8px".into());
        }
    }
    if matches!(tag.as_str(), "p" | "dl" | "ul" | "ol" | "menu" | "dir") {
        out.insert("margin-top".into(), "1em".into());
        out.insert("margin-bottom".into(), "1em".into());
    }
    if matches!(tag.as_str(), "ul" | "ol" | "menu" | "dir") {
        out.insert("padding-left".into(), "40px".into());
        let mut ancestor = node.parent;
        let mut depth = 0;
        let mut nested = false;
        while let Some(parent) = ancestor {
            if ["ul", "ol", "menu", "dir"]
                .iter()
                .any(|tag| doc.is_html(parent, tag))
            {
                depth += 1;
                nested = true;
            }
            nested |= doc.is_html(parent, "dl");
            if depth == 2 {
                break;
            }
            ancestor = doc.node(parent).ok().and_then(|parent| parent.parent);
        }
        let marker = match (tag.as_str(), depth) {
            ("ol", _) => "decimal",
            (_, 0) => "disc",
            (_, 1) => "circle",
            _ => "square",
        };
        out.insert("list-style-type".into(), marker.into());
        if nested {
            out.insert("margin-top".into(), "0px".into());
            out.insert("margin-bottom".into(), "0px".into());
        }
    }
    if matches!(tag.as_str(), "li" | "ol" | "ul")
        && let Some(marker) = doc.attr_ns(id, "", "type").ok().flatten()
    {
        let kind = match (tag.as_str(), marker) {
            ("ol" | "li", "1") => Some("decimal"),
            ("ol" | "li", "a") => Some("lower-alpha"),
            ("ol" | "li", "A") => Some("upper-alpha"),
            ("ol" | "li", "i") => Some("lower-roman"),
            ("ol" | "li", "I") => Some("upper-roman"),
            ("ul" | "li", _) => ["none", "disc", "circle", "square"]
                .into_iter()
                .find(|kind| kind.eq_ignore_ascii_case(marker)),
            _ => None,
        };
        if let Some(kind) = kind {
            out.insert("list-style-type".into(), kind.into());
        }
    }
    if tag == "dd" {
        out.insert("margin-left".into(), "40px".into());
    }
    let heading = match tag.as_str() {
        "h1" => Some(("2em", "0.67em")),
        "h2" => Some(("1.5em", "0.83em")),
        "h3" => Some(("1.17em", "1em")),
        "h4" => Some(("1em", "1.33em")),
        "h5" => Some(("0.83em", "1.67em")),
        "h6" => Some(("0.67em", "2.33em")),
        _ => None,
    };
    if let Some((size, margin)) = heading {
        out.insert("font-size".into(), size.into());
        out.insert("font-weight".into(), "bold".into());
        out.insert("margin-top".into(), margin.into());
        out.insert("margin-bottom".into(), margin.into());
    }
    if matches!(tag.as_str(), "b" | "strong") {
        out.insert("font-weight".into(), "bolder".into());
    }
    if matches!(tag.as_str(), "i" | "em") {
        out.insert("font-style".into(), "italic".into());
    }
    if tag == "pre" {
        out.insert("white-space".into(), "pre".into());
        out.insert("font-family".into(), "monospace".into());
    }
    out
}
fn html_dimension(text: &str) -> Option<String> {
    let text = text.trim_start_matches([' ', '\t', '\n', '\r', '\x0c']);
    let integer = text.bytes().take_while(u8::is_ascii_digit).count();
    if integer == 0 {
        return None;
    }
    let end = text[integer..]
        .strip_prefix('.')
        .map_or(integer, |fraction| {
            integer + 1 + fraction.bytes().take_while(u8::is_ascii_digit).count()
        });
    let amount = text[..end].parse::<f64>().ok().filter(|n| *n <= 1e12)?;
    let unit = if text[end..].starts_with('%') {
        "%"
    } else {
        "px"
    };
    Some(format!("{}{unit}", rook_css::number(amount)))
}
fn font(values: &BTreeMap<String, String>) -> f64 {
    values
        .get("font-size")
        .and_then(|v| v.strip_suffix("px"))
        .and_then(|v| v.parse().ok())
        .unwrap_or(16.0)
}

fn compute_length_longhand(
    value: &mut String,
    font: f64,
    root: f64,
    base: Option<f64>,
    environment: rook_css::Environment,
) {
    if matches!(value.as_str(), "auto" | "none" | "normal" | "0px") {
        return;
    }
    // A canonical integer in px is already resolved. Limit this fast path to
    // exact integers in the numeric range accepted by the CSS evaluator.
    if let Some(amount) = value.strip_suffix("px") {
        let digits = amount.strip_prefix('-').unwrap_or(amount);
        if !digits.is_empty()
            && digits.len() <= 12
            && !digits.starts_with('0')
            && digits.bytes().all(|b| b.is_ascii_digit())
        {
            return;
        }
    }
    *value = rook_css::computed_length_environment(value, font, root, base, environment);
}

fn compute_values(
    values: &mut BTreeMap<String, String>,
    parent: &SharedComputed,
    root: f64,
    is_root: bool,
    environment: rook_css::Environment,
) {
    let parent_font = font(&parent.values);
    let size = values.get_mut("font-size").unwrap();
    match size.as_str() {
        "xx-small" => *size = "9px".into(),
        "x-small" => *size = "10px".into(),
        "small" => *size = "13px".into(),
        "medium" => *size = "16px".into(),
        "large" => *size = "18px".into(),
        "x-large" => *size = "24px".into(),
        "xx-large" => *size = "32px".into(),
        "xxx-large" => *size = "48px".into(),
        "smaller" => *size = format!("{}px", rook_css::number(parent_font / 1.2)),
        "larger" => *size = format!("{}px", rook_css::number(parent_font * 1.2)),
        _ => compute_length_longhand(
            size,
            parent_font,
            if is_root { 16.0 } else { root },
            Some(parent_font),
            environment,
        ),
    };
    let font = font(values);
    let root = if is_root { font } else { root };
    let parent_color = parent
        .values
        .get("color")
        .map(String::as_str)
        .unwrap_or("rgb(0, 0, 0)");
    let color = rook_css::computed_color(&values["color"], parent_color);
    values.insert("color".into(), color.clone());
    for (name, value) in values.iter_mut() {
        if name.starts_with("--") || name == "font-size" || name == "color" {
            continue;
        }
        if matches!(name.as_str(), "fill" | "stroke") && value != "none" {
            *value = rook_css::computed_color(value, &color);
            continue;
        }
        if name.ends_with("-color") {
            *value = rook_css::computed_color(value, &color);
            continue;
        }
        if matches!(
            name.as_str(),
            "opacity" | "fill-opacity" | "stroke-opacity" | "stop-opacity"
        ) {
            if let Ok(n) = value.parse::<f64>() {
                *value = rook_css::number(n.clamp(0.0, 1.0));
            }
            continue;
        }
        if matches!(
            name.as_str(),
            "grid-template-columns" | "grid-template-rows" | "grid-auto-columns" | "grid-auto-rows"
        ) {
            if !matches!(value.as_str(), "auto" | "none") {
                *value = rook_css::computed_grid_tracks(value, font, root, environment);
            }
            continue;
        }
        if name == "font-style" {
            *value = rook_css::computed_font_style(value);
            continue;
        }
        if matches!(
            name.as_str(),
            "font-variant-ligatures" | "font-variant-numeric" | "font-variant-east-asian"
        ) {
            *value = rook_css::computed_font_variant(name, value);
            continue;
        }
        if name == "font-feature-settings" && value != "normal" {
            *value = rook_css::computed_font_features(value);
            continue;
        }
        if name == "font-stretch" {
            let stretch = rook_css::stretch_percent(value);
            if stretch != value.as_str() {
                *value = stretch.into();
            }
            continue;
        }
        if name == "font-variation-settings" && value != "normal" {
            *value = rook_css::computed_font_variations(value);
            continue;
        }
        if name == "font-weight" {
            if !matches!(value.as_str(), "normal" | "bold" | "bolder" | "lighter") {
                continue;
            }
            let p = parent
                .values
                .get(name)
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(400.0);
            *value = match value.as_str() {
                "normal" => "400".into(),
                "bold" => "700".into(),
                "bolder" => if p < 350.0 {
                    "400"
                } else if p < 550.0 {
                    "700"
                } else {
                    "900"
                }
                .into(),
                "lighter" => if p < 550.0 {
                    "100"
                } else if p < 750.0 {
                    "400"
                } else {
                    "700"
                }
                .into(),
                _ => value.clone(),
            };
            continue;
        }
        if name == "line-height" {
            if let Ok(n) = value.parse::<f64>() {
                *value = format!("{}px", rook_css::number(n * font));
            } else {
                compute_length_longhand(value, font, root, Some(font), environment);
            }
            continue;
        }
        if name == "border-spacing" && value != "0px" {
            let x = value
                .split_ascii_whitespace()
                .map(|part| {
                    rook_css::computed_length_environment(part, font, root, None, environment)
                })
                .collect::<Vec<_>>();
            *value = x.join(" ");
            continue;
        }
        if name == "stroke-dasharray" && value != "none" {
            *value = value
                .split(',')
                .map(|part| {
                    rook_css::computed_length_environment(
                        part.trim(),
                        font,
                        root,
                        None,
                        environment,
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            continue;
        }
        if matches!(
            name.as_str(),
            "stroke-width"
                | "stroke-dashoffset"
                | "width"
                | "height"
                | "min-width"
                | "min-height"
                | "max-width"
                | "max-height"
                | "top"
                | "right"
                | "bottom"
                | "left"
                | "flex-basis"
                | "row-gap"
                | "column-gap"
        ) || name.starts_with("margin-")
            || name.starts_with("padding-")
        {
            compute_length_longhand(value, font, root, None, environment);
        }
    }
    for (style, width) in [
        ("border-top-style", "border-top-width"),
        ("border-right-style", "border-right-width"),
        ("border-bottom-style", "border-bottom-width"),
        ("border-left-style", "border-left-width"),
    ] {
        let suppressed = matches!(values[style].as_str(), "none" | "hidden");
        let width = values.get_mut(width).unwrap();
        let pixels = if suppressed {
            Some("0px")
        } else {
            match width.as_str() {
                "thin" => Some("1px"),
                "medium" => Some("3px"),
                "thick" => Some("5px"),
                _ => None,
            }
        };
        if let Some(pixels) = pixels {
            width.clear();
            width.push_str(pixels);
        } else {
            compute_length_longhand(width, font, root, None, environment);
        }
    }
    // Blockification and paired overflow computed values do not require layout.
    if matches!(values["position"].as_str(), "absolute" | "fixed")
        || is_root
        || matches!(
            parent.values.get("display").map(String::as_str),
            Some("flex" | "inline-flex" | "grid" | "inline-grid")
        )
    {
        let d = match values["display"].as_str() {
            "inline" | "inline-block" => "block",
            "inline-flex" => "flex",
            "inline-grid" => "grid",
            "inline-table" => "table",
            _ => "",
        };
        if !d.is_empty() {
            values.insert("display".into(), d.into());
        }
    }
    if !matches!(values["overflow-x"].as_str(), "visible" | "clip")
        || !matches!(values["overflow-y"].as_str(), "visible" | "clip")
    {
        for n in ["overflow-x", "overflow-y"] {
            let v = match values[n].as_str() {
                "visible" => Some("auto"),
                _ => None,
            };
            if let Some(v) = v {
                values.insert(n.into(), v.into());
            }
        }
    }
}

#[cfg(test)]
mod longhand_keys {
    use super::*;

    #[test]
    fn editing_generated_content_preserves_the_previous_key() {
        let mut a = CascadedStyle::default();
        a.edit_longhands().insert("content".into(), "before".into());
        let before = ResolvedProperties(Rc::new(a.clone())).longhand_key();
        assert_eq!(a.hash_longhands(), before.hash);
        let mut b = a.clone();
        a.edit_longhands().insert("content".into(), "after".into());
        let after = ResolvedProperties(Rc::new(a)).longhand_key();
        assert!(before != after);
        assert_eq!(before.values["content"], "before");
        b.edit_longhands().insert("content".into(), "after".into());
        assert!(after == ResolvedProperties(Rc::new(b)).longhand_key());
        let collision = LonghandKey {
            values: before.values,
            hash: after.hash,
        };
        assert!(collision != after);
    }
}
