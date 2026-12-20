//! Session-local document entries owned by the trusted agent broker.
use rook_protocol::HistoryScroll;
use serde_json::{Value, json};
use std::collections::VecDeque;

pub(crate) const MAX_DOCUMENT_ENTRIES: usize = 64;

pub(crate) enum Entry {
    Get {
        url: String,
        scroll: Option<HistoryScroll>,
    },
    Unavailable,
}

impl Entry {
    pub(crate) fn fetched(url: &str, get: bool) -> Self {
        if get && url.len() <= 4096 {
            Self::Get {
                url: url.into(),
                scroll: None,
            }
        } else {
            Self::Unavailable
        }
    }
}

pub(crate) struct Traversal {
    pub index: usize,
    pub url: String,
    pub scroll: Option<HistoryScroll>,
}

#[derive(Default)]
pub(crate) struct NavigationHistory {
    entries: VecDeque<Entry>,
    current: Option<usize>,
}

impl NavigationHistory {
    pub(crate) fn target(&self, delta: i32) -> Result<Traversal, String> {
        let limit = MAX_DOCUMENT_ENTRIES as i32 - 1;
        if delta == 0 || !(-limit..=limit).contains(&delta) {
            return Err(format!(
                "history delta must be nonzero and within -{limit}..{limit}"
            ));
        }
        let index = self
            .current
            .and_then(|current| current.checked_add_signed(delta as isize))
            .ok_or("history delta is outside the retained entries")?;
        let entry = self
            .entries
            .get(index)
            .ok_or("history delta is outside the retained entries")?;
        match entry {
            Entry::Get { url, scroll } => Ok(Traversal {
                index,
                url: url.clone(),
                scroll: *scroll,
            }),
            Entry::Unavailable => Err("history entry cannot be reopened by GET".into()),
        }
    }

    pub(crate) fn save_scroll(&mut self, offset: Option<HistoryScroll>) {
        if let Some(Entry::Get { scroll, .. }) =
            self.current.and_then(|index| self.entries.get_mut(index))
        {
            *scroll = offset.filter(|offset| offset.is_valid());
        }
    }

    pub(crate) fn commit(&mut self, entry: Entry, traversed_index: Option<usize>) {
        if let Some(index) = traversed_index {
            self.entries[index] = entry;
            self.current = Some(index);
            return;
        }
        self.entries
            .truncate(self.current.map_or(0, |index| index + 1));
        if self.entries.len() == MAX_DOCUMENT_ENTRIES {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
        self.current = Some(self.entries.len() - 1);
    }

    pub(crate) fn state(&self) -> Value {
        let mut available_deltas = Vec::new();
        if let Some(current) = self.current {
            for (index, entry) in self.entries.iter().enumerate() {
                if index != current && matches!(entry, Entry::Get { .. }) {
                    available_deltas.push(index as i32 - current as i32);
                }
            }
        }
        json!({"length":self.entries.len(), "index":self.current, "available_deltas":available_deltas})
    }
}
