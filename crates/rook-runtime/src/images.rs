//! Document-local raster requests/state. Only typed broker messages do network IO.
use crate::dom::Host;
use rook_protocol::{
    CorsMode, ImageSource, ModuleKind, ResourceKind, ResourceReply, ScriptRequest,
};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
};
#[derive(Clone, PartialEq)]
struct Key {
    url: String,
    cors: CorsMode,
    allowed: bool,
}
struct Entry {
    key: Key,
    version: usize,
    complete: bool,
    failed: bool,
}
#[derive(Default)]
pub(crate) struct Images {
    entries: BTreeMap<usize, Entry>,
    pending: BTreeMap<u64, (usize, usize)>,
    pub rasters: BTreeMap<usize, Arc<rook_image::Bitmap>>,
    requests: Vec<ScriptRequest>,
    pub events: VecDeque<(usize, usize, &'static str)>,
    revision: Option<u64>,
    versions: usize,
    resources: usize,
    bytes: usize,
    decoded: usize,
    visits: usize,
    scanned: usize,
    nodes: Vec<usize>,
}
impl Images {
    pub fn receives(&self, token: u64) -> bool {
        self.pending.contains_key(&token)
    }
    pub fn take_requests(&mut self) -> Vec<ScriptRequest> {
        std::mem::take(&mut self.requests)
    }
    pub fn pending(&self) -> bool {
        self.entries.values().any(|e| !e.complete) || !self.events.is_empty()
    }
    fn template(doc: &rook_dom::Document, id: usize) -> Result<bool, String> {
        let mut at = Some(id);
        while let Some(n) = at {
            let node = doc.node(n)?;
            if node.template_host.is_some() {
                return Ok(true);
            }
            at = node.parent;
        }
        Ok(false)
    }
    pub fn sync(&mut self, host: &mut Host) -> Result<(), String> {
        if self.revision == Some(host.document.revision()) {
            return Ok(());
        }
        for id in self.scanned..host.document.len() {
            if host.document.is_html(id, "img") {
                self.nodes.push(id);
            }
        }
        self.scanned = host.document.len();
        for id in self.nodes.clone() {
            self.visits += 1;
            if self.visits > 4_000_000 {
                return Err("image discovery work budget exceeded".into());
            }
            let src = host
                .document
                .attr_ns(id, "", "src")?
                .unwrap_or("")
                .trim()
                .to_string();
            if src.is_empty() && !self.entries.contains_key(&id) {
                continue;
            }
            let allowed = host.scripts_allowed
                && host.navigation.is_none()
                && host.document.node_document(id)? == 0
                && !Self::template(&host.document, id)?;
            let url = if src.is_empty() {
                String::new()
            } else {
                host.resolve_html(&src).unwrap_or_else(|_| src.clone())
            };
            let cors = match host.document.attr_ns(id, "", "crossorigin")? {
                None => CorsMode::None,
                Some(v) if v.eq_ignore_ascii_case("use-credentials") => CorsMode::Credentials,
                _ => CorsMode::Anonymous,
            };
            let key = Key { url, cors, allowed };
            if self.entries.get(&id).is_some_and(|e| e.key == key) {
                continue;
            }
            self.versions += 1;
            if self.versions > 128 {
                return Err("image version budget exceeded".into());
            }
            self.rasters.remove(&id);
            let version = self.versions;
            let missing = src.is_empty();
            let blocked = !allowed || missing;
            self.entries.insert(
                id,
                Entry {
                    key: key.clone(),
                    version,
                    complete: blocked,
                    failed: !missing && blocked,
                },
            );
            self.events.push_back((id, version, "image_reset"));
            if blocked {
                if !missing {
                    self.events.push_back((id, version, "image_error"));
                }
                continue;
            }
            if self.resources >= rook_protocol::MAX_IMAGE_RESOURCES {
                return Err("image resource budget exceeded".into());
            }
            let token = rook_protocol::IMAGE_TOKEN_START + self.resources as u64;
            self.resources += 1;
            self.pending.insert(token, (id, version));
            let request = ScriptRequest {
                fallback_encoding: None,
                kind: ResourceKind::Image,
                token,
                url: key.url,
                cors,
                integrity: None,
                module: false,
                module_kind: ModuleKind::JavaScript,
            };
            if let Some((generation, sender)) = &host.script_events {
                sender
                    .try_send(rook_protocol::WorkerOutput::Resource {
                        generation: *generation,
                        request,
                    })
                    .map_err(|_| "image resource event queue limit exceeded")?;
            } else {
                self.requests.push(request);
            }
        }
        self.revision = Some(host.document.revision());
        Ok(())
    }
    fn decode(&mut self, source: &ImageSource) -> Result<Arc<rook_image::Bitmap>, String> {
        use base64::Engine;
        if source.bytes > rook_protocol::MAX_IMAGE_BYTES || source.data.len() > 256 * 1024 {
            return Err("image delivery byte budget exceeded".into());
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&source.data)
            .map_err(|_| "invalid image base64")?;
        if bytes.len() != source.bytes {
            return Err("image delivery byte size mismatch".into());
        }
        self.bytes = self.bytes.saturating_add(bytes.len());
        if self.bytes > rook_protocol::MAX_IMAGE_TOTAL_BYTES {
            return Err("image document encoded budget exceeded".into());
        }
        let bitmap =
            rook_image::decode_with_budget(&bytes, &source.mime, 32 * 1024 * 1024 - self.decoded)?;
        self.decoded = self.decoded.saturating_add(bitmap.rgba.len());
        Ok(Arc::new(bitmap))
    }
    pub fn receive(&mut self, host: &mut Host, reply: &ResourceReply) -> Result<(), String> {
        if reply.encoding.is_some()
            || reply.source.is_some()
            || reply.image.is_some() == reply.error.is_some()
        {
            return Err("image reply payload type/state mismatch".into());
        }
        let (id, version) = self
            .pending
            .remove(&reply.token)
            .ok_or("unexpected/replayed image token")?;
        if !self
            .entries
            .get(&id)
            .is_some_and(|e| e.version == version && !e.complete && e.key.allowed)
        {
            return Ok(());
        }
        let outcome = reply
            .image
            .as_ref()
            .ok_or_else(|| reply.error.clone().unwrap_or_default())
            .and_then(|s| self.decode(s));
        let ok = match outcome {
            Ok(bitmap) => {
                self.rasters.insert(id, bitmap);
                true
            }
            Err(error) => {
                host.warn(format!(
                    "Image failed: {}",
                    error.chars().take(256).collect::<String>()
                ));
                false
            }
        };
        let entry = self.entries.get_mut(&id).unwrap();
        entry.complete = true;
        entry.failed = !ok;
        self.events
            .push_back((id, version, if ok { "image_load" } else { "image_error" }));
        host.document.notify_style_changed();
        self.revision = None;
        Ok(())
    }
    pub fn info(&self, id: usize) -> serde_json::Value {
        let entry = self.entries.get(&id);
        let b = self.rasters.get(&id);
        serde_json::json!({"version":entry.map_or(0,|e|e.version),"complete":entry.is_none_or(|e|e.complete),"failed":entry.is_some_and(|e|e.failed),"decoded":b.is_some(),"naturalWidth":b.map_or(0,|b|b.width),"naturalHeight":b.map_or(0,|b|b.height),"currentSrc":entry.filter(|e|e.key.allowed).map_or("",|e|e.key.url.as_str())})
    }
    pub fn next_event(&mut self) -> Option<(usize, &'static str)> {
        while let Some((id, version, kind)) = self.events.pop_front() {
            if self.entries.get(&id).is_some_and(|e| e.version == version) {
                return Some((id, kind));
            }
        }
        None
    }
}
impl Host {
    pub fn sync_images(&mut self) -> Result<(), String> {
        let mut images = std::mem::take(&mut self.images);
        let result = images.sync(self);
        self.images = images;
        result
    }
    pub fn receive_image(&mut self, reply: &ResourceReply) -> Result<(), String> {
        self.sync_images()?;
        let mut images = std::mem::take(&mut self.images);
        let result = images.receive(self, reply);
        self.images = images;
        result
    }
}
pub(super) fn operation(host: &mut Host, op: &str, id: usize) -> Result<serde_json::Value, String> {
    if !host.document.is_html(id, "img") {
        return Err("Illegal HTMLImageElement receiver".into());
    }
    host.sync_images()?;
    if op == "image_info" {
        return Ok(host.images.info(id));
    }
    if matches!(op, "image_width" | "image_height") {
        let dimension = if op == "image_width" {
            "width"
        } else {
            "height"
        };
        if host.document.connected(id)
            && host
                .styles
                .computed(&host.document, id)?
                .values
                .get("display")
                .is_none_or(|d| d != "none")
        {
            let r = crate::geometry::operation(host, "geometry_content", id, "", "")?;
            if !r.is_null() {
                return Ok(serde_json::json!(
                    r[dimension].as_f64().unwrap_or(0.).round().max(0.) as u32
                ));
            }
        }
        if let Some(n) = host
            .document
            .attr_ns(id, "", dimension)?
            .and_then(|s| s.trim().parse::<u32>().ok())
        {
            return Ok(serde_json::json!(n));
        }
        return Ok(host.images.info(id)[if dimension == "width" {
            "naturalWidth"
        } else {
            "naturalHeight"
        }]
        .clone());
    }
    Err("unknown image operation".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    #[test]
    fn delivery_metadata_and_document_pixel_credits_are_native() {
        let p = include_bytes!("../../../benchmarks/fixtures/images/checker.png");
        let mut images = Images::default();
        let mut source = ImageSource {
            mime: "image/png".into(),
            data: base64::engine::general_purpose::STANDARD.encode(p),
            bytes: p.len(),
        };
        let b = images.decode(&source).unwrap();
        assert_eq!(b.rgba.len(), 40 * 24 * 4);
        source.bytes += 1;
        assert!(
            images
                .decode(&source)
                .unwrap_err()
                .contains("size mismatch")
        );
        source.bytes -= 1;
        source.data = "!".into();
        assert!(images.decode(&source).unwrap_err().contains("base64"));
        source.data = base64::engine::general_purpose::STANDARD.encode(p);
        images.decoded = 32 * 1024 * 1024;
        assert!(
            images
                .decode(&source)
                .unwrap_err()
                .contains("pixel/dimension")
        );
        images.decoded = 0;
        images.bytes = rook_protocol::MAX_IMAGE_TOTAL_BYTES;
        assert!(
            images
                .decode(&source)
                .unwrap_err()
                .contains("encoded budget")
        );
    }
}
