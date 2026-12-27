//! Reuse syntax across revisions and structural matches during one scope's
//! preparation. Cascade order, source URLs and work charges stay per rule.
use super::*;
use crate::selector::{CssSelector, charge_style_match};

const CAP: usize = 1024 * 1024;
type Parsed = (String, Vec<CssSelector>, Rc<Declarations>);

#[derive(Default)]
pub(super) struct SheetCache {
    // Styles clears this table on document or media environment changes.
    sources: FastHashMap<String, Vec<Option<Parsed>>>,
    bytes: usize,
}

fn charge_rule(total: &mut usize) -> Result<()> {
    *total += 1;
    if *total > rook_css::MAX_RULES {
        return Err("CSS document rule count limit exceeded".into());
    }
    Ok(())
}

fn retained((source, selectors, decl): &Parsed) -> usize {
    source.capacity()
        + selectors.capacity() * size_of::<CssSelector>()
        + selectors.iter().map(CssSelector::heap_bytes).sum::<usize>()
        + size_of::<Declarations>()
        + 32
        + decl.entries.capacity() * size_of::<Declaration>()
        + decl
            .entries
            .iter()
            .map(|d| {
                d.name.capacity()
                    + d.value.capacity()
                    + d.pending.as_ref().map_or(0, String::capacity)
            })
            .sum::<usize>()
}

