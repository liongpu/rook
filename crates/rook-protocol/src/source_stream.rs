//! Bounded text transfers over unchanged-size NDJSON frames. The stdin reader
//! assembles data before the main command queue, preserving the cookie RPC lane.
use crate::*;
use std::collections::{BTreeMap, BTreeSet};
pub const SOURCE_CHUNK_BYTES: usize = 32 * 1024;
// Script and style tokens are nonzero. A document body uses the same byte
// fragments but is assembled into Load rather than a resource delivery.
const DOCUMENT_TOKEN: u64 = 0;

fn document_limit(request: &Request) -> usize {
    if request.document_encoding.is_some() {
        rook_dom::MAX_DOCUMENT_BYTES
    } else {
        rook_dom::MAX_HTML_BYTES
    }
}

fn limits(token: u64) -> Result<(usize, usize, bool), String> {
    if (1..=MAX_SCRIPT_RESOURCES as u64).contains(&token) {
        Ok((MAX_SCRIPT_RESOURCE_BYTES, MAX_PAGE_SCRIPT_BYTES, false))
    } else if (STYLE_TOKEN_START..STYLE_TOKEN_START + MAX_STYLE_RESOURCES as u64).contains(&token) {
        Ok((MAX_SOURCE_BYTES, MAX_STYLE_TOTAL_BYTES, true))
    } else {
        Err("invalid text transfer token".into())
    }
}
fn frame(input: &WorkerInput) -> Result<Vec<u8>, String> {
    let mut bytes = serde_json::to_vec(input).map_err(|e| e.to_string())?;
    if bytes.len() >= MAX_REQUEST_BYTES {
        return Err("worker frame size limit exceeded".into());
    }
    bytes.push(b'\n');
    Ok(bytes)
}
/// Small controls keep their previous wire shape. Large text is serialized one
/// scalar-aligned fragment at a time; the callback owns queue/backpressure rules.
pub fn emit_worker_input(
    input: WorkerInput,
    mut send: impl FnMut(Vec<u8>, bool) -> Result<(), String>,
) -> Result<(), String> {
    let id = input.id;
    let (generation, resume, mut reply) = match input.command {
        WorkerCommand::Load {
            generation,
            mut request,
            storage,
            inline_csp_sha256,
            style_access,
            user_agent_override,
            language_override,
        } if request
            .html
            .as_ref()
            .is_some_and(|html| html.len() > SOURCE_CHUNK_BYTES) =>
        {
            let source = request.html.take().ok_or("missing document body")?;
            if source.len() > document_limit(&request) || id.is_none() {
                return Err("invalid document transfer size/routing".into());
            }
            send(
                frame(&WorkerInput {
                    id,
                    command: WorkerCommand::DocumentStart {
                        generation,
                        bytes: source.len(),
                        request,
                        storage,
                        inline_csp_sha256,
                        style_access,
                        user_agent_override,
                        language_override,
                    },
                })?,
                true,
            )?;
            return emit_chunks(id, generation, DOCUMENT_TOKEN, &source, send);
        }
        WorkerCommand::Deliver { generation, reply } => (generation, false, reply),
        WorkerCommand::Resume { generation, reply } => (generation, true, reply),
        command => return send(frame(&WorkerInput { id, command })?, false),
    };
    if reply
        .source
        .as_ref()
        .is_none_or(|s| s.len() <= SOURCE_CHUNK_BYTES)
    {
        let command = if resume {
            WorkerCommand::Resume { generation, reply }
        } else {
            WorkerCommand::Deliver { generation, reply }
        };
        return send(frame(&WorkerInput { id, command })?, true);
    }
    let source = reply.source.take().ok_or("missing transfer source")?;
    let (cap, _, _) = limits(reply.token)?;
    if source.len() > cap || reply.error.is_some() || reply.image.is_some() {
        return Err("invalid text transfer source shape/size".into());
    }
    if resume != id.is_some() {
        return Err("invalid text transfer routing".into());
    }
    let token = reply.token;
    send(
        frame(&WorkerInput {
            id,
            command: WorkerCommand::SourceStart {
                generation,
                resume,
                bytes: source.len(),
                reply,
            },
        })?,
        true,
    )?;
    emit_chunks(id, generation, token, &source, send)
}

