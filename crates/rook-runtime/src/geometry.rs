//! Native geometry reads; lazy revision/identity-bound layout, no pixel buffer.
use super::dom::Host;
use rook_dom::{Document, NodeId, Styles};
use rook_layout::{Rect, Scene};
use serde_json::{Value, json};
#[derive(Default)]
pub(crate) struct Layout {
    pub(super) deadline: Option<std::time::Instant>,
    key: Option<(u64, u64)>,
    scene_full: bool,
    scene: Option<Scene>,
    measurements: rook_layout::ScrollMeasurements,
    reads: usize,
    builds: usize,
    shaped: usize,
    view: Option<rook_layout::view::View>,
    view_key: Option<(u64, u64, u64)>,
}
impl Layout {
    fn discard_view(&mut self) {
        self.view = None;
        self.view_key = None;
    }

    fn discard_scene(&mut self) {
        self.scene = None;
        self.scene_full = false;
        self.key = None;
        self.discard_view();
    }

    pub(super) fn discard_stale(&mut self, doc: &Document, view_serial: u64) {
        self.measurements.invalidate(doc);
        let identity = doc.identity();
        let revision = doc.revision();
        if self.key.is_some_and(|key| key != (identity, revision)) {
            self.discard_scene();
        } else if self
            .view_key
            .is_some_and(|key| key != (identity, revision, view_serial))
        {
            self.discard_view();
        }
    }

    pub(super) fn read(&mut self) -> Result<(), String> {
        self.reads += 1;
        if self.reads > 4096 {
            return Err("geometry read budget exceeded".into());
        }
        Ok(())
    }
    pub(super) fn get_view(
        &mut self,
        doc: &Document,
        styles: &mut Styles,
        images: &std::collections::BTreeMap<usize, std::sync::Arc<rook_image::Bitmap>>,
        scrolls: &mut super::scroll::Scrolls,
    ) -> Result<(&Scene, &rook_layout::view::View), String> {
        self.get_view_mode(doc, styles, images, scrolls, true)
    }

    pub(super) fn get_geometry_view(
        &mut self,
        doc: &Document,
        styles: &mut Styles,
        images: &std::collections::BTreeMap<usize, std::sync::Arc<rook_image::Bitmap>>,
        scrolls: &mut super::scroll::Scrolls,
    ) -> Result<(&Scene, &rook_layout::view::View), String> {
        self.get_view_mode(doc, styles, images, scrolls, false)
    }

    fn get_view_mode(
        &mut self,
        doc: &Document,
        styles: &mut Styles,
        images: &std::collections::BTreeMap<usize, std::sync::Arc<rook_image::Bitmap>>,
        scrolls: &mut super::scroll::Scrolls,
        full: bool,
    ) -> Result<(&Scene, &rook_layout::view::View), String> {
        if full {
            self.get(doc, styles, images)?;
        } else {
            self.get_geometry(doc, styles, images)?;
        }
        if self.view_key != Some((doc.identity(), doc.revision(), scrolls.serial)) {
            self.discard_view();
            let view = rook_layout::view::View::new_with_deadline(
                self.scene.as_ref().ok_or("Missing scene")?,
                doc,
                styles,
                &scrolls.positions,
                self.deadline,
            )?;
            scrolls.reconcile(view.positions.clone())?;
            self.view = Some(view);
            self.view_key = Some((doc.identity(), doc.revision(), scrolls.serial));
        }
        Ok((
            self.scene.as_ref().ok_or("Missing scene")?,
            self.view.as_ref().ok_or("Missing view")?,
        ))
    }
    fn begin_build(&mut self) -> Result<(), String> {
        self.builds += 1;
        if self.builds > 128 {
            return Err("layout rebuild budget exceeded".into());
        }
        Ok(())
    }
    fn charge_shaping(&mut self, bytes: usize) -> Result<(), String> {
        self.shaped = self.shaped.saturating_add(bytes);
        if self.shaped > 16 * 1024 * 1024 {
            return Err("document layout shaping budget exceeded".into());
        }
        Ok(())
    }
    pub(super) fn scroll_metrics(
        &mut self,
        doc: &Document,
        styles: &mut Styles,
        images: &std::collections::BTreeMap<usize, std::sync::Arc<rook_image::Bitmap>>,
    ) -> Result<Option<&rook_layout::ScrollMeasurements>, String> {
        // Keep an already-built scene. A first unscrolled read on a large
        // document only needs layout and overflow, not pixels or hit order.
        if doc.len() < 4096 || self.key == Some((doc.identity(), doc.revision())) {
            return Ok(None);
        }
        self.discard_scene();
        if !self.measurements.is_current(doc, styles) {
            self.begin_build()?;
            let measurement = self.measurements.measure_profiled(
                doc,
                styles,
                images,
                self.deadline,
                rook_protocol::execution_profile::layout_mark,
            );
            if measurement.is_err() {
                rook_protocol::execution_profile::layout_mark("scroll.error");
            }
            let bytes = measurement?;
            if let Err(error) = self.charge_shaping(bytes) {
                self.measurements = Default::default();
                return Err(error);
            }
        }
        Ok(Some(&self.measurements))
    }

