//! Inspect a native iframe element for the trusted controller.
use crate::dom::Host;
use rook_layout::Rect;
use rook_protocol::{
    FrameCandidate, FrameDescriptor, FrameDiscovery, FramePrefetchTarget, FramePrefetches,
    FrameSource, FrameStamp, Viewport,
};

const MAX_CANDIDATES: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LoadGate {
    Disabled,
    Observe,
    Waiting,
}

#[derive(Default)]
pub(crate) struct Probe {
    scanned: usize,
    present: bool,
    prefetch_scan: Option<(u64, String)>,
    window_revision: Option<u64>,
    window_nodes: Vec<usize>,
}

impl Probe {
    fn prefetch_changed(&self, revision: u64, url: &str) -> bool {
        self.present
            && self
                .prefetch_scan
                .as_ref()
                .is_none_or(|(seen, previous)| *seen != revision || previous != url)
    }
}

pub(super) fn prefetch_update_ready(host: &mut Host) -> bool {
    stamp(host).is_some()
        && host
            .frame_probe
            .prefetch_changed(host.document.revision(), &host.url)
}

pub(super) fn prefetches(host: &mut Host, admit: bool, slots: usize) -> Option<FramePrefetches> {
    let revision = host.document.revision();
    if (!admit && host.frame_probe.prefetch_scan.is_none())
        || !host.frame_probe.prefetch_changed(revision, &host.url)
    {
        return None;
    }
    host.frame_probe.prefetch_scan = Some((revision, host.url.clone()));
    let mut targets = Vec::new();
    if !host.meta_csp {
        let mut candidates = 0;
        let mut eager = 0;
        for node in host.document.descendants(0) {
            if !host.document.is_html(node, "iframe") || !host.document.action_available(node) {
                continue;
            }
            let Ok(source) = source(host, node) else {
                continue;
            };
            // Match the controller's cap on descriptors, including blank and lazy frames.
            candidates += 1;
            if candidates > MAX_CANDIDATES {
                break;
            }
            if lazy(host, node) {
                continue;
            }
            eager += 1;
            if eager > slots {
                break;
            }
            let sandboxed = host
                .document
                .attr_ns(node, "", "sandbox")
                .ok()
                .flatten()
                .is_some();
            let frame_signature = signature(&source, sandboxed);
            let FrameSource::Url(url) = source else {
                continue;
            };
            targets.push(FramePrefetchTarget {
                node,
                url,
                sandboxed,
                signature: frame_signature,
            });
        }
    }
    Some(FramePrefetches {
        parent_url: host.url.clone(),
        targets,
    })
}

pub(crate) fn stamp(host: &mut Host) -> Option<FrameStamp> {
    if !host.frame_probe.present {
        host.frame_probe.present = host.document.has_new_html_iframe(host.frame_probe.scanned);
        host.frame_probe.scanned = host.document.len();
    }
    host.frame_probe.present.then(|| current_stamp(host))
}

pub(super) fn current_stamp(host: &Host) -> FrameStamp {
    FrameStamp {
        revision: host.document.revision(),
        view: host.scrolls.serial,
    }
}

pub(super) fn message_signature(host: &Host, node: usize) -> Option<[u8; 32]> {
    if host.meta_csp
        || !host.document.is_html(node, "iframe")
        || !host.document.action_available(node)
    {
        return None;
    }
    let source = source(host, node).ok()?;
    let sandboxed = host.document.attr_ns(node, "", "sandbox").ok()?.is_some();
    Some(signature(&source, sandboxed))
}

pub(super) fn window_element(host: &Host, node: usize) -> bool {
    host.document.is_html(node, "iframe") && host.document.connected(node)
}

pub(super) fn window_nodes(host: &mut Host) -> &[usize] {
    let revision = host.document.revision();
    if host.frame_probe.window_revision != Some(revision) {
        host.frame_probe.window_revision = Some(revision);
        host.frame_probe.window_nodes = if stamp(host).is_some() {
            host.document
                .descendants(0)
                .into_iter()
                .filter(|node| window_element(host, *node))
                .collect()
        } else {
            Vec::new()
        };
    }
    &host.frame_probe.window_nodes
}

fn lazy(host: &Host, node: usize) -> bool {
    host.document
        .attr_ns(node, "", "loading")
        .ok()
        .flatten()
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("lazy"))
}

pub(super) fn eager_present(host: &mut Host) -> bool {
    !host.meta_csp
        && stamp(host).is_some()
        && host.document.descendants(0).into_iter().any(|node| {
            host.document.is_html(node, "iframe")
                && host.document.action_available(node)
                && !lazy(host, node)
        })
}

