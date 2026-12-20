//! Document-local stylesheet graphs. Only typed broker events perform IO.
use crate::dom::Host;
use rook_protocol::{CorsMode, ModuleKind, ResourceKind, ResourceReply, ScriptRequest};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
#[derive(Clone, PartialEq)]
struct Key {
    source: String,
    inline: bool,
    cors: CorsMode,
    integrity: Option<String>,
    encoding: String,
}
struct Root {
    key: Key,
    id: usize,
    version: usize,
    media: bool,
    parser: bool,
    complete: bool,
    notified: bool,
    urls: BTreeMap<(String, String), usize>,
}
struct Entry {
    node: usize,
    version: usize,
    url: String,
    source: Option<rook_dom::StyleSource>,
    children: Vec<usize>,
    pending: bool,
    failed: bool,
    encoding: String,
}
#[derive(Default)]
pub(super) struct Sheets {
    roots: BTreeMap<usize, Root>,
    entries: Vec<Entry>,
    pending: BTreeMap<u64, usize>,
    requests: Vec<ScriptRequest>,
    parser_nodes: BTreeSet<usize>,
    revision: Option<u64>,
    versions: usize,
    resources: usize,
    bytes: usize,
    pub events: VecDeque<(usize, bool)>,
}
fn media(
    doc: &rook_dom::Document,
    node: usize,
    environment: rook_css::Environment,
) -> Result<bool, String> {
    let m = doc.attr_ns(node, "", "media")?.unwrap_or("").trim();
    environment.matches(m)
}
impl Sheets {
    pub fn parser_node(&mut self, id: usize) {
        self.parser_nodes.insert(id);
        self.revision = None;
    }
    pub fn receives(&self, token: u64) -> bool {
        self.pending.contains_key(&token)
    }
    pub fn pending(&self) -> bool {
        self.roots.values().any(|r| !r.complete) || !self.events.is_empty()
    }
    pub fn blocks_node(&self, node: usize) -> bool {
        self.roots
            .get(&node)
            .is_some_and(|r| r.parser && r.media && !r.complete)
    }
    pub fn blocking(&self) -> bool {
        self.roots
            .values()
            .any(|r| r.parser && r.media && !r.complete)
    }
    pub fn take_requests(&mut self) -> Vec<ScriptRequest> {
        std::mem::take(&mut self.requests)
    }
    fn charge(&mut self, bytes: usize) -> Result<(), String> {
        self.bytes = self.bytes.saturating_add(bytes);
        if self.bytes > rook_protocol::MAX_STYLE_TOTAL_BYTES {
            Err("stylesheet lifetime source budget exceeded".into())
        } else {
            Ok(())
        }
    }
    fn retire(&mut self, host: &mut Host, node: usize) -> Result<(), String> {
        if let Some(old) = self.roots.remove(&node) {
            for entry in &mut self.entries {
                if entry.node == node && entry.version == old.version {
                    entry.source = None;
                    entry.children.clear();
                    entry.pending = false;
                }
            }
            host.styles.set_sheet(&mut host.document, node, None)?;
        }
        Ok(())
    }
    pub fn sync(&mut self, host: &mut Host) -> Result<(), String> {
        if self.revision == Some(host.document.revision()) {
            return Ok(());
        }
        let mut descriptors = Vec::new();
        if host.style_external && host.navigation.is_none() {
            for node in host.document.descendants(0) {
                let inline = host.document.is_html(node, "style")
                    || (host.document.node(node)?.namespace == rook_dom::Namespace::Svg
                        && matches!(&host.document.node(node)?.kind,rook_dom::Kind::Element(t) if t=="style"));
                let link = host.document.is_html(node, "link");
                if inline && !host.styles.inline_elements_allowed() || !inline && !link {
                    continue;
                }
                let doc = &host.document;
                let ty = doc.attr_ns(node, "", "type")?.unwrap_or("");
                if !ty.is_empty() && !ty.eq_ignore_ascii_case("text/css") {
                    continue;
                }
                let (source, cors, integrity) = if inline {
                    (doc.text_content(node)?, CorsMode::None, None)
                } else {
                    let rel = doc.attr_ns(node, "", "rel")?.unwrap_or("");
                    if !rel
                        .split_ascii_whitespace()
                        .any(|r| r.eq_ignore_ascii_case("stylesheet"))
                        || rel
                            .split_ascii_whitespace()
                            .any(|r| r.eq_ignore_ascii_case("alternate"))
                        || doc.attr_ns(node, "", "disabled")?.is_some()
                    {
                        continue;
                    }
                    let Some(href) = doc
                        .attr_ns(node, "", "href")?
                        .filter(|v| !v.trim().is_empty())
                    else {
                        continue;
                    };
                    let cors = match doc.attr_ns(node, "", "crossorigin")? {
                        None => CorsMode::None,
                        Some(v) if v.eq_ignore_ascii_case("use-credentials") => {
                            CorsMode::Credentials
                        }
                        _ => CorsMode::Anonymous,
                    };
                    (
                        host.resolve_html(href)?,
                        cors,
                        doc.attr_ns(node, "", "integrity")?.map(String::from),
                    )
                };
                if inline && source.is_empty() {
                    continue;
                }
                if !inline
                    && (source.len() > 4096
                        || integrity.as_ref().is_some_and(|v| v.len() > 64 * 1024))
                {
                    return Err("stylesheet URL/integrity metadata limit exceeded".into());
                }
                descriptors.push((
                    node,
                    Key {
                        source,
                        inline,
                        cors,
                        integrity,
                        encoding: if inline {
                            doc.character_encoding().into()
                        } else {
                            crate::encoding::element_fallback(doc, node)?.name().into()
                        },
                    },
                    media(doc, node, host.styles.environment())?,
                ));
            }
        }
        let present = descriptors
            .iter()
            .map(|(node, _, _)| *node)
            .collect::<BTreeSet<_>>();
        for node in self
            .roots
            .keys()
            .copied()
            .filter(|n| !present.contains(n))
            .collect::<Vec<_>>()
        {
            self.retire(host, node)?;
        }
        for (node, key, media) in descriptors {
            if self.roots.get(&node).is_some_and(|r| r.key == key) {
                self.roots.get_mut(&node).unwrap().media = media;
                continue;
            }
            self.retire(host, node)?;
            self.versions += 1;
            if self.versions > 128 {
                return Err("stylesheet version budget exceeded".into());
            }
            let version = self.versions;
            let id = self.entries.len();
            self.entries.push(Entry {
                node,
                version,
                url: if key.inline {
                    host.base_url()?.into()
                } else {
                    key.source.clone()
                },
                source: None,
                children: Vec::new(),
                pending: false,
                failed: false,
                encoding: key.encoding.clone(),
            });
            let mut urls = BTreeMap::new();
            if !key.inline {
                urls.insert((key.source.clone(), key.encoding.clone()), id);
            }
            self.roots.insert(
                node,
                Root {
                    key: key.clone(),
                    id,
                    version,
                    media,
                    parser: self.parser_nodes.contains(&node),
                    complete: false,
                    notified: false,
                    urls,
                },
            );
            if key.inline {
                self.charge(key.source.len())?;
                self.entries[id].source = Some(rook_dom::StyleSource::new(
                    key.source,
                    url::Url::parse(&self.entries[id].url)
                        .ok()
                        .map(std::rc::Rc::new),
                ));
                self.discover(host, id)?;
            } else {
                self.request(host, id, key.cors, key.integrity)?;
            }
        }
        self.refresh(host)?;
        self.revision = Some(host.document.revision());
        Ok(())
    }
    fn request(
        &mut self,
        host: &mut Host,
        id: usize,
        cors: CorsMode,
        integrity: Option<String>,
    ) -> Result<(), String> {
        if self.resources >= rook_protocol::MAX_STYLE_RESOURCES {
            return Err("stylesheet resource budget exceeded".into());
        }
        let token = rook_protocol::STYLE_TOKEN_START + self.resources as u64;
        self.resources += 1;
        self.pending.insert(token, id);
        self.entries[id].pending = true;
        let request = ScriptRequest {
            fallback_encoding: (self.entries[id].encoding != "UTF-8")
                .then(|| self.entries[id].encoding.clone()),
            kind: ResourceKind::Stylesheet,
            token,
            url: self.entries[id].url.clone(),
            cors,
            integrity,
            module: false,
            module_kind: ModuleKind::JavaScript,
        };
        if let Some((generation, sender)) = &host.script_events {
            sender
                .try_send(rook_protocol::WorkerOutput::Resource {
                    generation: *generation,
                    request,
                })
                .map_err(|_| "stylesheet resource event queue limit exceeded")?;
        } else {
            self.requests.push(request);
        }
        Ok(())
    }
    fn discover(&mut self, host: &mut Host, id: usize) -> Result<(), String> {
        let urls = rook_css::imports(
            self.entries[id]
                .source
                .as_ref()
                .map_or("", |sheet| sheet.text.as_str()),
        )?;
        let node = self.entries[id].node;
        let base = url::Url::parse(&self.entries[id].url).map_err(|e| e.to_string())?;
        let encoding = self.entries[id].encoding.clone();
        for url in urls {
            let url = match base.join(&url) {
                Ok(url) if url.as_str().len() <= 4096 => String::from(url),
                _ => {
                    self.entries[id].failed = true;
                    continue;
                }
            };
            let existing = self.roots[&node]
                .urls
                .get(&(url.clone(), encoding.clone()))
                .copied();
            let child = if let Some(child) = existing {
                child
            } else {
                let child = self.entries.len();
                let version = self.entries[id].version;
                self.entries.push(Entry {
                    node,
                    version,
                    url: url.clone(),
                    source: None,
                    children: Vec::new(),
                    pending: false,
                    failed: false,
                    encoding: encoding.clone(),
                });
                self.roots
                    .get_mut(&node)
                    .unwrap()
                    .urls
                    .insert((url, encoding.clone()), child);
                // CSS imports use no-CORS; they do not inherit a link element's CORS attribute.
                self.request(host, child, CorsMode::None, None)?;
                child
            };
            self.entries[id].children.push(child);
        }
        Ok(())
    }
    pub fn receive(&mut self, host: &mut Host, reply: &ResourceReply) -> Result<(), String> {
        let id = self
            .pending
            .remove(&reply.token)
            .ok_or("unknown stylesheet response token")?;
        if reply.source.is_some() == reply.error.is_some()
            || reply.image.is_some()
            || reply.source.is_none() && reply.encoding.is_some()
        {
            return Err("invalid stylesheet response shape".into());
        }
        if let Some(source) = &reply.source {
            self.charge(source.len())?;
        }
        let node = self.entries[id].node;
        self.entries[id].pending = false;
        if !host.style_external
            || !self
                .roots
                .get(&node)
                .is_some_and(|r| r.version == self.entries[id].version)
        {
            return Ok(());
        }
        if let Some(source) = &reply.source {
            let final_url = reply
                .url
                .as_ref()
                .ok_or("stylesheet response missing final URL")?;
            let url = url::Url::parse(final_url).map_err(|_| "invalid stylesheet response URL")?;
            if !matches!(url.scheme(), "http" | "https")
                || !url.username().is_empty()
                || url.password().is_some()
                || final_url.len() > 4096
            {
                return Err("invalid stylesheet transport URL".into());
            }
            self.entries[id].url = final_url.clone();
            let fallback = self.entries[id].encoding.clone();
            let encoding = reply.encoding.as_deref().unwrap_or("UTF-8");
            crate::encoding::canonical(encoding)?;
            self.entries[id].encoding = encoding.into();
            self.roots
                .get_mut(&node)
                .unwrap()
                .urls
                .entry((final_url.clone(), fallback))
                .or_insert(id);
            self.entries[id].source = Some(rook_dom::StyleSource::new(
                source.clone(),
                Some(std::rc::Rc::new(url)),
            ));
            self.discover(host, id)?;
        } else {
            self.entries[id].failed = true;
            host.warn(format!(
                "Stylesheet failed: {}",
                reply.error.as_deref().unwrap_or("unknown error")
            ));
        }
        self.refresh(host)?;
        self.revision = Some(host.document.revision());
        Ok(())
    }
    fn walk(
        &self,
        id: usize,
        path: &mut BTreeSet<usize>,
        out: &mut Vec<rook_dom::StyleSource>,
        pending: &mut bool,
        failed: &mut bool,
    ) -> Result<(), String> {
        if !path.insert(id) {
            return Ok(());
        }
        let e = &self.entries[id];
        *pending |= e.pending;
        *failed |= e.failed;
        for &child in &e.children {
            self.walk(child, path, out, pending, failed)?;
        }
        if let Some(source) = &e.source {
            out.push(source.clone());
            if out.len() > 128
                || out.iter().map(|sheet| sheet.text.len()).sum::<usize>()
                    > rook_protocol::MAX_STYLE_TOTAL_BYTES
            {
                return Err("stylesheet applied graph budget exceeded".into());
            }
        }
        path.remove(&id);
        Ok(())
    }
    fn refresh(&mut self, host: &mut Host) -> Result<(), String> {
        for node in self.roots.keys().copied().collect::<Vec<_>>() {
            let root = &self.roots[&node];
            let mut sources = Vec::new();
            let mut pending = false;
            let mut failed = false;
            self.walk(
                root.id,
                &mut BTreeSet::new(),
                &mut sources,
                &mut pending,
                &mut failed,
            )?;
            if pending {
                sources.clear();
            }
            // Plain inline style stays in the native DOM fast path, with no duplicate source storage.
            let plain = root.key.inline && self.entries[root.id].children.is_empty();
            host.styles.set_sheet_sources(
                &mut host.document,
                node,
                if !root.media || plain {
                    None
                } else {
                    Some(sources)
                },
            )?;
            let root = self.roots.get_mut(&node).unwrap();
            root.complete = !pending;
            if root.complete && !root.notified {
                root.notified = true;
                self.events.push_back((node, !failed));
            }
        }
        Ok(())
    }
}
impl Host {
    pub fn sync_sheets(&mut self) -> Result<(), String> {
        let mut sheets = std::mem::take(&mut self.sheets);
        let result = sheets.sync(self);
        self.sheets = sheets;
        result?;
        self.sync_images()
    }
    pub fn receive_sheet(&mut self, reply: &ResourceReply) -> Result<(), String> {
        self.sync_sheets()?;
        let mut sheets = std::mem::take(&mut self.sheets);
        let result = sheets.receive(self, reply);
        self.sheets = sheets;
        result
    }
}