    pub(super) fn get_geometry(
        &mut self,
        doc: &Document,
        styles: &mut Styles,
        images: &std::collections::BTreeMap<usize, std::sync::Arc<rook_image::Bitmap>>,
    ) -> Result<&Scene, String> {
        let key = (doc.identity(), doc.revision());
        if self.key != Some(key) {
            self.discard_scene();
            self.measurements = Default::default();
            self.begin_build()?;
            rook_protocol::execution_profile::mark("scene.begin");
            let scene =
                rook_layout::build_geometry_with_deadline(doc, styles, images, self.deadline);
            rook_protocol::execution_profile::mark("scene.end");
            let scene = scene?;
            self.charge_shaping(scene.shaped_bytes)?;
            self.scene = Some(scene);
            self.scene_full = false;
            self.key = Some(key);
        }
        self.scene
            .as_ref()
            .ok_or_else(|| "Missing native layout scene".into())
    }

    pub(super) fn get(
        &mut self,
        doc: &Document,
        styles: &mut Styles,
        images: &std::collections::BTreeMap<usize, std::sync::Arc<rook_image::Bitmap>>,
    ) -> Result<&Scene, String> {
        let key = (doc.identity(), doc.revision());
        if self.key != Some(key) || !self.scene_full {
            self.discard_scene();
            self.measurements = Default::default();
            self.begin_build()?;
            rook_protocol::execution_profile::mark("scene.begin");
            let scene = rook_layout::build_with_deadline(doc, styles, images, self.deadline);
            rook_protocol::execution_profile::mark("scene.end");
            let scene = scene?;
            self.charge_shaping(scene.shaped_bytes)?;
            self.scene = Some(scene);
            self.scene_full = true;
            self.key = Some(key);
        }
        self.scene
            .as_ref()
            .ok_or_else(|| "Missing native layout scene".into())
    }
}
pub(super) fn operation(
    host: &mut Host,
    op: &str,
    id: NodeId,
    a: &str,
    b: &str,
) -> Result<Value, String> {
    host.layout.read()?;
    if op == "geometry_hit" {
        let x = a.parse::<f64>().unwrap_or(f64::NAN);
        let y = b.parse::<f64>().unwrap_or(f64::NAN);
        let env = host.styles.environment();
        if !x.is_finite()
            || !y.is_finite()
            || x < 0.
            || y < 0.
            || x >= f64::from(env.width)
            || y >= f64::from(env.height)
        {
            return Ok(Value::Null);
        }
        host.sync_sheets()?;
        let (scene, view) = host.layout.get_view(
            &host.document,
            &mut host.styles,
            &host.images.rasters,
            &mut host.scrolls,
        )?;
        let root = host
            .document
            .node(0)?
            .children
            .iter()
            .copied()
            .find(|&n| host.document.is_html(n, "html"));
        return Ok(json!(
            view.hit(scene, x, y)
                .or(root.filter(|n| !scene.non_pointer.contains(n)))
        ));
    }
    if !matches!(host.document.node(id)?.kind, rook_dom::Kind::Element(_)) {
        return Err("Illegal Element geometry receiver".into());
    }
    if !host.document.connected(id) {
        return Ok(if op == "geometry_rects" {
            json!([])
        } else {
            json!(Rect::default())
        });
    }
    host.sync_sheets()?;
    let (scene, view) = host.layout.get_geometry_view(
        &host.document,
        &mut host.styles,
        &host.images.rasters,
        &mut host.scrolls,
    )?;
    if op == "geometry_rects" {
        let rects = scene.rects.get(&id).map(Vec::as_slice).unwrap_or(&[]);
        if rects.len() > 1024 {
            return Err("geometry result rectangle limit exceeded".into());
        }
        return Ok(json!(
            rects.iter().map(|r| view.rect(id, *r)).collect::<Vec<_>>()
        ));
    }
    if op == "geometry_bounds" {
        return Ok(json!(if scene.rects.contains_key(&id) {
            view.rect(id, scene.bounds(id))
        } else {
            Rect::default()
        }));
    }
    if op == "geometry_content" {
        return Ok(json!(
            scene.boxes.get(&id).map(|b| view.rect(id, b.content))
        ));
    }
    Err("Unknown geometry operation".into())
}