pub(super) fn load_target(
    host: &Host,
    parent_url: &str,
    event: &rook_protocol::FrameLoadEvent,
) -> bool {
    host.url == parent_url && message_signature(host, event.node) == Some(event.signature)
}

pub(crate) fn discover(host: &mut Host, since: Option<FrameStamp>) -> Result<String, String> {
    if since == Some(current_stamp(host)) {
        return Ok("null".into());
    }
    let mut candidates = Vec::new();
    if stamp(host).is_some() && !host.meta_csp {
        let mut deferred_indices = Vec::new();
        for node in host.document.descendants(0) {
            if !host.document.is_html(node, "iframe") || !host.document.action_available(node) {
                continue;
            }
            let Ok(source) = source(host, node) else {
                continue;
            };
            let sandboxed = host.document.attr_ns(node, "", "sandbox")?.is_some();
            let deferred = lazy(host, node);
            if deferred {
                deferred_indices.push(candidates.len());
            }
            candidates.push(FrameCandidate {
                node,
                signature: signature(&source, sandboxed),
                eligible: !deferred,
                lazy: deferred,
            });
            if candidates.len() == MAX_CANDIDATES {
                break;
            }
        }
        if !deferred_indices.is_empty() {
            host.layout.read()?;
            host.sync_sheets()?;
            let (scene, view) = host.layout.get_view(
                &host.document,
                &mut host.styles,
                &host.images.rasters,
                &mut host.scrolls,
            )?;
            for index in deferred_indices {
                let candidate = &mut candidates[index];
                candidate.eligible = scene.boxes.get(&candidate.node).is_some_and(|box_metrics| {
                    let visible = view
                        .rect(candidate.node, box_metrics.content)
                        .intersection(view.visual(candidate.node).clip);
                    visible.width > 0. && visible.height > 0.
                });
            }
        }
    }
    serde_json::to_string(&FrameDiscovery {
        stamp: current_stamp(host),
        parent_url: host.url.clone(),
        candidates,
    })
    .map_err(|error| error.to_string())
}

pub(crate) fn descriptor(
    host: &mut Host,
    node: usize,
    revision: Option<u64>,
    layout_since: Option<u64>,
) -> Result<String, String> {
    if revision.is_some_and(|value| value != host.document.revision()) {
        return Err("stale iframe reference revision".into());
    }
    if !host.document.is_html(node, "iframe") || !host.document.action_available(node) {
        return Err("iframe target must be a connected, available HTML iframe".into());
    }
    if host.meta_csp {
        return Err("iframe opening under a meta CSP is unsupported".into());
    }
    let source = source(host, node)?;
    let sandboxed = host.document.attr_ns(node, "", "sandbox")?.is_some();
    let signature = signature(&source, sandboxed);
    let viewport = if revision.is_some()
        || layout_since.is_some_and(|seen| seen != host.document.revision())
    {
        host.layout.read()?;
        host.sync_sheets()?;
        let scene = host
            .layout
            .get(&host.document, &mut host.styles, &host.images.rasters)?;
        scene
            .boxes
            .get(&node)
            .and_then(|metrics| content_viewport(metrics.content))
    } else {
        None
    };
    serde_json::to_string(&FrameDescriptor {
        source,
        parent_url: host.url.clone(),
        sandboxed,
        viewport,
        layout_revision: host.document.revision(),
        signature,
    })
    .map_err(|error| error.to_string())
}

pub(super) fn parser_descriptor(host: &mut Host, node: usize) -> Result<String, String> {
    if lazy(host, node) {
        return Ok("null".into());
    }
    descriptor(host, node, None, Some(u64::MAX))
}

fn source(host: &Host, node: usize) -> Result<FrameSource, String> {
    if let Some(html) = host.document.attr_ns(node, "", "srcdoc")? {
        if html.len() > rook_protocol::MAX_SOURCE_BYTES {
            return Err("iframe srcdoc exceeds 64 KiB".into());
        }
        Ok(FrameSource::Inline(html.into()))
    } else if let Some(url) = host
        .document
        .attr_ns(node, "", "src")?
        .map(str::trim)
        .filter(|v| !v.is_empty() && *v != "about:blank")
    {
        if url.len() > 4096 {
            return Err("iframe src exceeds URL byte limit".into());
        }
        let url = host.resolve_html(url)?;
        if url.len() > 4096 {
            return Err("resolved iframe source exceeds URL byte limit".into());
        }
        Ok(FrameSource::Url(url))
    } else {
        Ok(FrameSource::Blank)
    }
}

