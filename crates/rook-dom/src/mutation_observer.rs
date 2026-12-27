use crate::{Attribute, Document, Kind, Node, NodeId, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const MAX_OBSERVERS: u32 = 512;
const MAX_REGISTRATIONS: usize = 256;
const MAX_TRANSIENTS: usize = 1024;
const MAX_QUEUE_BYTES: usize = 192 * 1024;
const MAX_WORK: usize = 1_000_000;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ObserverOptions {
    child_list: bool,
    attributes: bool,
    character_data: bool,
    subtree: bool,
    attribute_old_value: bool,
    character_data_old_value: bool,
    attribute_filter: Option<Vec<String>>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MutationRecord {
    #[serde(rename = "type")]
    kind: &'static str,
    target: NodeId,
    added_nodes: Vec<NodeId>,
    removed_nodes: Vec<NodeId>,
    previous_sibling: Option<NodeId>,
    next_sibling: Option<NodeId>,
    attribute_name: Option<String>,
    attribute_namespace: Option<String>,
    old_value: Option<String>,
}

#[derive(Clone, Copy)]
enum Change<'a> {
    Children(&'a [NodeId], &'a [NodeId], Option<NodeId>, Option<NodeId>),
    Attribute(&'a str, Option<&'a str>, Option<&'a str>),
    Data(&'a str),
}

impl Change<'_> {
    fn wants_old_value(self, options: &ObserverOptions) -> Option<bool> {
        match self {
            Self::Children(..) => options.child_list.then_some(false),
            Self::Attribute(name, namespace, _) => (options.attributes
                && options.attribute_filter.as_ref().is_none_or(|filter| {
                    namespace.is_none() && filter.iter().any(|item| item == name)
                }))
            .then_some(options.attribute_old_value),
            Self::Data(_) => options
                .character_data
                .then_some(options.character_data_old_value),
        }
    }

    fn bytes(self, old_value: bool) -> usize {
        fn escaped(value: &str) -> usize {
            value
                .bytes()
                .map(|byte| match byte {
                    0..=31 => 6,
                    b'"' | b'\\' => 2,
                    _ => 1,
                })
                .sum()
        }
        192 + match self {
            Self::Children(added, removed, _, _) => (added.len() + removed.len()) * 6,
            Self::Attribute(name, namespace, old) => {
                escaped(name)
                    + namespace.map_or(0, escaped)
                    + if old_value { old.map_or(0, escaped) } else { 0 }
            }
            Self::Data(old) => {
                if old_value {
                    escaped(old)
                } else {
                    0
                }
            }
        }
    }

    fn record(self, target: NodeId, include_old: bool) -> MutationRecord {
        let mut record = MutationRecord {
            target,
            ..Default::default()
        };
        match self {
            Self::Children(added, removed, previous, next) => {
                record.kind = "childList";
                record.added_nodes = added.to_vec();
                record.removed_nodes = removed.to_vec();
                record.previous_sibling = previous;
                record.next_sibling = next;
            }
            Self::Attribute(name, namespace, old) => {
                record.kind = "attributes";
                record.attribute_name = Some(name.into());
                record.attribute_namespace = namespace.map(str::to_owned);
                record.old_value = old.filter(|_| include_old).map(str::to_owned);
            }
            Self::Data(old) => {
                record.kind = "characterData";
                record.old_value = include_old.then(|| old.into());
            }
        }
        record
    }
}

#[derive(Debug, Clone, Copy)]
struct Transient {
    target: NodeId,
    source: NodeId,
    observer: u32,
}

#[derive(Debug, Default)]
pub struct MutationObservers {
    next: u32,
    registrations: BTreeMap<NodeId, BTreeMap<u32, ObserverOptions>>,
    transients: Vec<Transient>,
    records: BTreeMap<u32, Vec<(usize, MutationRecord)>>,
    pending: BTreeSet<u32>,
    bytes: usize,
    work: usize,
    scheduled: bool,
    exceeded: bool,
}

pub(super) struct ObserverCheckpoint {
    record_lengths: BTreeMap<u32, usize>,
    transients: usize,
    pending: BTreeSet<u32>,
    bytes: usize,
    exceeded: bool,
}

impl MutationObservers {
    pub fn create(&mut self) -> Result<u32> {
        if self.next == MAX_OBSERVERS {
            return Err("MutationObserver lifetime limit exceeded".into());
        }
        self.next += 1;
        Ok(self.next)
    }

    fn validate(&self, id: u32) -> Result<()> {
        if id == 0 || id > self.next {
            return Err("invalid native mutation observer".into());
        }
        Ok(())
    }

    pub fn observe(&mut self, id: u32, target: NodeId, options: ObserverOptions) -> Result<()> {
        self.validate(id)?;
        if !(options.child_list || options.attributes || options.character_data)
            || !options.attributes
                && (options.attribute_old_value || options.attribute_filter.is_some())
            || !options.character_data && options.character_data_old_value
        {
            return Err("TypeError: invalid mutation observer options".into());
        }
        if options
            .attribute_filter
            .as_ref()
            .is_some_and(|filter| filter.len() > 64 || filter.iter().any(|name| name.len() > 1024))
        {
            return Err("MutationObserver attribute filter limit exceeded".into());
        }
        let already_registered = self
            .registrations
            .get(&target)
            .is_some_and(|group| group.contains_key(&id));
        if !already_registered
            && self
                .registrations
                .values()
                .map(BTreeMap::len)
                .sum::<usize>()
                == MAX_REGISTRATIONS
        {
            return Err("MutationObserver registration limit exceeded".into());
        }
        self.transients
            .retain(|entry| entry.observer != id || entry.source != target);
        self.registrations
            .entry(target)
            .or_default()
            .insert(id, options);
        Ok(())
    }

    pub fn disconnect(&mut self, id: u32) -> Result<()> {
        self.validate(id)?;
        self.registrations.retain(|_, group| {
            group.remove(&id);
            !group.is_empty()
        });
        self.pending.remove(&id);
        self.take(id, true)?;
        Ok(())
    }

    pub fn take(&mut self, id: u32, delivering: bool) -> Result<Vec<MutationRecord>> {
        self.validate(id)?;
        if delivering {
            self.transients.retain(|entry| entry.observer != id);
        }
        Ok(self
            .records
            .remove(&id)
            .into_iter()
            .flatten()
            .map(|(bytes, record)| {
                self.bytes -= bytes;
                record
            })
            .collect())
    }

    pub fn request_delivery(&mut self) -> Result<bool> {
        if self.exceeded {
            return Err("MutationObserver mutation work or queue limit exceeded".into());
        }
        if self.scheduled || self.pending.is_empty() {
            return Ok(false);
        }
        self.scheduled = true;
        Ok(true)
    }

    pub fn begin_delivery(&mut self) -> BTreeSet<u32> {
        self.scheduled = false;
        self.work = 0;
        std::mem::take(&mut self.pending)
    }

    pub(super) fn checkpoint(&self) -> ObserverCheckpoint {
        ObserverCheckpoint {
            record_lengths: self
                .records
                .iter()
                .map(|(&id, records)| (id, records.len()))
                .collect(),
            transients: self.transients.len(),
            pending: self.pending.clone(),
            bytes: self.bytes,
            exceeded: self.exceeded,
        }
    }

    pub(super) fn rollback(&mut self, checkpoint: ObserverCheckpoint) {
        self.records.retain(|id, records| {
            records.truncate(checkpoint.record_lengths.get(id).copied().unwrap_or(0));
            !records.is_empty()
        });
        self.transients.truncate(checkpoint.transients);
        self.pending = checkpoint.pending;
        self.bytes = checkpoint.bytes;
        self.exceeded = checkpoint.exceeded;
    }

    fn active(&self) -> bool {
        !self.exceeded && !self.registrations.is_empty()
    }

    fn interested(
        &mut self,
        nodes: &[Node],
        target: NodeId,
        mut select: impl FnMut(NodeId, u32, &ObserverOptions),
    ) {
        let mut ancestor = Some(target);
        while let Some(node) = ancestor {
            // A shadow host is outside this DOM tree. Only follow ordinary parents.
            ancestor = nodes[node].parent;
            let registered = self.registrations.get(&node);
            self.work += 1 + registered.map_or(0, BTreeMap::len) + self.transients.len();
            if self.work > MAX_WORK {
                self.exceeded = true;
                return;
            }
            if let Some(group) = registered {
                for (&id, options) in group {
                    if node == target || options.subtree {
                        select(node, id, options);
                    }
                }
            }
            for entry in self.transients.iter().filter(|entry| entry.target == node) {
                let options = &self.registrations[&entry.source][&entry.observer];
                select(entry.source, entry.observer, options);
            }
        }
    }

    fn queue(&mut self, nodes: &[Node], target: NodeId, change: Change<'_>) {
        let mut observers = BTreeMap::new();
        self.interested(nodes, target, |_, id, options| {
            if let Some(old) = change.wants_old_value(options) {
                *observers.entry(id).or_insert(false) |= old;
            }
        });
        if self.exceeded {
            return;
        }
        let sizes = [
            change.bytes(false),
            if observers.values().any(|&old| old) {
                change.bytes(true)
            } else {
                0
            },
        ];
        for (id, include_old) in observers {
            let bytes = sizes[usize::from(include_old)];
            if self.bytes + bytes > MAX_QUEUE_BYTES {
                self.exceeded = true;
                return;
            }
            self.bytes += bytes;
            self.pending.insert(id);
            self.records
                .entry(id)
                .or_default()
                .push((bytes, change.record(target, include_old)));
        }
    }
}

impl Document {
    pub fn mutation_observers(&mut self) -> &mut MutationObservers {
        self.mutation_observers.get_or_insert_with(Box::default)
    }

    pub fn schedule_mutation_delivery(&mut self) -> Result<bool> {
        self.mutation_observers
            .as_mut()
            .map_or(Ok(false), |state| state.request_delivery())
    }

    pub fn finish_mutation_checkpoint(&mut self) {
        if let Some(state) = self.mutation_observers.as_mut() {
            state.work = 0;
        }
    }

    pub(super) fn observe_tree_change(
        &mut self,
        target: NodeId,
        added: &[NodeId],
        removed: &[NodeId],
        previous: Option<NodeId>,
        next: Option<NodeId>,
    ) {
        if let Some(state) = self
            .mutation_observers
            .as_mut()
            .filter(|state| state.active())
            && (!added.is_empty() || !removed.is_empty())
        {
            state.queue(
                &self.nodes,
                target,
                Change::Children(added, removed, previous, next),
            );
        }
    }

    pub(super) fn retain_subtree_observers(&mut self, parent: NodeId, target: NodeId) {
        let Some(state) = self
            .mutation_observers
            .as_mut()
            .filter(|state| state.active())
        else {
            return;
        };
        let mut sources = BTreeSet::new();
        state.interested(&self.nodes, parent, |source, observer, options| {
            if options.subtree {
                sources.insert((source, observer));
            }
        });
        for (source, observer) in sources {
            if state.exceeded {
                break;
            }
            if state.transients.iter().any(|entry| {
                entry.target == target && entry.source == source && entry.observer == observer
            }) {
                continue;
            }
            if state.transients.len() == MAX_TRANSIENTS {
                state.exceeded = true;
                break;
            }
            state.transients.push(Transient {
                target,
                source,
                observer,
            });
            state.pending.insert(observer);
        }
    }

    pub(super) fn observe_attribute(
        &mut self,
        target: NodeId,
        existing: Option<usize>,
        new: Option<&Attribute>,
    ) {
        let Some(state) = self
            .mutation_observers
            .as_mut()
            .filter(|state| state.active())
        else {
            return;
        };
        let old = existing.map(|index| &self.nodes[target].attributes.entries[index]);
        if let Some(attribute) = old.or(new) {
            state.queue(
                &self.nodes,
                target,
                Change::Attribute(
                    &attribute.local,
                    attribute.namespace.uri(),
                    old.map(|attr| attr.value.as_str()),
                ),
            );
        }
    }

    pub(super) fn observe_character_data(&mut self, target: NodeId) {
        let Some(state) = self
            .mutation_observers
            .as_mut()
            .filter(|state| state.active())
        else {
            return;
        };
        let old = match &self.nodes[target].kind {
            Kind::Text(text) | Kind::Comment(text) => text,
            Kind::ProcessingInstruction(data) => &data.1,
            _ => return,
        };
        state.queue(&self.nodes, target, Change::Data(old));
    }
}
