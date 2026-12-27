//! Presentation-only assets, scoped to the current document and typed broker credit.
use crate::dom::Host;
use rook_layout::MaskBitmap;
use rook_protocol::{
    CorsMode, MASK_TOKEN_START, MAX_IMAGE_BYTES, MAX_IMAGE_TOTAL_BYTES, MAX_MASK_RESOURCES,
    ModuleKind, ResourceKind, ResourceReply, ScriptRequest,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Default)]
pub(crate) struct Masks {
    seen: BTreeSet<String>,
    pending: BTreeMap<u64, String>,
    pub assets: BTreeMap<String, Arc<MaskBitmap>>,
    requests: Vec<ScriptRequest>,
    revision: Option<u64>,
    bytes: usize,
    decoded: usize,
}

impl Masks {
    pub fn pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn receives(&self, token: u64) -> bool {
        self.pending.contains_key(&token)
    }

    pub fn take_requests(&mut self) -> Vec<ScriptRequest> {
        std::mem::take(&mut self.requests)
    }

    fn sync(&mut self, host: &mut Host) -> Result<(), String> {
        if host.navigation.is_some() || self.revision == Some(host.document.revision()) {
            return Ok(());
        }
        self.revision = Some(host.document.revision());
        if !host.styles.may_have_masks(&host.document)? {
            return Ok(());
        }
        host.styles.set_asset_base(host.base_url().ok());
        if !host.mask_images {
            return Ok(());
        }
        for url in host.styles.mask_urls(&host.document, MAX_MASK_RESOURCES)? {
            if self.seen.len() >= MAX_MASK_RESOURCES {
                break;
            }
            if self.seen.contains(&url) {
                continue;
            }
            let Ok(parsed) = url::Url::parse(&url) else {
                continue;
            };
            if !matches!(parsed.scheme(), "http" | "https")
                || parsed.fragment().is_some()
                || !parsed.username().is_empty()
                || parsed.password().is_some()
                || url.len() > 4096
            {
                continue;
            }
            let token = MASK_TOKEN_START + self.seen.len() as u64;
            self.seen.insert(url.clone());
            self.pending.insert(token, url.clone());
            let request = ScriptRequest {
                fallback_encoding: None,
                kind: ResourceKind::Mask,
                token,
                url,
                cors: CorsMode::Anonymous,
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
                    .map_err(|_| "CSS mask event queue limit exceeded")?;
            } else {
                self.requests.push(request);
            }
        }
        Ok(())
    }

    fn receive(&mut self, host: &mut Host, reply: &ResourceReply) -> Result<(), String> {
        let url = self
            .pending
            .remove(&reply.token)
            .ok_or("unknown CSS mask response")?;
        if reply.source.is_some()
            || reply.encoding.is_some()
            || reply.image.is_some() == reply.error.is_some()
        {
            return Err("invalid CSS mask response shape".into());
        }
        let Some(source) = &reply.image else {
            return Ok(());
        };
        if source.bytes > MAX_IMAGE_BYTES || source.data.len() > 256 * 1024 {
            return Err("CSS mask delivery byte limit exceeded".into());
        }
        let raw = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &source.data)
            .map_err(|_| "invalid CSS mask base64")?;
        if raw.len() != source.bytes {
            return Err("invalid CSS mask byte count".into());
        }
        self.bytes = self.bytes.saturating_add(raw.len());
        if self.bytes > MAX_IMAGE_TOTAL_BYTES {
            return Err("CSS mask document delivery limit exceeded".into());
        }
        if host.mask_images {
            let budget = (8 * 1024 * 1024usize).saturating_sub(self.decoded);
            if let Ok(asset) = rook_layout::raster::decode_mask(&raw, &source.mime, budget) {
                self.decoded = self.decoded.saturating_add(asset.retained_bytes());
                self.assets.insert(url, Arc::new(asset));
                host.frames.invalidate();
            }
        }
        Ok(())
    }
}

impl Host {
    pub(crate) fn sync_masks(&mut self) -> Result<(), String> {
        let mut masks = std::mem::take(&mut self.masks);
        let result = masks.sync(self);
        self.masks = masks;
        result
    }

    pub(crate) fn receive_mask(&mut self, reply: &ResourceReply) -> Result<(), String> {
        let mut masks = std::mem::take(&mut self.masks);
        let result = masks.receive(self, reply);
        self.masks = masks;
        result
    }
}