fn emit_chunks(
    id: Option<u64>,
    generation: u64,
    token: u64,
    source: &str,
    mut send: impl FnMut(Vec<u8>, bool) -> Result<(), String>,
) -> Result<(), String> {
    let mut offset = 0;
    while offset < source.len() {
        let mut end = source.len().min(offset + SOURCE_CHUNK_BYTES);
        while !source.is_char_boundary(end) {
            end -= 1;
        }
        let fragment = source[offset..end].to_owned();
        send(
            frame(&WorkerInput {
                id,
                command: WorkerCommand::SourceChunk {
                    generation,
                    token,
                    offset,
                    source: fragment,
                },
            })?,
            true,
        )?;
        offset = end;
    }
    send(
        frame(&WorkerInput {
            id,
            command: WorkerCommand::SourceEnd { generation, token },
        })?,
        true,
    )
}

struct Partial {
    id: Option<u64>,
    resume: bool,
    expected: usize,
    reply: ResourceReply,
    source: String,
}
struct PartialDocument {
    id: Option<u64>,
    expected: usize,
    request: Request,
    storage: StorageSeed,
    inline_csp_sha256: Vec<[u8; 32]>,
    style_access: Option<StyleAccess>,
    user_agent_override: Option<String>,
    language_override: Option<String>,
    source: String,
}

fn append_text(
    buffer: &mut String,
    expected: usize,
    offset: usize,
    text: &str,
) -> Result<(), String> {
    if offset != buffer.len()
        || text.is_empty()
        || text.len() > SOURCE_CHUNK_BYTES
        || text.len() > expected.saturating_sub(offset)
    {
        return Err("invalid text chunk offset/size".into());
    }
    buffer.push_str(text);
    Ok(())
}

