#![no_main]

use libfuzzer_sys::fuzz_target;
use rook_protocol::{
    MAX_REQUEST_BYTES, Request, ResourceReply, SOURCE_CHUNK_BYTES, SourceAssembler, StyleAccess,
    WorkerCommand, WorkerInput, emit_worker_input, read_frame,
};
use std::io::BufReader;

fn assert_complete(input: &WorkerInput) {
    assert!(!matches!(
        input.command,
        WorkerCommand::DocumentStart { .. }
            | WorkerCommand::SourceStart { .. }
            | WorkerCommand::SourceChunk { .. }
            | WorkerCommand::SourceEnd { .. }
    ));
}

fn raw_frames(bytes: &[u8], buffer: usize) {
    let mut read = BufReader::with_capacity(buffer, bytes);
    let mut assembler = SourceAssembler::default();
    while let Ok(Some(frame)) = read_frame(&mut read, MAX_REQUEST_BYTES) {
        let Ok(input) = serde_json::from_slice::<WorkerInput>(&frame) else {
            return;
        };
        if input.id.is_none()
            && matches!(
                input.command,
                WorkerCommand::DeliverCookie { .. } | WorkerCommand::DeliverHistory { .. }
            )
        {
            // The real worker routes these replies around the assembler.
            continue;
        }
        match assembler.accept(input) {
            Ok(Some(input)) => assert_complete(&input),
            Ok(None) => {}
            Err(_) => return,
        }
    }
}

fn page_load(html: Option<String>, style_access: Option<StyleAccess>) -> WorkerInput {
    WorkerInput {
        id: Some(1),
        command: WorkerCommand::Load {
            generation: 1,
            request: Request {
                html,
                ..Default::default()
            },
            storage: Default::default(),
            inline_csp_sha256: Vec::new(),
            style_access,
        },
    }
}

fn assembler(prime: bool) -> SourceAssembler {
    let mut state = SourceAssembler::default();
    if prime {
        assert!(state.accept(page_load(None, None)).unwrap().is_some());
    }
    state
}

fn round_trip(flags: u8, bytes: &[u8]) {
    let mut source = String::from_utf8_lossy(bytes).into_owned();
    // Exercise valid single-frame and multi-frame text, including boundaries
    // where a multibyte scalar cannot be split at the IPC chunk size.
    let pad = match (flags >> 2) & 3 {
        0 => 0,
        1 => SOURCE_CHUNK_BYTES.saturating_sub(1),
        2 => SOURCE_CHUNK_BYTES + 1,
        _ => 2 * SOURCE_CHUNK_BYTES,
    };
    if source.len() < pad {
        source = "a".repeat(pad - source.len()) + &source;
        source.push('é');
    }
    let mode = flags & 3;
    let prime = mode != 1;
    let input = if prime {
        let reply = ResourceReply {
            encoding: None,
            image: None,
            token: 1,
            source: Some(source),
            error: None,
            url: Some("https://example.test/owned-fixture".into()),
        };
        if mode == 2 {
            WorkerInput {
                id: Some(2),
                command: WorkerCommand::Resume {
                    generation: 1,
                    reply,
                },
            }
        } else {
            WorkerInput {
                id: None,
                command: WorkerCommand::Deliver {
                    generation: 1,
                    reply,
                },
            }
        }
    } else {
        page_load(
            Some(source),
            (flags & 0x40 != 0).then_some(StyleAccess::BLOCKED),
        )
    };
    let expected = serde_json::to_value(&input).unwrap();
    let mut bytes = Vec::new();
    emit_worker_input(input, |frame, _| {
        bytes.extend(frame);
        Ok(())
    })
    .unwrap();
    let mut frames = Vec::new();
    let mut reader = BufReader::with_capacity(127, bytes.as_slice());
    while let Some(frame) = read_frame(&mut reader, MAX_REQUEST_BYTES).unwrap() {
        frames.push(serde_json::from_slice::<WorkerInput>(&frame).unwrap());
    }
    let mut state = assembler(prime);
    let mut recovered = None;
    for frame in &frames {
        let frame = WorkerInput {
            id: frame.id,
            command: frame.command.clone(),
        };
        if let Some(complete) = state.accept(frame).unwrap() {
            assert_complete(&complete);
            assert!(recovered.replace(complete).is_none());
        }
    }
    assert_eq!(serde_json::to_value(recovered.unwrap()).unwrap(), expected);

    if frames.len() > 2 && flags & 0x10 != 0 {
        let mut state = assembler(prime);
        // The header remains valid, but skipping one chunk must not release a
        // partial document or resource into the worker's complete-command lane.
        let mut rejected = false;
        for (index, frame) in frames.into_iter().enumerate() {
            if index == 1 {
                continue;
            }
            match state.accept(frame) {
                Ok(result) => assert!(result.is_none()),
                Err(_) => {
                    rejected = true;
                    break;
                }
            }
        }
        assert!(rejected);
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&flags, bytes)) = data.split_first() else {
        return;
    };
    if flags & 3 == 0 {
        raw_frames(bytes, 1 << ((flags >> 2) & 7));
    } else {
        round_trip(flags, bytes);
    }
});
