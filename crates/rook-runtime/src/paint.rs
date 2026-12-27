//! Trusted controller-only immutable PNG captures, read through bounded chunks.
use super::dom::Host;
use base64::Engine;
use rook_protocol::{FrameCompositionLayout, FramePoint, Viewport, VisibleFrame};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
const CHUNK: usize = 32 * 1024;
const MAX_CHILDREN: usize = 3;
const MAX_PNG_BYTES: usize = 16 * 1024 * 1024 + 65536;
struct Frame {
    id: String,
    data: Vec<u8>,
    revision: u64,
    view_serial: u64,
    width: u32,
    height: u32,
    embedded: BTreeMap<usize, Viewport>,
}
struct Upload {
    viewport: Viewport,
    total_bytes: usize,
    png: Vec<u8>,
}
struct Composition {
    revision: u64,
    view_serial: u64,
    nodes: BTreeSet<usize>,
    uploads: BTreeMap<usize, Upload>,
    pixels: u64,
}
#[derive(Default)]
pub(crate) struct Frames {
    frame: Option<Frame>,
    surface: Option<Frame>,
    composition: Option<Composition>,
    captures: usize,
    pixels: u64,
    reads: usize,
    delivered: usize,
}
impl Frames {
    pub(crate) fn invalidate(&mut self) {
        self.frame = None;
        self.surface = None;
        self.composition = None;
    }
    pub fn begin(
        &mut self,
        doc: u64,
        width: u32,
        height: u32,
        child: bool,
    ) -> Result<String, String> {
        if child {
            self.surface = None;
        } else {
            self.frame = None;
        }
        let pixels = u64::from(width) * u64::from(height);
        if pixels > rook_layout::raster::MAX_PIXELS {
            return Err("native paint viewport pixel budget exceeded".into());
        }
        self.captures = self.captures.saturating_add(1);
        self.pixels = self.pixels.saturating_add(pixels);
        if self.captures > 128 || self.pixels > 128 * 1024 * 1024 {
            return Err("document native paint budget exceeded".into());
        }
        Ok(format!("{doc}:{}", self.captures))
    }
    fn finish(&mut self, frame: Frame, child: bool) -> Result<String, String> {
        if frame.data.len() > MAX_PNG_BYTES {
            return Err("PNG frame byte budget exceeded".into());
        }
        let result=json!({"mime":"image/png","frame":frame.id,"bytes":frame.data.len(),"width":frame.width,"height":frame.height,"revision":frame.revision,"chunk_bytes":CHUNK}).to_string();
        if child {
            self.surface = Some(frame);
        } else {
            self.frame = Some(frame);
        }
        Ok(result)
    }
    fn get(&self, id: &str) -> Result<&Frame, String> {
        self.frame
            .as_ref()
            .filter(|f| f.id == id)
            .or_else(|| self.surface.as_ref().filter(|f| f.id == id))
            .ok_or_else(|| "stale or foreign PNG frame".into())
    }
    fn point(
        &self,
        id: &str,
        x: f64,
        y: f64,
        revision: u64,
        view_serial: u64,
    ) -> Result<(), String> {
        let f = self.get(id)?;
        if f.revision != revision || f.view_serial != view_serial {
            return Err("stale PNG frame revision; capture the current page".into());
        }
        if !x.is_finite()
            || !y.is_finite()
            || x < 0.
            || y < 0.
            || x >= f64::from(f.width)
            || y >= f64::from(f.height)
        {
            return Err("point outside PNG frame".into());
        }
        Ok(())
    }
    pub fn read(&mut self, id: &str, offset: usize, length: usize) -> Result<String, String> {
        if id.len() > 128 || length == 0 || length > CHUNK {
            return Err("invalid PNG chunk range".into());
        }
        let size = self.get(id)?.data.len();
        if offset >= size {
            return Err("invalid PNG chunk offset".into());
        }
        let end = offset
            .checked_add(length)
            .ok_or("invalid PNG chunk end")?
            .min(size);
        self.reads = self.reads.saturating_add(1);
        self.delivered = self.delivered.saturating_add(end - offset);
        if self.reads > 16384 || self.delivered > 512 * 1024 * 1024 {
            return Err("document PNG delivery budget exceeded".into());
        }
        let f = self.get(id)?;
        Ok(json!({"frame":f.id,"mime":"image/png","encoding":"base64","offset":offset,"bytes":end-offset,"total_bytes":f.data.len(),"revision":f.revision,"width":f.width,"height":f.height,"data":base64::engine::general_purpose::STANDARD.encode(&f.data[offset..end])}).to_string())
    }
    pub fn upload(
        &mut self,
        node: usize,
        viewport: Viewport,
        total_bytes: usize,
        offset: usize,
        data: &str,
    ) -> Result<(), String> {
        let staging = self
            .composition
            .as_mut()
            .ok_or("missing iframe composition")?;
        viewport.validate()?;
        let pixels = u64::from(viewport.width) * u64::from(viewport.height);
        if !staging.nodes.contains(&node)
            || pixels > rook_layout::raster::MAX_PIXELS
            || total_bytes == 0
            || total_bytes as u64 > pixels * 4 + 65536
            || total_bytes > MAX_PNG_BYTES
            || data.len() > CHUNK.div_ceil(3) * 4
        {
            return Err("invalid embedded surface bounds".into());
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|_| "invalid embedded surface base64")?;
        if bytes.is_empty()
            || bytes.len() > CHUNK
            || bytes.len() > total_bytes.saturating_sub(offset)
        {
            return Err("invalid embedded surface chunk".into());
        }
        if offset == 0 {
            if staging.uploads.contains_key(&node)
                || staging.pixels.saturating_add(pixels) > rook_layout::raster::MAX_PIXELS
            {
                return Err("embedded surface pixel budget or replay violation".into());
            }
            staging.uploads.insert(
                node,
                Upload {
                    viewport,
                    total_bytes,
                    png: Vec::new(),
                },
            );
            staging.pixels += pixels;
        }
        let upload = staging
            .uploads
            .get_mut(&node)
            .ok_or("embedded surface missing initial chunk")?;
        if upload.png.len() != offset
            || upload.viewport != viewport
            || upload.total_bytes != total_bytes
        {
            return Err("embedded surface offset or metadata changed".into());
        }
        upload.png.extend_from_slice(&bytes);
        Ok(())
    }
}
pub(super) fn begin_composition(host: &mut Host, nodes: &[usize]) -> Result<String, String> {
    host.frames.composition = None;
    if nodes.len() > MAX_CHILDREN {
        return Err("too many embedded surfaces".into());
    }
    host.layout.read()?;
    host.sync_sheets()?;
    let (scene, view) = host.layout.get_view(
        &host.document,
        &mut host.styles,
        &host.images.rasters,
        &mut host.scrolls,
    )?;
    let frames: BTreeMap<_, _> = nodes
        .iter()
        .copied()
        .filter_map(|id| {
            if !host.document.is_html(id, "iframe") || !host.document.connected(id) {
                return None;
            }
            let content = scene.boxes.get(&id)?.content;
            let visible = view.rect(id, content).intersection(view.visual(id).clip);
            (visible.width > 0. && visible.height > 0.)
                .then(|| (id, super::frame::content_viewport(content)))
        })
        .collect();
    let revision = host.document.revision();
    let output = serde_json::to_string(&FrameCompositionLayout {
        revision,
        frames: frames
            .iter()
            .map(|(&node, &viewport)| VisibleFrame { node, viewport })
            .collect(),
    })
    .map_err(|e| e.to_string())?;
    host.frames.composition = Some(Composition {
        revision,
        view_serial: host.scrolls.serial,
        nodes: frames.into_keys().collect(),
        uploads: BTreeMap::new(),
        pixels: 0,
    });
    Ok(output)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum RenderKind {
    Page,
    Child,
    Composed,
    ComposedChild,
}

pub(super) fn render(host: &mut Host, kind: RenderKind) -> Result<String, String> {
    let composition = host.frames.composition.take();
    host.layout.read()?;
    host.sync_sheets()?;
    let env = host.styles.environment();
    let child = matches!(kind, RenderKind::Child | RenderKind::ComposedChild);
    let id = host
        .frames
        .begin(host.document.identity(), env.width, env.height, child)?;
    let (scene, view) = host.layout.get_view(
        &host.document,
        &mut host.styles,
        &host.images.rasters,
        &mut host.scrolls,
    )?;
    let revision = host.document.revision();
    let view_serial = host.scrolls.serial;
    let mut images = BTreeMap::new();
    let mut embedded = BTreeMap::new();
    if matches!(kind, RenderKind::Composed | RenderKind::ComposedChild) {
        let staged = composition.ok_or("missing iframe composition")?;
        if staged.revision != revision || staged.view_serial != view_serial {
            return Err("parent changed during iframe composition".into());
        }
        if staged.nodes.len() != staged.uploads.len() {
            return Err("missing embedded iframe pixels".into());
        }
        for (node, upload) in staged.uploads {
            if upload.png.len() != upload.total_bytes {
                return Err("incomplete embedded PNG".into());
            }
            let Viewport { width, height } = upload.viewport;
            images.insert(node, rook_image::decode_frame(&upload.png, width, height)?);
            embedded.insert(node, upload.viewport);
        }
    }
    let bytes = rook_layout::raster::render_view_with_frames(
        scene,
        &host.document,
        &mut host.styles,
        view,
        &host.masks.assets,
        &images,
        !child,
    )?;
    host.frames.finish(
        Frame {
            id,
            data: bytes,
            revision,
            view_serial,
            width: env.width,
            height: env.height,
            embedded,
        },
        child,
    )
}

pub(super) fn route(host: &mut Host, frame: &str, x: f64, y: f64) -> Result<String, String> {
    let (node, _, _) = hit(host, frame, x, y)?;
    let Some(viewport) = host.frames.get(frame)?.embedded.get(&node).copied() else {
        return Ok("null".into());
    };
    let (scene, view) = host.layout.get_view(
        &host.document,
        &mut host.styles,
        &host.images.rasters,
        &mut host.scrolls,
    )?;
    let metrics = scene
        .boxes
        .get(&node)
        .ok_or("embedded iframe box changed")?;
    let rect = view.rect(node, metrics.content);
    let routed = rect.contains(x, y).then(|| FramePoint {
        node,
        x: (x - rect.x) / rect.width * f64::from(viewport.width),
        y: (y - rect.y) / rect.height * f64::from(viewport.height),
    });
    serde_json::to_string(&routed).map_err(|e| e.to_string())
}
pub(super) fn hit(
    host: &mut Host,
    frame: &str,
    x: f64,
    y: f64,
) -> Result<(usize, f64, f64), String> {
    host.sync_sheets()?;
    host.layout.get_view(
        &host.document,
        &mut host.styles,
        &host.images.rasters,
        &mut host.scrolls,
    )?;
    host.frames
        .point(frame, x, y, host.document.revision(), host.scrolls.serial)?;
    let target =
        crate::geometry::operation(host, "geometry_hit", 0, &x.to_string(), &y.to_string())?
            .as_u64()
            .ok_or("no native point target")?;
    host.layout.get_view(
        &host.document,
        &mut host.styles,
        &host.images.rasters,
        &mut host.scrolls,
    )?;
    host.frames
        .point(frame, x, y, host.document.revision(), host.scrolls.serial)?;
    let r = crate::geometry::operation(host, "geometry_bounds", target as usize, "", "")?;
    host.layout.get_view(
        &host.document,
        &mut host.styles,
        &host.images.rasters,
        &mut host.scrolls,
    )?;
    host.frames
        .point(frame, x, y, host.document.revision(), host.scrolls.serial)?;
    Ok((
        target as usize,
        x - r["x"].as_f64().unwrap_or(0.),
        y - r["y"].as_f64().unwrap_or(0.),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn frame(id: String, data: Vec<u8>, width: u32, height: u32) -> Frame {
        Frame {
            id,
            data,
            width,
            height,
            revision: 3,
            view_serial: 0,
            embedded: BTreeMap::new(),
        }
    }
    #[test]
    fn frames_are_replaced_and_chunks_never_exceed_private_bounds() {
        let mut f = Frames::default();
        let id = f.begin(1, 10, 10, false).unwrap();
        f.finish(frame(id.clone(), vec![7; 40000], 10, 10), false)
            .unwrap();
        let r: serde_json::Value =
            serde_json::from_str(&f.read(&id, 32768, 32768).unwrap()).unwrap();
        assert_eq!(r["bytes"], 7232);
        assert_eq!(r["revision"], 3);
        assert!(f.point(&id, 1., 1., 3, 0).is_ok());
        assert!(f.point(&id, 1., 1., 4, 0).is_err());
        assert!(f.point(&id, 1., 1., 3, 1).is_err());
        assert!(f.point(&id, f64::NAN, 1., 3, 0).is_err());
        assert!(f.read(&id, 0, 32769).is_err());
        assert!(f.read(&id, 0, 0).is_err());
        assert!(f.read(&id, 40000, 1).is_err());
        let next = f.begin(1, 10, 10, false).unwrap();
        assert_ne!(next, id);
        assert!(f.read(&id, 0, 1).is_err());
    }
    #[test]
    fn native_capture_and_delivery_lifetime_credits_do_not_refund() {
        let mut f = Frames::default();
        for _ in 0..32 {
            f.begin(1, 2048, 2048, false).unwrap();
        }
        assert!(
            f.begin(1, 1, 1, false)
                .unwrap_err()
                .contains("document native paint budget")
        );
        let mut f = Frames::default();
        assert!(f.begin(1, 4096, 4096, false).is_err());
        let id = f.begin(1, 1, 1, false).unwrap();
        f.finish(frame(id.clone(), vec![7], 1, 1), false).unwrap();
        f.reads = 16384;
        assert!(f.read(&id, 0, 1).unwrap_err().contains("delivery budget"));
    }

    #[test]
    fn embedded_upload_requires_declared_nodes_contiguous_chunks_and_combined_pixels() {
        let mut f = Frames {
            composition: Some(Composition {
                revision: 1,
                view_serial: 0,
                nodes: BTreeSet::from([7, 8]),
                uploads: BTreeMap::new(),
                pixels: 0,
            }),
            ..Default::default()
        };
        let viewport = Viewport {
            width: 2048,
            height: 2048,
        };
        assert!(f.upload(9, viewport, 2, 0, "AQ==").is_err());
        assert!(f.upload(7, viewport, 2, 1, "AQ==").is_err());
        assert!(f.upload(7, viewport, 2, 0, "?").is_err());
        f.upload(7, viewport, 2, 0, "AQ==").unwrap();
        assert!(f.upload(7, viewport, 2, 0, "AQ==").is_err());
        assert!(f.upload(7, Viewport::default(), 2, 1, "AQ==").is_err());
        assert!(f.upload(8, viewport, 2, 0, "AQ==").is_err());
        f.upload(7, viewport, 2, 1, "Ag==").unwrap();
        assert_eq!(f.composition.as_ref().unwrap().uploads[&7].png, [1, 2]);
        f.invalidate();
        assert!(f.upload(7, viewport, 2, 0, "AQ==").is_err());
    }
}