pub(super) fn render_svg(host: &mut Host) -> Result<String, String> {
    host.layout.read()?;
    host.sync_sheets()?;
    let (scene, view) = host.layout.get_view(
        &host.document,
        &mut host.styles,
        &host.images.rasters,
        &mut host.scrolls,
    )?;
    if !view.positions.is_empty() {
        return Err("unsupported SVG scroll projection; use native PNG".into());
    }
    use base64::Engine;
    use std::io::Write;
    let svg = rook_layout::svg::render(scene, &host.document, &mut host.styles)?;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder
        .write_all(svg.as_bytes())
        .map_err(|e| e.to_string())?;
    let compressed = encoder.finish().map_err(|e| e.to_string())?;
    if compressed.len() > 44 * 1024 {
        return Err("SVG transport byte limit exceeded".into());
    }
    Ok(json!({"mime":"image/svg+xml","encoding":"gzip+base64","uncompressed_bytes":svg.len(),"revision":host.document.revision(),"viewport":{"width":host.styles.environment().width,"height":host.styles.environment().height},"data":base64::engine::general_purpose::STANDARD.encode(compressed)}).to_string())
}

pub(super) fn render_pdf(host: &mut Host) -> Result<String, String> {
    host.layout.read()?;
    host.sync_sheets()?;
    let (scene, _) = host.layout.get_view(
        &host.document,
        &mut host.styles,
        &host.images.rasters,
        &mut host.scrolls,
    )?;
    use base64::Engine;
    let pdf = rook_layout::pdf::render(scene, &host.document, &mut host.styles)?;
    if pdf.len() > 256 * 1024 {
        return Err("PDF transport byte limit exceeded".into());
    }
    Ok(json!({
        "mime": "application/pdf",
        "encoding": "base64",
        "bytes": pdf.len(),
        "revision": host.document.revision(),
        "viewport": {
            "width": host.styles.environment().width,
            "height": host.styles.environment().height
        },
        "data": base64::engine::general_purpose::STANDARD.encode(&pdf)
    })
    .to_string())
}

pub(super) fn inspect_a11y(host: &mut Host, visible_only: bool) -> Result<String, String> {
    host.layout.read()?;
    host.sync_sheets()?;
    let (scene, _) = host.layout.get_geometry_view(
        &host.document,
        &mut host.styles,
        &host.images.rasters,
        &mut host.scrolls,
    )?;
    let report = rook_layout::a11y::analyze(scene, &host.document, &mut host.styles, visible_only)?;
    serde_json::to_string(&report).map_err(|e| e.to_string())
}

