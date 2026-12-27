//! Native sequential-focus accounting. No page-owned attributes or callbacks.
use super::dom::Host;
use rook_dom::NodeId;
#[derive(Default)]
pub(crate) struct Focus {
    moves: usize,
    scanned: usize,
}
impl Focus {
    pub fn next(
        &mut self,
        doc: &rook_dom::Document,
        styles: &mut rook_dom::Styles,
        reverse: bool,
    ) -> Result<Option<NodeId>, String> {
        self.moves += 1;
        self.scanned = self.scanned.saturating_add(doc.len());
        if self.moves > 4096 || self.scanned > 4_000_000 {
            return Err("sequential focus work budget exceeded".into());
        }
        doc.next_focus(styles, reverse)
    }
}
pub(super) fn allowed(host: &mut Host, id: NodeId) -> Result<bool, String> {
    host.document.focusable_with_styles(&mut host.styles, id)
}
pub(super) fn point_target(host: &mut Host, id: NodeId) -> Result<Option<NodeId>, String> {
    let doc = &host.document;
    let flat = host.styles.flat_tree(doc)?;
    let mut cursor = Some(id);
    while let Some(target) = cursor {
        if doc.focusable_with_styles(&mut host.styles, target)? {
            return Ok(Some(target));
        }
        cursor = flat.parent(doc, target)?;
    }
    Ok(None)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn focus_operation_and_scan_credits_reject_before_selecting_a_target() {
        let d = rook_dom::Document::parse("<input>").unwrap();
        let mut s = rook_dom::Styles::default();
        for mut f in [
            Focus {
                moves: 4096,
                scanned: 0,
            },
            Focus {
                moves: 0,
                scanned: 4_000_000,
            },
        ] {
            assert!(
                f.next(&d, &mut s, false)
                    .unwrap_err()
                    .contains("work budget exceeded")
            );
        }
    }
}