#[derive(Default)]
pub struct SourceAssembler {
    generation: Option<u64>,
    document: Option<PartialDocument>,
    pending: BTreeMap<u64, Partial>,
    seen: BTreeSet<u64>,
    script_bytes: usize,
    style_bytes: usize,
}
impl SourceAssembler {
    fn active(&self, generation: u64) -> Result<bool, String> {
        match self.generation {
            None => Ok(false),
            Some(current) if generation < current => Ok(false),
            Some(current) if current == generation => Ok(true),
            _ => Err("future text transfer generation".into()),
        }
    }
    fn reserve(&mut self, token: u64, bytes: usize) -> Result<(), String> {
        let (cap, total, style) = limits(token)?;
        if bytes > cap || self.seen.contains(&token) || self.pending.contains_key(&token) {
            return Err("text transfer size/token/replay violation".into());
        }
        let used = if style {
            &mut self.style_bytes
        } else {
            &mut self.script_bytes
        };
        *used = used
            .checked_add(bytes)
            .filter(|&n| n <= total)
            .ok_or("text transfer lifetime byte budget exceeded")?;
        self.seen.insert(token);
        Ok(())
    }
    /// Returns only complete commands. Incomplete/stale fragments never enter
    /// the V8/main queue and cannot block a later cookie response in stdin.
    pub fn accept(&mut self, input: WorkerInput) -> Result<Option<WorkerInput>, String> {
        let id = input.id;
        match input.command {
            command @ WorkerCommand::Load { generation, .. } => {
                if self.document.is_some() {
                    return Err("overlapping document transfer".into());
                }
                *self = Self {
                    generation: Some(generation),
                    ..Self::default()
                };
                Ok(Some(WorkerInput { id, command }))
            }
            WorkerCommand::Reset => {
                *self = Self::default();
                Ok(Some(WorkerInput {
                    id,
                    command: WorkerCommand::Reset,
                }))
            }
            WorkerCommand::DocumentStart {
                generation,
                bytes,
                request,
                storage,
                inline_csp_sha256,
                style_access,
                user_agent_override,
                language_override,
            } => {
                if self.document.is_some()
                    || self.generation.is_some_and(|current| generation <= current)
                    || generation == 0
                    || id.is_none()
                    || bytes == 0
                    || bytes > document_limit(&request)
                    || request.html.is_some()
                    || request.resource_reply.is_some()
                    || inline_csp_sha256.len() > MAX_INLINE_CSP_HASHES
                {
                    return Err("invalid document transfer header".into());
                }
                // Supersede the previous document's resource credits now, but
                // keep this document and its storage seed off the main queue.
                *self = Self {
                    generation: Some(generation),
                    document: Some(PartialDocument {
                        id,
                        expected: bytes,
                        request,
                        storage,
                        inline_csp_sha256,
                        style_access,
                        user_agent_override,
                        language_override,
                        source: String::with_capacity(bytes),
                    }),
                    ..Self::default()
                };
                Ok(None)
            }
            WorkerCommand::SourceStart {
                generation,
                resume,
                bytes,
                reply,
            } => {
                if !self.active(generation)? {
                    return Ok(None);
                }
                if self.document.is_some()
                    || bytes == 0
                    || resume != id.is_some()
                    || reply.source.is_some()
                    || reply.error.is_some()
                    || reply.image.is_some()
                    || reply.url.as_ref().is_none_or(|u| u.len() > 4096)
                    || reply.encoding.as_ref().is_some_and(|e| e.len() > 63)
                {
                    return Err("invalid text transfer header".into());
                }
                self.reserve(reply.token, bytes)?;
                self.pending.insert(
                    reply.token,
                    Partial {
                        id,
                        resume,
                        expected: bytes,
                        reply,
                        source: String::with_capacity(bytes),
                    },
                );
                Ok(None)
            }
            WorkerCommand::SourceChunk {
                generation,
                token,
                offset,
                source,
            } => {
                if !self.active(generation)? {
                    return Ok(None);
                }
                if token == DOCUMENT_TOKEN {
                    let partial = self
                        .document
                        .as_mut()
                        .ok_or("document chunk without header")?;
                    if id != partial.id {
                        return Err("invalid document chunk routing".into());
                    }
                    append_text(&mut partial.source, partial.expected, offset, &source)?;
                } else {
                    let partial = self
                        .pending
                        .get_mut(&token)
                        .ok_or("text chunk without header")?;
                    if id != partial.id {
                        return Err("invalid text chunk routing".into());
                    }
                    append_text(&mut partial.source, partial.expected, offset, &source)?;
                }
                Ok(None)
            }
            WorkerCommand::SourceEnd { generation, token } => {
                if !self.active(generation)? {
                    return Ok(None);
                }
                if token == DOCUMENT_TOKEN {
                    let mut partial = self.document.take().ok_or("document end without header")?;
                    if id != partial.id || partial.source.len() != partial.expected {
                        return Err("incomplete document transfer".into());
                    }
                    partial.request.html = Some(partial.source);
                    return Ok(Some(WorkerInput {
                        id,
                        command: WorkerCommand::Load {
                            generation,
                            request: partial.request,
                            storage: partial.storage,
                            inline_csp_sha256: partial.inline_csp_sha256,
                            style_access: partial.style_access,
                            user_agent_override: partial.user_agent_override,
                            language_override: partial.language_override,
                        },
                    }));
                }
                let mut partial = self
                    .pending
                    .remove(&token)
                    .ok_or("text end without header")?;
                if id != partial.id || partial.source.len() != partial.expected {
                    return Err("incomplete text transfer".into());
                }
                partial.reply.source = Some(partial.source);
                let command = if partial.resume {
                    WorkerCommand::Resume {
                        generation,
                        reply: partial.reply,
                    }
                } else {
                    WorkerCommand::Deliver {
                        generation,
                        reply: partial.reply,
                    }
                };
                Ok(Some(WorkerInput { id, command }))
            }
            command => {
                if self.document.is_some() {
                    match &command {
                        WorkerCommand::Deliver { generation, .. }
                        | WorkerCommand::DeliverFetch { generation, .. }
                            if !self.active(*generation)? =>
                        {
                            return Ok(None);
                        }
                        _ => return Err("command before document transfer completed".into()),
                    }
                }
                let text = match &command {
                    WorkerCommand::Deliver { generation, reply }
                    | WorkerCommand::Resume { generation, reply } => Some((*generation, reply)),
                    _ => None,
                };
                if let Some((generation, reply)) = text {
                    if !self.active(generation)? {
                        return Ok(None);
                    }
                    if let Some(source) = &reply.source {
                        self.reserve(reply.token, source.len())?;
                    }
                }
                Ok(Some(WorkerInput { id, command }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reply(token: u64, source: Option<String>) -> ResourceReply {
        ResourceReply {
            token,
            source,
            error: None,
            image: None,
            encoding: None,
            url: Some("https://example.test/bundle.js".into()),
        }
    }
    fn input(id: Option<u64>, command: WorkerCommand) -> WorkerInput {
        WorkerInput { id, command }
    }
    fn load(a: &mut SourceAssembler, generation: u64) {
        assert!(
            a.accept(input(
                Some(1),
                WorkerCommand::Load {
                    generation,
                    request: Request::default(),
                    storage: StorageSeed::default(),
                    inline_csp_sha256: Vec::new(),
                    style_access: None,
                    user_agent_override: None,
                    language_override: None,
                }
            ))
            .unwrap()
            .is_some()
        );
    }
    fn start(token: u64, bytes: usize) -> WorkerInput {
        input(
            None,
            WorkerCommand::SourceStart {
                generation: 7,
                resume: false,
                bytes,
                reply: reply(token, None),
            },
        )
    }
    fn chunk(token: u64, offset: usize, source: &str) -> WorkerInput {
        input(
            None,
            WorkerCommand::SourceChunk {
                generation: 7,
                token,
                offset,
                source: source.into(),
            },
        )
    }
    fn end(token: u64) -> WorkerInput {
        input(
            None,
            WorkerCommand::SourceEnd {
                generation: 7,
                token,
            },
        )
    }

    #[test]
    fn large_unicode_and_escaped_sources_roundtrip_in_bounded_frames() {
        // Worst JSON escaping plus multibyte scalars, crossing both chunk and
        // old frame/source limits. Exercise both blocking and unsolicited paths.
        let source = "\0\n\"\\é🦀".repeat(90_000);
        assert!(source.len() > MAX_REQUEST_BYTES);
        for resume in [false, true] {
            let id = resume.then_some(19);
            let command = if resume {
                WorkerCommand::Resume {
                    generation: 7,
                    reply: reply(1, Some(source.clone())),
                }
            } else {
                WorkerCommand::Deliver {
                    generation: 7,
                    reply: reply(1, Some(source.clone())),
                }
            };
            let mut assembler = SourceAssembler::default();
            load(&mut assembler, 7);
            let mut completed = Vec::new();
            let mut frames = 0;
            emit_worker_input(input(id, command), |bytes, bulk| {
                assert!(bulk && bytes.len() <= MAX_REQUEST_BYTES);
                let decoded: WorkerInput = serde_json::from_slice(&bytes).unwrap();
                if let Some(command) = assembler.accept(decoded)? {
                    completed.push(command);
                }
                frames += 1;
                Ok(())
            })
            .unwrap();
            assert!(frames > 20);
            assert_eq!(completed.len(), 1);
            let assembled = completed.pop().unwrap();
            assert_eq!(assembled.id, id);
            let result = match assembled.command {
                WorkerCommand::Resume { reply, .. } if resume => reply,
                WorkerCommand::Deliver { reply, .. } if !resume => reply,
                _ => panic!("wrong routing"),
            };
            assert_eq!(result.source.as_deref(), Some(source.as_str()));
        }
    }

    #[test]
    fn large_document_reassembles_one_numbered_load_with_metadata() {
        let html = "\0\n\"\\é🦀".repeat(90_000);
        let source = "document.characterSet";
        let storage = StorageSeed {
            allowed: true,
            ..Default::default()
        };
        let mut assembler = SourceAssembler::default();
        load(&mut assembler, 6);
        let command = WorkerCommand::Load {
            generation: 7,
            request: Request {
                html: Some(html.clone()),
                url: Some("https://example.test/".into()),
                document_encoding: Some("UTF-8".into()),
                decoding_errors: true,
                scripts_allowed: Some(false),
                source: source.into(),
                ..Default::default()
            },
            storage: storage.clone(),
            inline_csp_sha256: vec![[42; 32]],
            style_access: Some(StyleAccess::BLOCKED),
            user_agent_override: Some("TestUA/1.0".into()),
            language_override: Some("vi-VN".into()),
        };
        let mut frames = 0;
        let mut completed = Vec::new();
        emit_worker_input(input(Some(19), command), |bytes, bulk| {
            frames += 1;
            assert!(bulk && bytes.len() <= MAX_REQUEST_BYTES);
            let data: WorkerInput = serde_json::from_slice(&bytes).unwrap();
            if let Some(result) = assembler.accept(data)? {
                completed.push(result);
            }
            Ok(())
        })
        .unwrap();
        assert!(frames > 20);
        let [
            WorkerInput {
                id,
                command:
                    WorkerCommand::Load {
                        generation,
                        request,
                        storage: actual_storage,
                        inline_csp_sha256,
                        style_access,
                        user_agent_override,
                        language_override,
                    },
            },
        ] = completed.as_slice()
        else {
            panic!("expected one completed load");
        };
        assert_eq!((*id, *generation), (Some(19), 7));
        assert_eq!(*style_access, Some(StyleAccess::BLOCKED));
        assert_eq!(user_agent_override.as_deref(), Some("TestUA/1.0"));
        assert_eq!(language_override.as_deref(), Some("vi-VN"));
        assert_eq!(request.html.as_deref(), Some(html.as_str()));
        assert_eq!(request.source, source);
        assert_eq!(request.url.as_deref(), Some("https://example.test/"));
        assert_eq!(request.document_encoding.as_deref(), Some("UTF-8"));
        assert!(request.decoding_errors);
        assert_eq!(request.scripts_allowed, Some(false));
        assert_eq!(*actual_storage, storage);
        assert_eq!(inline_csp_sha256.as_slice(), &[[42; 32]]);
    }

    fn document_header(id: Option<u64>, generation: u64, bytes: usize) -> WorkerInput {
        input(
            id,
            WorkerCommand::DocumentStart {
                generation,
                bytes,
                request: Request {
                    document_encoding: Some("UTF-8".into()),
                    ..Default::default()
                },
                storage: StorageSeed::default(),
                inline_csp_sha256: Vec::new(),
                style_access: None,
                user_agent_override: None,
                language_override: None,
            },
        )
    }

    #[test]
    fn document_transfer_rejects_invalid_headers_and_incomplete_bodies() {
        let mut a = SourceAssembler::default();
        load(&mut a, 6);
        for header in [
            document_header(None, 7, 64),
            document_header(Some(8), 6, 64),
            document_header(Some(8), 0, 64),
            document_header(Some(8), 7, 0),
            document_header(Some(8), 7, rook_dom::MAX_DOCUMENT_BYTES + 1),
        ] {
            assert!(a.accept(header).is_err());
            assert!(a.document.is_none());
        }
        a.accept(document_header(Some(8), 7, 8)).unwrap();
        let mut old = chunk(1, 0, "old");
        if let WorkerCommand::SourceChunk { generation, .. } = &mut old.command {
            *generation = 6;
        }
        assert!(a.accept(old).unwrap().is_none());
        assert!(a.accept(document_header(Some(9), 8, 8)).is_err());
        assert!(
            a.accept(input(Some(9), WorkerCommand::Execute(Request::default())))
                .is_err()
        );
        assert!(a.accept(chunk(DOCUMENT_TOKEN, 0, "wrong id")).is_err());
        let mut wrong_offset = chunk(DOCUMENT_TOKEN, 1, "x");
        wrong_offset.id = Some(8);
        assert!(a.accept(wrong_offset).is_err());
        let mut short_end = end(DOCUMENT_TOKEN);
        short_end.id = Some(8);
        assert!(a.accept(short_end).is_err());
        assert!(a.document.is_none());

        a.accept(document_header(Some(9), 8, 8)).unwrap();
        assert!(
            a.accept(input(Some(10), WorkerCommand::Reset))
                .unwrap()
                .is_some()
        );
        assert!(a.document.is_none());
        let stale = input(
            Some(9),
            WorkerCommand::SourceEnd {
                generation: 8,
                token: DOCUMENT_TOKEN,
            },
        );
        assert!(a.accept(stale).unwrap().is_none());
    }

    #[test]
    fn emitter_keeps_small_documents_inline_and_checks_caps_before_sending() {
        for (size, encoding, expected) in [
            (SOURCE_CHUNK_BYTES, None, Ok(1)),
            (
                rook_dom::MAX_HTML_BYTES + 1,
                None,
                Err("invalid document transfer size/routing"),
            ),
            (
                rook_dom::MAX_DOCUMENT_BYTES + 1,
                Some("UTF-8"),
                Err("invalid document transfer size/routing"),
            ),
        ] {
            let mut frames = 0;
            let result = emit_worker_input(
                input(
                    Some(1),
                    WorkerCommand::Load {
                        generation: 1,
                        request: Request {
                            html: Some("x".repeat(size)),
                            document_encoding: encoding.map(str::to_owned),
                            ..Default::default()
                        },
                        storage: StorageSeed::default(),
                        inline_csp_sha256: Vec::new(),
                        style_access: None,
                        user_agent_override: None,
                        language_override: None,
                    },
                ),
                |bytes, bulk| {
                    frames += 1;
                    assert!(!bulk);
                    let decoded: WorkerInput = serde_json::from_slice(&bytes).unwrap();
                    assert!(matches!(decoded.command, WorkerCommand::Load { .. }));
                    Ok(())
                },
            );
            assert_eq!(
                result.as_ref().map(|_| frames).map_err(String::as_str),
                expected
            );
            if result.is_err() {
                assert_eq!(frames, 0);
            }
        }
    }

    #[test]
    fn headers_reject_before_reserving_memory() {
        for token in [0, STYLE_TOKEN_START + MAX_STYLE_RESOURCES as u64, u64::MAX] {
            let mut a = SourceAssembler::default();
            load(&mut a, 7);
            assert!(a.accept(start(token, 1)).is_err());
            assert!(a.pending.is_empty());
        }
        for bytes in [0, MAX_SCRIPT_RESOURCE_BYTES + 1, usize::MAX] {
            let mut a = SourceAssembler::default();
            load(&mut a, 7);
            assert!(a.accept(start(1, bytes)).is_err());
            assert_eq!(a.script_bytes, 0);
            assert!(a.pending.is_empty());
        }
        for field in 0..6 {
            let mut a = SourceAssembler::default();
            load(&mut a, 7);
            let mut i = start(1, 10);
            if let WorkerCommand::SourceStart { reply, resume, .. } = &mut i.command {
                match field {
                    0 => reply.source = Some("in header".into()),
                    1 => reply.error = Some("error".into()),
                    2 => reply.url = None,
                    3 => reply.url = Some("x".repeat(4097)),
                    4 => reply.encoding = Some("x".repeat(64)),
                    _ => *resume = true,
                }
            }
            assert!(a.accept(i).is_err());
            assert!(a.pending.is_empty());
            assert_eq!(a.script_bytes, 0);
        }
    }

    #[test]
    fn chunks_reject_gaps_replays_overruns_and_wrong_routes() {
        for i in [
            chunk(2, 0, "a"),
            chunk(1, 1, "a"),
            chunk(1, 0, ""),
            chunk(1, 0, "abcdef"),
            input(
                Some(2),
                WorkerCommand::SourceChunk {
                    generation: 7,
                    token: 1,
                    offset: 0,
                    source: "a".into(),
                },
            ),
            chunk(1, 0, &"a".repeat(SOURCE_CHUNK_BYTES + 1)),
            end(1),
        ] {
            let mut a = SourceAssembler::default();
            load(&mut a, 7);
            a.accept(start(1, 5)).unwrap();
            assert!(a.accept(i).is_err());
        }
        let mut a = SourceAssembler::default();
        load(&mut a, 7);
        a.accept(start(1, 1)).unwrap();
        assert!(a.accept(start(1, 1)).is_err());
        a.accept(chunk(1, 0, "x")).unwrap();
        assert!(a.accept(chunk(1, 0, "x")).is_err());
        assert!(a.accept(end(1)).unwrap().is_some());
        assert!(a.accept(start(1, 1)).is_err());
        assert!(a.accept(end(1)).is_err());
    }

    #[test]
    fn page_lifetime_bounds_include_direct_replies_and_pending_transfers() {
        let mut a = SourceAssembler::default();
        load(&mut a, 7);
        for token in 1..=4 {
            a.accept(start(token, MAX_SCRIPT_RESOURCE_BYTES)).unwrap();
        }
        assert_eq!(a.script_bytes, MAX_PAGE_SCRIPT_BYTES);
        assert!(
            a.accept(input(
                None,
                WorkerCommand::Deliver {
                    generation: 7,
                    reply: reply(5, Some("x".into()))
                }
            ))
            .is_err()
        );
        // Styles have a separate smaller budget and cannot borrow script space.
        for token in STYLE_TOKEN_START..STYLE_TOKEN_START + 4 {
            a.accept(start(token, MAX_SOURCE_BYTES)).unwrap();
        }
        assert!(a.accept(start(STYLE_TOKEN_START + 4, 1)).is_err());
        let mut b = SourceAssembler::default();
        load(&mut b, 7);
        assert!(
            b.accept(start(STYLE_TOKEN_START, MAX_SOURCE_BYTES + 1))
                .is_err()
        );
        b.accept(input(
            None,
            WorkerCommand::Deliver {
                generation: 7,
                reply: reply(1, Some("x".into())),
            },
        ))
        .unwrap();
        assert!(b.accept(start(1, 1)).is_err());
    }

    #[test]
    fn controls_pass_pending_data_and_navigation_discards_old_partial_sources() {
        let mut a = SourceAssembler::default();
        load(&mut a, 7);
        a.accept(start(1, 5)).unwrap();
        assert!(
            a.accept(input(Some(9), WorkerCommand::Execute(Request::default())))
                .unwrap()
                .is_some()
        );
        load(&mut a, 8);
        assert!(a.pending.is_empty());
        assert_eq!(a.script_bytes, 0);
        assert!(a.accept(chunk(1, 0, "old")).unwrap().is_none());
        assert!(a.accept(end(1)).unwrap().is_none());
        assert!(
            a.accept(input(
                None,
                WorkerCommand::SourceEnd {
                    generation: 9,
                    token: 1
                }
            ))
            .is_err()
        );
        a.accept(input(Some(10), WorkerCommand::Reset)).unwrap();
        assert!(a.accept(start(1, 1)).unwrap().is_none());
        load(&mut a, 7);
        a.accept(start(1, 1)).unwrap();
        a.accept(chunk(1, 0, "x")).unwrap();
        assert!(a.accept(end(1)).unwrap().is_some());
    }

    #[test]
    fn emitter_stops_on_backpressure_error_and_rejects_oversized_sources() {
        let mut frames = 0;
        let result = emit_worker_input(
            input(
                None,
                WorkerCommand::Deliver {
                    generation: 7,
                    reply: reply(1, Some("x".repeat(MAX_SCRIPT_RESOURCE_BYTES))),
                },
            ),
            |_, _| {
                frames += 1;
                if frames == 3 {
                    Err("deadline".into())
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(result.unwrap_err(), "deadline");
        assert_eq!(frames, 3);
        emit_worker_input(
            input(
                None,
                WorkerCommand::Deliver {
                    generation: 7,
                    reply: reply(1, Some("x".repeat(MAX_SCRIPT_RESOURCE_BYTES + 1))),
                },
            ),
            |_, _| panic!("must reject before sending"),
        )
        .unwrap_err();
    }
}