pub(super) fn extract_markdown(host: &mut Host, selector: Option<&str>) -> Result<String, String> {
    // Use layout-backed hidden-text detection when layout succeeds so visually
    // hidden prompt-injection nodes (opacity:0, white-on-white, 0px font,
    // offscreen) are stripped automatically; fall back cleanly on unsupported CSS.
    let mut invisible = std::collections::BTreeSet::new();
    let mut hidden_text_count = 0usize;
    let mut hidden_text_signals = Vec::new();
    if host.sync_sheets().is_ok()
        && let Ok((scene, _)) = host.layout.get_geometry_view(
            &host.document,
            &mut host.styles,
            &host.images.rasters,
            &mut host.scrolls,
        )
        && let Ok(report) =
            rook_layout::a11y::analyze(scene, &host.document, &mut host.styles, true)
    {
        invisible = report.invisible_nodes;
        hidden_text_count = report.hidden_text_count;
        hidden_text_signals = report.hidden_text_signals;
    }
    let extracted = host.document.extract_markdown(selector, &invisible)?;
    Ok(json!({
        "title": extracted.title,
        "markdown": extracted.markdown,
        "truncated": extracted.truncated,
        "word_count": extracted.word_count,
        "links_count": extracted.links_count,
        "stripped_hidden_nodes": extracted.stripped_hidden_nodes,
        "hidden_text_count": hidden_text_count,
        "hidden_text_signals": hidden_text_signals,
    })
    .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeMap, sync::Arc};

    #[test]
    fn invalid_geometry_releases_image_references_and_preserves_work_counters() {
        let mut doc =
            Document::parse("<!doctype html><img id=photo style='width:16px;height:16px'>")
                .unwrap();
        let photo = doc.find_id("photo").unwrap();
        let bitmap = Arc::new(rook_image::Bitmap {
            width: 1,
            height: 1,
            rgba: Arc::from([3, 13, 23, 255]),
            png: None,
        });
        let reference = Arc::downgrade(&bitmap);
        let mut images = BTreeMap::from([(photo, bitmap)]);
        let mut styles = Styles::default();
        let mut scrolls = super::super::scroll::Scrolls::default();
        let mut layout = Layout::default();
        layout.read().unwrap();
        let (scene, _) = layout
            .get_view(&doc, &mut styles, &images, &mut scrolls)
            .unwrap();
        assert_eq!(scene.images.len(), 1);

        layout.discard_stale(&doc, scrolls.serial);
        assert!(layout.view.is_some());
        scrolls.serial += 1;
        layout.discard_stale(&doc, scrolls.serial);
        assert!(layout.scene.is_some() && layout.view.is_none());
        layout
            .get_view(&doc, &mut styles, &images, &mut scrolls)
            .unwrap();
        assert_eq!(layout.builds, 1);

        doc.set_attr(photo, "src", "").unwrap();
        images.remove(&photo);
        assert!(reference.upgrade().is_some());
        layout.discard_stale(&doc, scrolls.serial);
        assert!(reference.upgrade().is_none());
        assert!(layout.scene.is_none() && layout.view.is_none());
        assert_eq!((layout.reads, layout.builds), (1, 1));

        let (scene, _) = layout
            .get_view(&doc, &mut styles, &images, &mut scrolls)
            .unwrap();
        assert!(scene.images.is_empty());
    }

    #[test]
    fn expired_native_builds_publish_no_geometry() {
        let mut doc =
            Document::parse(&format!("<div id=x>old</div>{}", "<!--pad-->".repeat(4200))).unwrap();
        let id = doc.find_id("x").unwrap();
        let mut styles = Styles::default();
        let images = BTreeMap::new();
        let mut layout = Layout::default();
        layout
            .scroll_metrics(&doc, &mut styles, &images)
            .unwrap()
            .unwrap();
        doc.set_attr(id, "style", "height:130px").unwrap();
        layout.deadline = Some(std::time::Instant::now());
        assert!(
            matches!(layout.scroll_metrics(&doc,&mut styles,&images),Err(e) if e=="execution deadline exceeded")
        );
        assert!(!layout.measurements.is_current(&doc, &styles));
        assert!(
            matches!(layout.get(&doc,&mut styles,&images),Err(e) if e=="execution deadline exceeded")
        );
        assert!(layout.scene.is_none() && layout.key.is_none());
        layout.deadline = None;
        layout.get(&doc, &mut styles, &images).unwrap();
        assert_eq!(layout.builds, 4);
    }

    #[test]
    fn scroll_queries_reuse_only_current_metrics_and_upgrade_to_paint() {
        let mut doc=Document::parse(&format!("<div id=outer style='width:100px;height:30px;overflow:auto'><div id=c style='height:120px;background:red'>hello</div></div>{}", "<!--pad-->".repeat(4200))).unwrap();
        let outer = doc.find_id("outer").unwrap();
        let c = doc.find_id("c").unwrap();
        let mut styles = Styles::default();
        let images = BTreeMap::new();
        let mut layout = Layout::default();
        for _ in 0..2 {
            let m = layout
                .scroll_metrics(&doc, &mut styles, &images)
                .unwrap()
                .unwrap();
            assert_eq!(m.info(outer, outer).0.height, 120.);
        }
        assert_eq!(layout.builds, 1);
        assert!(layout.scene.is_none());
        let work = layout.shaped;
        assert!(work > 0);
        doc.set_attr(c, "style", "height:200px;background-color:red")
            .unwrap();
        assert_eq!(
            layout
                .scroll_metrics(&doc, &mut styles, &images)
                .unwrap()
                .unwrap()
                .info(outer, outer)
                .0
                .height,
            200.
        );
        assert_eq!(layout.shaped, 2 * work);
        let mut scrolls = super::super::scroll::Scrolls::default();
        let (scene, view) = layout
            .get_view(&doc, &mut styles, &images, &mut scrolls)
            .unwrap();
        assert_eq!(view.scroll_boxes[&outer].height, 200.);
        assert_eq!(view.hit(scene, 12., 26.), Some(c));
        assert!(!scene.text.is_empty());
        assert!(
            !rook_layout::raster::render_view(scene, &doc, &mut styles, view)
                .unwrap()
                .is_empty()
        );
        assert!(
            layout
                .scroll_metrics(&doc, &mut styles, &images)
                .unwrap()
                .is_none()
        );
        assert_eq!((layout.builds, layout.shaped), (3, 3 * work));
        doc.set_text(c, "updated").unwrap();
        layout.shaped = 16 * 1024 * 1024;
        assert!(
            matches!(layout.scroll_metrics(&doc,&mut styles,&images),Err(e) if e.contains("shaping budget"))
        );
        assert!(!layout.measurements.is_current(&doc, &styles));
        layout.builds = 128;
        assert!(
            matches!(layout.scroll_metrics(&doc,&mut styles,&images),Err(e) if e.contains("rebuild budget"))
        );
    }
}