fn signature(source: &FrameSource, sandboxed: bool) -> [u8; 32] {
    let (kind, bytes) = match source {
        FrameSource::Blank => (0, &[][..]),
        FrameSource::Url(url) => (1, url.as_bytes()),
        FrameSource::Inline(html) => (2, html.as_bytes()),
    };
    let mut hash = aws_lc_rs::digest::Context::new(&aws_lc_rs::digest::SHA256);
    hash.update(&[kind, u8::from(sandboxed)]);
    hash.update(bytes);
    let mut signature = [0; 32];
    signature.copy_from_slice(hash.finish().as_ref());
    signature
}

pub(crate) fn content_viewport(rect: Rect) -> Option<Viewport> {
    Viewport {
        width: rect.width.round() as u32,
        height: rect.height.round() as u32,
    }
    .validate()
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Engine;
    use rook_protocol::{FrameLoadEvent, Request};

    #[test]
    fn initial_load_gate_reports_current_eager_targets_once_within_slots() {
        let url = "https://owner.example/root";
        let mut engine = Engine::new(true, url, true, true).unwrap();
        let response = engine.execute(&Request {
            html: Some(
                r#"<iframe srcdoc="<p>Inline</p>" src="/ignored-fallback"></iframe>
                <iframe loading="lazy" src="/lazy"></iframe>
                <iframe hidden src="/hidden"></iframe>
                <iframe src="/first"></iframe>
                <iframe id="current" sandbox src="/old"></iframe>
                <iframe src="/outside-capacity"></iframe>
                <script>
                    document.addEventListener('DOMContentLoaded', () => {
                        document.querySelector('#current').src = '/replacement';
                    });
                </script>"#
                    .into(),
            ),
            manage_frame_load: true,
            frame_prefetch_limit: 3,
            capture_snapshot: Some(false),
            ..Default::default()
        });
        assert!(response.ok, "{:?}", response.error);
        assert!(response.frame_load_pending);
        let prefetches = response.frame_prefetches.unwrap();
        assert_eq!(prefetches.parent_url, url);
        let targets = prefetches
            .targets
            .iter()
            .map(|target| (target.url.as_str(), target.sandboxed))
            .collect::<Vec<_>>();
        assert_eq!(
            targets,
            [
                ("https://owner.example/first", false),
                ("https://owner.example/replacement", true)
            ]
        );
        assert!(engine.report(false).frame_prefetches.is_none());
    }

    #[test]
    fn broker_binding_checks_are_read_only_and_reject_stale_authority() {
        let url = "https://owner.example/root";
        let mut engine = Engine::new(true, url, true, true).unwrap();
        assert!(
            engine
                .execute(&Request {
                    html: Some(r#"<iframe id="child" src="/child"></iframe>"#.into()),
                    capture_snapshot: Some(false),
                    ..Default::default()
                })
                .ok
        );
        let binding = {
            let host = engine.host.borrow();
            let node = host.document.query(0, "#child").unwrap()[0];
            FrameLoadEvent {
                node,
                signature: message_signature(&host, node).unwrap(),
            }
        };
        assert_eq!(engine.check_frame_binding(url, &binding), Some(true));
        assert_eq!(
            engine.check_frame_binding("https://owner.example/other", &binding),
            Some(false)
        );

        let destination = "https://owner.example/next";
        engine.host.borrow_mut().navigation = Some(destination.into());
        assert_eq!(engine.check_frame_binding(url, &binding), Some(false));
        assert_eq!(
            engine.report(false).navigation.as_deref(),
            Some(destination)
        );
        // The broker normally retires the whole realm after this report.
        engine.host.borrow_mut().navigation = None;
        assert_eq!(engine.check_frame_binding(url, &binding), Some(true));

        for (source, current) in [
            ("child.setAttribute('sandbox', '')", false),
            ("child.removeAttribute('sandbox')", true),
            ("child.src = '/other-child'", false),
            ("child.src = '/child'", true),
            ("child.remove()", false),
        ] {
            let response = engine.execute(&Request {
                source: format!("{{ const child = document.querySelector('#child'); {source}; }}"),
                capture_snapshot: Some(false),
                ..Default::default()
            });
            assert!(response.ok, "{:?}", response.error);
            assert_eq!(engine.check_frame_binding(url, &binding), Some(current));
        }
        assert!(engine.is_valid());
    }
}