impl SheetCache {
    pub(super) fn visit(
        &mut self,
        text: &str,
        env: rook_css::Environment,
        total: &mut usize,
        deadline: Option<Instant>,
        mut apply: impl FnMut(&str, &[CssSelector], &Rc<Declarations>) -> Result<()>,
    ) -> Result<()> {
        if let Some(rules) = self.sources.get(text) {
            for (index, rule) in rules.iter().enumerate() {
                if index.is_multiple_of(32) {
                    check_execution_deadline(deadline)?;
                }
                charge_rule(total)?;
                if let Some((source, selectors, decl)) = rule {
                    apply(source, selectors, decl)?;
                }
            }
            return Ok(());
        }

        let raw = rook_css::parse_sheet_with_deadline(text, env, deadline)?;
        let mut bytes = self.bytes + text.len() + 256 + raw.len() * size_of::<Option<Parsed>>();
        let mut saved = (bytes <= CAP).then(|| Vec::with_capacity(raw.len()));
        for (index, rule) in raw.into_iter().enumerate() {
            if index.is_multiple_of(32) {
                check_execution_deadline(deadline)?;
            }
            charge_rule(total)?;
            let parsed = match css_selectors(&rule.selector) {
                Ok(selectors) if !selectors.is_empty() => {
                    let declarations = Rc::new(Declarations::parse_tokens(&rule.body)?);
                    apply(&rule.selector, &selectors, &declarations)?;
                    Some((rule.selector, selectors, declarations))
                }
                _ => None,
            };
            // Never retain a partial sheet or change a result on cache overflow.
            if let Some(items) = &mut saved {
                bytes += parsed.as_ref().map_or(0, retained);
                if bytes > CAP {
                    saved = None;
                } else {
                    items.push(parsed);
                }
            }
        }
        if let Some(items) = saved {
            self.bytes = bytes;
            self.sources.insert(text.to_owned(), items);
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct ScopeMatches {
    entries: FastHashMap<String, Vec<MatchedSelector>>,
    bytes: usize,
    scratch: Vec<NodeId>,
}

struct MatchedSelector {
    nodes: Vec<NodeId>,
    work: usize,
}

impl ScopeMatches {
    pub(super) fn visit(
        &mut self,
        source: &str,
        selectors: &[CssSelector],
        work: &mut usize,
        mut resolve: impl FnMut(&CssSelector, &mut usize, &mut Vec<NodeId>) -> Result<()>,
        mut apply: impl FnMut(&CssSelector, &[NodeId], &mut usize) -> Result<()>,
    ) -> Result<()> {
        if let Some(saved) = self.entries.get(source) {
            debug_assert_eq!(selectors.len(), saved.len());
            for (selector, matched) in selectors.iter().zip(saved) {
                charge_style_match(work, matched.work)?;
                apply(selector, &matched.nodes, work)?;
            }
            return Ok(());
        }

        const MATCH_CAP: usize = 256 * 1024;
        let mut bytes = self.bytes
            + source.len()
            + CACHE_ENTRY_BYTES
            + selectors.len() * size_of::<MatchedSelector>();
        let mut saved = (bytes <= MATCH_CAP
            && selectors.iter().any(CssSelector::has_relationship)
            && selectors.iter().all(CssSelector::has_reusable_matches))
        .then(|| Vec::with_capacity(selectors.len()));
        for selector in selectors {
            let before = *work;
            self.scratch.clear();
            resolve(selector, work, &mut self.scratch)?;
            let matching_work = *work - before;
            apply(selector, &self.scratch, work)?;
            if let Some(entries) = &mut saved {
                bytes += self.scratch.capacity() * size_of::<NodeId>();
                if bytes > MATCH_CAP {
                    saved = None;
                } else {
                    entries.push(MatchedSelector {
                        nodes: std::mem::take(&mut self.scratch),
                        work: matching_work,
                    });
                }
            }
        }
        if let Some(saved) = saved {
            self.bytes = bytes;
            self.entries.insert(source.to_owned(), saved);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_scope_matches_replay_work_and_rule_order() {
        let source = ".box span, .box > a";
        let selectors = css_selectors(source).unwrap();
        let mut cache = ScopeMatches::default();
        let mut calls = 0;
        for _ in 0..2 {
            let mut work = 0;
            let mut applied = Vec::new();
            cache
                .visit(
                    source,
                    &selectors,
                    &mut work,
                    |_, work, matched| {
                        calls += 1;
                        charge_style_match(work, 5)?;
                        matched.push(calls);
                        Ok(())
                    },
                    |_, nodes, work| {
                        charge(work, nodes.len())?;
                        applied.extend_from_slice(nodes);
                        Ok(())
                    },
                )
                .unwrap();
            assert_eq!(calls, 2);
            assert_eq!(applied, [1, 2]);
            assert_eq!(work, 12);
        }
        let mut work = MAX_WORK - 4;
        let error = cache
            .visit(
                source,
                &selectors,
                &mut work,
                |_, _, _| panic!("expected a cached result"),
                |_, _, _| panic!("work must be charged before applying the rule"),
            )
            .unwrap_err();
        assert_eq!(error, "selector work limit exceeded");
    }

    #[test]
    fn hit_charges_ignored_rules_and_replays_each_declaration_in_order() {
        let mut cache = SheetCache::default();
        let text = "p{color:red}p::first-line{color:green}div:not(.x)[lang|=fr]:nth-child(2 of .a){color:blue}";
        let mut first = Vec::new();
        for pass in 0..2 {
            let mut count = 0;
            let mut seen = Vec::new();
            cache
                .visit(text, Default::default(), &mut count, None, |_, _, d| {
                    seen.push(d.clone());
                    Ok(())
                })
                .unwrap();
            assert_eq!(count, 3);
            assert_eq!(seen.len(), 2);
            if pass == 0 {
                first = seen;
            } else {
                assert!(first.iter().zip(&seen).all(|(a, b)| Rc::ptr_eq(a, b)));
            }
        }
        let mut count = rook_css::MAX_RULES - 2;
        let mut seen = 0;
        let err = cache
            .visit(text, Default::default(), &mut count, None, |_, _, _| {
                seen += 1;
                Ok(())
            })
            .unwrap_err();
        assert_eq!(seen, 1);
        assert_eq!(err, "CSS document rule count limit exceeded");
    }

    #[test]
    fn no_partial_sheet_on_failure_or_capacity_limit() {
        let mut cache = SheetCache::default();
        let text = "p{color:red}p{color:blue}";
        let mut count = 0;
        assert!(
            cache
                .visit(text, Default::default(), &mut count, None, |_, _, _| Err(
                    "stop".into()
                ))
                .is_err()
        );
        assert_eq!(cache.bytes, 0);
        assert!(cache.sources.is_empty());
        cache.bytes = CAP - 256 - text.len() - 2 * size_of::<Option<Parsed>>();
        let mut seen = Vec::new();
        cache
            .visit(text, Default::default(), &mut count, None, |_, _, d| {
                seen.push(d.entries[0].value.clone());
                Ok(())
            })
            .unwrap();
        assert_eq!(seen.len(), 2);
        assert_ne!(seen[0], seen[1]);
        assert!(cache.sources.is_empty());
    }

    #[test]
    fn environment_and_document_changes_drop_parsed_sheets() {
        let mut styles = Styles::default();
        let mut doc =
            Document::parse("<style>@media(min-width:800px){p{width:42px}}</style><p id=x>X</p>")
                .unwrap();
        let id = doc.find_id("x").unwrap();
        assert_eq!(styles.computed(&doc, id).unwrap().values["width"], "42px");
        assert_eq!(styles.parsed.sources.len(), 1);
        styles
            .set_environment(
                &mut doc,
                rook_css::Environment {
                    width: 400,
                    height: 800,
                },
            )
            .unwrap();
        assert!(styles.parsed.sources.is_empty());
        assert_eq!(styles.computed(&doc, id).unwrap().values["width"], "auto");
        assert_eq!(styles.parsed.sources.len(), 1);
        let other = Document::parse("<p id=y>Y</p>").unwrap();
        styles
            .computed(&other, other.find_id("y").unwrap())
            .unwrap();
        assert!(styles.parsed.sources.is_empty());
    }
}
