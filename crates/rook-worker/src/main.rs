use rook_protocol::{MAX_REQUEST_BYTES, Request, Response};
use std::{
    io::{self, Read, Write},
    process::ExitCode,
};

#[allow(unsafe_code)]
mod heap;

mod linux_sandbox;
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod windows_sandbox;

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod process_policy;

fn main() -> ExitCode {
    // The broker requires empty stderr as part of the allocation probe's
    // protocol. Keep that probe silent even in a startup-profile build.
    #[cfg(feature = "startup-profile")]
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--probe-resource-rust-heap"))
    {
        rook_protocol::startup_profile::silence_probe();
    }
    rook_protocol::startup_profile::mark("worker.enter");
    let mut prime = false;
    let supervised = std::env::args().any(|arg| arg == "--broker-handshake");
    if supervised {
        #[cfg(target_os = "macos")]
        if let Err(error) = process_policy::apply() {
            eprintln!("worker process policy: {error}");
            return ExitCode::FAILURE;
        }
        #[cfg(target_os = "linux")]
        if let Err(error) = linux_sandbox::apply_linux_sandbox() {
            eprintln!("worker Linux sandbox policy: {error}");
            return ExitCode::FAILURE;
        }
        #[cfg(target_os = "windows")]
        if let Err(error) = windows_sandbox::apply_windows_sandbox() {
            eprintln!("worker Windows sandbox policy: {error}");
            return ExitCode::FAILURE;
        }
        // Parent seals exec accounting before acknowledging. No page/probe,
        // native V8 initialization or input parsing precedes this barrier.
        let ready = {
            let mut out = io::stdout().lock();
            out.write_all(rook_protocol::WORKER_BOOTSTRAP_READY)
                .and_then(|_| out.flush())
        };
        if ready.is_err() {
            return ExitCode::FAILURE;
        }
        let mut ack = [0u8; rook_protocol::PARENT_BOOTSTRAP_START.len()];
        if io::stdin().lock().read_exact(&mut ack).is_err() {
            return ExitCode::FAILURE;
        }
        prime = ack == *rook_protocol::PARENT_BOOTSTRAP_PRIME;
        if !prime && ack != rook_protocol::PARENT_BOOTSTRAP_START {
            return ExitCode::FAILURE;
        }
    }
    let mode = std::env::args().nth(1);
    if prime && mode.as_deref() != Some("--serve-prepared") {
        return ExitCode::FAILURE;
    }
    match mode.as_deref() {
        Some("--serve") => return serve(false, false, supervised),
        Some("--serve-prepared") => return serve(true, prime, supervised),
        Some(
            mode @ ("--probe-resource-cpu-idle"
            | "--probe-resource-memory-idle"
            | "--probe-resource-rust-heap-exit"
            | "--probe-resource-memory-hold"),
        ) => {
            return resource_probe(mode, true);
        }
        Some("--probe-resource-memory-oneshot") => {
            return resource_probe("--probe-resource-memory-oneshot", false);
        }
        Some("--probe-resource-rust-heap") => return rust_heap_probe(),
        Some(
            mode @ ("--probe-event-flood"
            | "--probe-fetch-flood"
            | "--probe-reply-replay"
            | "--probe-stderr-flood"
            | "--probe-storage-no-grant"
            | "--probe-storage-replay"
            | "--probe-storage-after-reset"
            | "--probe-cookie-no-grant"
            | "--probe-cookie-replay"
            | "--probe-cookie-after-reset"
            | "--probe-history-origin"
            | "--probe-history-replay"
            | "--probe-history-after-reset"
            | "--probe-history-after-invalid-realm"
            | "--probe-history-reset-drain"
            | "--probe-history-no-cookie-grant"
            | "--probe-history-credit"),
        ) => {
            return probe_protocol(mode);
        }
        Some("--probe-stall") => {
            std::thread::sleep(std::time::Duration::from_secs(10));
            return ExitCode::SUCCESS;
        }
        Some("--probe-flood") => {
            let _ = io::copy(
                &mut io::repeat(b'x').take((rook_protocol::MAX_RESPONSE_BYTES * 2) as u64),
                &mut io::stdout().lock(),
            );
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    if std::env::args().nth(1).as_deref() == Some("--probe-sandbox") {
        return probe();
    }
    let response = match read_request() {
        Ok(request) => rook_runtime::execute_request(&request),
        Err(error) => Response::failure(error),
    };
    match serde_json::to_writer(io::stdout().lock(), &response) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn write_response(output: &mut impl Write, id: u64, response: Response) -> Result<(), String> {
    let bytes = serde_json::to_vec(&rook_protocol::WorkerOutput::Reply {
        id,
        response: Box::new(response),
    })
    .map_err(|e| e.to_string())?;
    if bytes.len() >= rook_protocol::MAX_RESPONSE_BYTES {
        return Err("worker response size limit exceeded".into());
    }
    output
        .write_all(&bytes)
        .and_then(|_| output.write_all(b"\n"))
        .and_then(|_| output.flush())
        .map_err(|e| e.to_string())
}
fn emit_resources(
    output: &std::sync::mpsc::SyncSender<rook_protocol::WorkerOutput>,
    engine: &mut rook_runtime::Engine,
    generation: u64,
) -> Result<(), String> {
    let requests = engine.take_script_requests();
    if !engine.is_valid() || engine.has_navigation() {
        return Ok(());
    }
    for request in requests {
        output
            .send(rook_protocol::WorkerOutput::Resource {
                generation,
                request,
            })
            .map_err(|_| "worker output closed")?;
    }
    Ok(())
}
fn send_response(
    output: &std::sync::mpsc::SyncSender<rook_protocol::WorkerOutput>,
    id: u64,
    response: Response,
) -> Result<(), String> {
    output
        .send(rook_protocol::WorkerOutput::Reply {
            id,
            response: Box::new(response),
        })
        .map_err(|_| "worker output closed".into())
}
struct Await {
    id: u64,
    selector: Option<String>,
    text: Option<String>,
    text_gone: Option<String>,
    network_idle: bool,
    await_promise: bool,
    deadline: std::time::Instant,
    capture: bool,
    document_complete: bool,
}
fn serve(prepare: bool, prime: bool, supervised: bool) -> ExitCode {
    // The system sandbox and bootstrap barrier precede this work. The first
    // isolate can warm up during the fetch without a context or page authority.
    let startup = if prime {
        rook_runtime::prepare_isolate().map(Some)
    } else if prepare {
        rook_runtime::prepare_worker().map(|()| None)
    } else {
        Ok(None)
    };
    let prepared = match startup {
        Ok(isolate) => isolate,
        Err(error) => {
            eprintln!("worker preparation failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    rook_protocol::startup_profile::mark("worker.prepared");
    use rook_protocol::read_frame;
    use std::sync::mpsc;
    // A synchronous cookie RPC must not be trapped behind asynchronous IO
    // replies while V8 owns the main thread. Accepted document IO has <=80
    // resource credits; this lane stays bounded and routes cookie replies first.
    let (sender, incoming) = match rook_channel::channel(
        rook_protocol::MAX_RESOURCES + rook_protocol::MAX_FETCH_REQUESTS + 16,
    ) {
        Ok(channel) => channel,
        Err(_) => {
            eprintln!("cannot create bounded worker input channel");
            return ExitCode::FAILURE;
        }
    };
    let (cookie_sender, cookie_receiver) = mpsc::sync_channel(1);
    let cookies = std::sync::Arc::new(std::sync::Mutex::new(cookie_receiver));
    let (history_sender, history_receiver) = mpsc::sync_channel(1);
    let history = std::sync::Arc::new(std::sync::Mutex::new(history_receiver));
    std::thread::spawn(move || {
        let mut input = io::BufReader::new(io::stdin().lock());
        let mut sources = rook_protocol::SourceAssembler::default();
        loop {
            let command = match read_frame(&mut input, MAX_REQUEST_BYTES) {
                Ok(None) => return,
                Ok(Some(bytes)) => serde_json::from_slice::<rook_protocol::WorkerInput>(&bytes)
                    .map_err(|e| e.to_string()),
                Err(error) => Err(error),
            };
            let command = match command {
                Ok(rook_protocol::WorkerInput {
                    id: None,
                    command: rook_protocol::WorkerCommand::DeliverHistory { reply },
                }) => {
                    if history_sender.try_send(reply).is_err() {
                        return;
                    }
                    continue;
                }
                Ok(rook_protocol::WorkerInput {
                    id: None,
                    command: rook_protocol::WorkerCommand::DeliverCookie { reply },
                }) => {
                    if cookie_sender.try_send(reply).is_err() {
                        return;
                    }
                    continue;
                }
                other => match other.and_then(|input| sources.accept(input)) {
                    Ok(Some(input)) => Ok(input),
                    Ok(None) => continue,
                    Err(error) => Err(error),
                },
            };
            let failed = command.is_err();
            if sender.send(command).is_err() || failed {
                return;
            }
        }
    });
    let (output, frames) = mpsc::sync_channel::<rook_protocol::WorkerOutput>(64);
    let writer = std::thread::spawn(move || {
        let mut stdout = io::BufWriter::new(io::stdout().lock());
        while let Ok(frame) = frames.recv() {
            let Ok(mut bytes) = serde_json::to_vec(&frame) else {
                return;
            };
            if bytes.len() >= rook_protocol::MAX_RESPONSE_BYTES {
                return;
            }
            bytes.push(b'\n');
            if stdout
                .write_all(&bytes)
                .and_then(|_| stdout.flush())
                .is_err()
            {
                return;
            }
        }
    });
    let result = serve_loop(
        incoming,
        output.clone(),
        cookies,
        history,
        prepared,
        supervised,
    );
    drop(output);
    let _ = writer.join();
    result
}
fn serve_loop(
    incoming: rook_channel::Receiver<Result<rook_protocol::WorkerInput, String>>,
    output: std::sync::mpsc::SyncSender<rook_protocol::WorkerOutput>,
    cookies: std::sync::Arc<
        std::sync::Mutex<std::sync::mpsc::Receiver<rook_protocol::CookieDelivery>>,
    >,
    history: std::sync::Arc<
        std::sync::Mutex<std::sync::mpsc::Receiver<rook_protocol::HistoryDelivery>>,
    >,
    mut prepared: Option<rook_runtime::PreparedIsolate>,
    supervised: bool,
) -> ExitCode {
    use rook_protocol::WorkerCommand;
    use std::cell::Cell;
    use std::time::{Duration, Instant};
    let mut runtime = rook_runtime::DocumentRuntime::default();
    if supervised {
        let reporter = output.clone();
        let sequence = Cell::new(0u64);
        runtime.set_execution_reporter(move |remaining_us| {
            if remaining_us.is_some() {
                sequence.set(
                    sequence
                        .get()
                        .checked_add(1)
                        .ok_or("execution sequence exhausted")?,
                );
            }
            reporter
                .try_send(rook_protocol::WorkerOutput::ExecutionWindow {
                    sequence: sequence.get(),
                    remaining_us,
                })
                .map_err(|_| "worker execution output unavailable".into())
        });
    }
    let mut engine: Option<rook_runtime::Engine> = None;
    let mut awaiting: Option<Await> = None;
    let mut generation = 0u64;
    let mut last_id = 0u64;
    loop {
        if let Some(engine) = &mut engine {
            engine.idle();
            if emit_resources(&output, engine, generation).is_err() {
                return ExitCode::FAILURE;
            }
        }
        if let Some(wait) = &awaiting {
            let mut promise_result: Option<String> = None;
            let outcome = if let Some(engine) = &mut engine {
                if wait.document_complete {
                    Ok(engine.initial_load_checkpoint_ready())
                } else if wait.await_promise {
                    match engine.poll_eval_promise() {
                        Ok(Some(val)) => {
                            promise_result = Some(val);
                            Ok(true)
                        }
                        Ok(None) => Ok(false),
                        Err(err) => Err(err),
                    }
                } else {
                    let mut met = true;
                    let mut has_cond = false;
                    let mut sel_err = None;
                    if let Some(selector) = &wait.selector {
                        has_cond = true;
                        match engine.matches(selector) {
                            Ok(v) => met &= v,
                            Err(err) => {
                                sel_err = Some(err);
                            }
                        }
                    }
                    if let Some(err) = sel_err {
                        Err(err)
                    } else {
                        if let Some(text) = &wait.text {
                            has_cond = true;
                            met &= engine.matches_text(text);
                        }
                        if let Some(text_gone) = &wait.text_gone {
                            has_cond = true;
                            met &= !engine.matches_text(text_gone);
                        }
                        if wait.network_idle {
                            has_cond = true;
                            met &= engine.is_network_idle();
                        }
                        Ok(has_cond && met)
                    }
                }
            } else {
                Err("navigate before waiting".into())
            };
            let complete = outcome.as_ref().is_ok_and(|met| *met)
                || outcome.is_err()
                || Instant::now() >= wait.deadline
                || engine
                    .as_ref()
                    .is_some_and(|e| !e.is_valid() || e.has_navigation());
            if complete {
                let mut response = engine.as_mut().map_or_else(
                    || Response::failure("navigate before waiting"),
                    |engine| engine.report(wait.capture),
                );
                let has_explicit_cond = wait.selector.is_some()
                    || wait.text.is_some()
                    || wait.text_gone.is_some()
                    || wait.network_idle
                    || wait.await_promise;
                match outcome {
                    Ok(met) => {
                        response.condition_met = has_explicit_cond.then_some(met);
                        if wait.await_promise {
                            if let Some(val) = promise_result {
                                response.result = Some(val);
                            } else if !met {
                                response.ok = false;
                                response.result = None;
                                response.error =
                                    Some("awaited Promise did not settle within timeout".into());
                            }
                        }
                    }
                    Err(error) => {
                        response.ok = false;
                        response.result = None;
                        response.error = Some(error);
                    }
                }
                let id = wait.id;
                awaiting = None;
                if let Some(engine) = &mut engine
                    && emit_resources(&output, engine, generation).is_err()
                {
                    return ExitCode::FAILURE;
                }
                if send_response(&output, id, response).is_err() {
                    return ExitCode::FAILURE;
                }
            }
        }
        let timer = engine.as_ref().and_then(|engine| engine.next_timer_delay());
        let wait = awaiting
            .as_ref()
            .map(|wait| wait.deadline.saturating_duration_since(Instant::now()));
        let delay = match (timer, wait) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let command = if let Some(delay) = delay {
            match incoming.recv_timeout(delay, awaiting.is_some()) {
                Ok(command) => command,
                Err(rook_channel::Error::Timeout) => continue,
                Err(rook_channel::Error::Disconnected) => return ExitCode::SUCCESS,
                Err(rook_channel::Error::Native(_)) => return ExitCode::FAILURE,
            }
        } else {
            match incoming.recv() {
                Ok(command) => command,
                Err(rook_channel::Error::Disconnected) => return ExitCode::SUCCESS,
                Err(_) => return ExitCode::FAILURE,
            }
        };
        let envelope = match command {
            Ok(input) => input,
            Err(error) => {
                let _ = send_response(&output, 0, Response::failure(error));
                return ExitCode::FAILURE;
            }
        };
        if let rook_protocol::WorkerInput {
            id: None,
            command:
                WorkerCommand::Deliver {
                    generation: delivered,
                    reply,
                },
        } = envelope
        {
            if delivered == generation
                && let Some(engine) = &mut engine
            {
                engine.deliver(reply);
                if emit_resources(&output, engine, generation).is_err() {
                    return ExitCode::FAILURE;
                }
            }
            continue;
        }
        if let rook_protocol::WorkerInput {
            id: None,
            command:
                WorkerCommand::DeliverFetch {
                    generation: delivered,
                    reply,
                },
        } = envelope
        {
            if delivered == generation
                && let Some(engine) = &mut engine
            {
                engine.deliver_fetch(reply);
            }
            continue;
        }
        if let rook_protocol::WorkerInput {
            id: None,
            command: WorkerCommand::WakeWait { wait_id },
        } = envelope
        {
            if let Some(wait) = &mut awaiting
                && wait.id == wait_id
            {
                wait.deadline = Instant::now();
            }
            continue;
        }
        let Some(id) = envelope.id.filter(|id| *id > last_id) else {
            let _ = send_response(&output, 0, Response::failure("invalid worker request ID"));
            return ExitCode::FAILURE;
        };
        last_id = id;
        let command: Result<WorkerCommand, String> = Ok(envelope.command);
        if awaiting.is_some() {
            let _ = send_response(
                &output,
                id,
                Response::failure("overlapping worker commands"),
            );
            return ExitCode::FAILURE;
        }
        let response = match command {
            Ok(WorkerCommand::DeliverCookie { .. } | WorkerCommand::DeliverHistory { .. }) => {
                Response::failure("cookie replies must be unnumbered")
            }
            Ok(WorkerCommand::Reset) => {
                let mut response = Response::failure("realm reset");
                response.saved_history_scroll = engine
                    .as_ref()
                    .and_then(rook_runtime::Engine::saved_history_scroll);
                let _had_engine = engine.take().is_some();
                prepared = None;
                generation = 0;
                #[cfg(target_os = "macos")]
                if _had_engine {
                    process_policy::release_allocator_memory();
                }
                response
            }
            Ok(WorkerCommand::Load {
                generation: loaded,
                mut request,
                storage,
                inline_csp_sha256,
                style_access,
                user_agent_override,
                language_override,
            }) => {
                request.user_agent_override = user_agent_override;
                request.language_override = language_override;
                generation = loaded;
                let _had_engine = engine.take().is_some();
                #[cfg(target_os = "macos")]
                if _had_engine {
                    process_policy::release_allocator_memory();
                }
                match runtime.new_document(
                    &request,
                    inline_csp_sha256,
                    style_access,
                    prepared.take(),
                ) {
                    Ok(mut loaded) => {
                        loaded.set_script_sender(generation, output.clone());
                        loaded.set_cookie_inbox(cookies.clone());
                        loaded.set_history_inbox(history.clone());
                        if let Err(error) = loaded.set_storage(storage) {
                            if send_response(&output, id, Response::failure(error)).is_err() {
                                return ExitCode::FAILURE;
                            }
                            continue;
                        }
                        let response = loaded.execute(&request);
                        if response.ok {
                            engine = Some(loaded);
                        }
                        #[cfg(target_os = "macos")]
                        if request.html.as_ref().is_some_and(|h| h.len() >= 16 * 1024) {
                            process_policy::release_allocator_memory();
                        }
                        response
                    }
                    Err(error) => Response::failure(error),
                }
            }
            Ok(WorkerCommand::Resume {
                generation: resumed,
                reply,
            }) if resumed == generation => engine.as_mut().map_or_else(
                || Response::failure("resource reply without document"),
                |engine| {
                    engine.execute(&Request {
                        resource_reply: Some(reply),
                        ..Default::default()
                    })
                },
            ),
            Ok(WorkerCommand::Execute(request)) => {
                if request.html.is_some()
                    || request.url.is_some()
                    || request.scripts_allowed.is_some()
                    || request.scripting_enabled.is_some()
                    || request.manage_frame_load
                    || request.frame_depth != 0
                    || request.frame_prefetch_limit != 0
                    || request.document_encoding.is_some()
                    || request.decoding_errors
                    || request.resource_reply.is_some()
                {
                    Response::failure("execute cannot replace the document or policy")
                } else {
                    engine.as_mut().map_or_else(
                        || Response::failure("navigate before executing a page action"),
                        |engine| engine.execute(&request),
                    )
                }
            }
            Ok(WorkerCommand::InspectParserFrame { node }) => engine.as_mut().map_or_else(
                || Response::failure("parser frame inspection without document"),
                |engine| engine.inspect_parser_frame(node),
            ),
            Ok(WorkerCommand::CheckFrameBinding {
                parent_url,
                binding,
            }) => match engine
                .as_ref()
                .and_then(|engine| engine.check_frame_binding(&parent_url, &binding))
            {
                Some(current) => Response {
                    ok: true,
                    error: None,
                    realm_valid: true,
                    condition_met: Some(current),
                    ..Response::failure("")
                },
                None => Response::failure("frame binding check without a valid document"),
            },
            Ok(WorkerCommand::DeliverFrameMessage {
                generation: target,
                delivery,
            }) => {
                if target == generation {
                    engine.as_mut().map_or_else(
                        || Response::failure("frame message without document"),
                        |engine| {
                            engine.execute(&Request {
                                actions: vec![rook_protocol::Action::FrameMessage(delivery)],
                                capture_snapshot: Some(false),
                                ..Default::default()
                            })
                        },
                    )
                } else {
                    Response::failure("frame message for stale document")
                }
            }
            Ok(WorkerCommand::Wait {
                selector,
                text,
                text_gone,
                network_idle,
                await_promise,
                timeout_ms,
                capture_snapshot,
                document_complete,
            }) => {
                if timeout_ms > 2000 {
                    Response::failure("wait duration must be 0..2000 ms")
                } else {
                    awaiting = Some(Await {
                        id,
                        selector,
                        text,
                        text_gone,
                        network_idle,
                        await_promise,
                        deadline: Instant::now() + Duration::from_millis(timeout_ms),
                        capture: capture_snapshot,
                        document_complete,
                    });
                    continue;
                }
            }
            Ok(WorkerCommand::WakeWait { .. }) => {
                Response::failure("worker wait wake must be unnumbered")
            }
            Ok(
                WorkerCommand::Deliver { .. }
                | WorkerCommand::DeliverFetch { .. }
                | WorkerCommand::DocumentStart { .. }
                | WorkerCommand::SourceStart { .. }
                | WorkerCommand::SourceChunk { .. }
                | WorkerCommand::SourceEnd { .. },
            ) => {
                unreachable!()
            }
            Ok(WorkerCommand::Resume { .. }) => Response::failure("stale document resource reply"),
            Err(error) => {
                let _ = send_response(&output, id, Response::failure(error));
                return ExitCode::FAILURE;
            }
        };
        if send_response(&output, id, response).is_err() {
            return ExitCode::FAILURE;
        }
    }
}

fn read_request() -> Result<Request, String> {
    let mut bytes = Vec::new();
    io::stdin()
        .take((MAX_REQUEST_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_REQUEST_BYTES {
        return Err("request size limit exceeded".into());
    }
    serde_json::from_slice(&bytes).map_err(|e| format!("invalid request: {e}"))
}

// Diagnostic native operations exercise the actual OS boundary, not just
// missing JavaScript host APIs. Only the trusted CLI/test harness invokes it.
fn probe() -> ExitCode {
    let Some(path) = std::env::args().nth(2) else {
        return ExitCode::FAILURE;
    };
    let readable = std::fs::read(&path).is_ok();
    let writable = std::fs::write(format!("{path}.written"), b"probe").is_ok();
    let network = std::net::TcpStream::connect_timeout(
        &"127.0.0.1:9".parse().unwrap(),
        std::time::Duration::from_millis(100),
    );
    #[cfg(not(target_os = "windows"))]
    let network_denied = network
        .as_ref()
        .err()
        .is_some_and(|e| e.kind() == io::ErrorKind::PermissionDenied);
    #[cfg(target_os = "windows")]
    let (network_denied, net_diag) = {
        let bind_res = std::net::TcpListener::bind("0.0.0.0:0");
        let ext_res = std::net::TcpStream::connect_timeout(
            &"192.0.2.1:80".parse().unwrap(),
            std::time::Duration::from_millis(100),
        );
        let denied = bind_res
            .as_ref()
            .err()
            .is_some_and(|e| e.kind() == io::ErrorKind::PermissionDenied)
            || ext_res
                .as_ref()
                .err()
                .is_some_and(|e| e.kind() == io::ErrorKind::PermissionDenied)
            || network.as_ref().err().is_some_and(|e| {
                matches!(
                    e.kind(),
                    io::ErrorKind::PermissionDenied | io::ErrorKind::TimedOut
                )
            });
        (
            denied,
            format!("loopback={network:?} bind0={bind_res:?} ext={ext_res:?}"),
        )
    };
    #[cfg(not(target_os = "windows"))]
    let net_diag = String::new();
    #[cfg(not(target_os = "windows"))]
    let executed = std::process::Command::new("/usr/bin/true").status().is_ok();
    #[cfg(target_os = "windows")]
    let executed = std::process::Command::new(r"C:\Windows\System32\cmd.exe")
        .args(["/C", "exit", "0"])
        .status()
        .is_ok();
    let mut result = serde_json::json!({"read_denied": !readable, "write_denied": !writable, "network_denied": network_denied, "process_denied": !executed});
    if rook_runtime::heap_sandbox_enforced() {
        result["v8_heap_sandbox_enforced"] = true.into();
    }
    println!("{result}");
    if !readable && !writable && network_denied && !executed {
        ExitCode::SUCCESS
    } else {
        if !net_diag.is_empty() {
            eprintln!("sandbox probe failed: {result} {net_diag}");
        }
        ExitCode::FAILURE
    }
}

// Bounded native work deliberately runs outside V8/watchdog and, after the
// initial reply, without an in-flight parent RPC. Only trusted CLI gates choose
// these fixed modes. No page or AI session parameter can select a worker mode.
fn rust_heap_probe() -> ExitCode {
    use rook_protocol::WORKER_RUST_HEAP_BYTES as LIMIT;

    let mut retained = Vec::<u8>::new();
    let mut additional = Vec::<u8>::new();
    if additional.try_reserve_exact(LIMIT + 1).is_ok()
        || retained.try_reserve_exact(LIMIT / 2).is_err()
    {
        return ExitCode::FAILURE;
    }
    retained.push(73);
    let capacity = retained.capacity();
    let request = LIMIT / 2 + 16 * 1024 * 1024;
    if additional.try_reserve_exact(request).is_ok()
        || retained.try_reserve_exact(request - retained.len()).is_ok()
        || retained.capacity() != capacity
        || retained.as_slice() != [73]
    {
        return ExitCode::FAILURE;
    }
    drop(retained);
    if additional.try_reserve_exact(request).is_err() {
        return ExitCode::FAILURE;
    }
    std::hint::black_box(&additional);
    drop(additional);
    if !shared_allocation_probe() {
        return ExitCode::FAILURE;
    }
    println!("{LIMIT}");
    ExitCode::SUCCESS
}

fn shared_allocation_probe() -> bool {
    let mut rust = Vec::<u8>::new();
    const RUST_RESERVATION: usize = rook_protocol::WORKER_RUST_HEAP_BYTES - 32 * 1024 * 1024;
    if rust.try_reserve_exact(RUST_RESERVATION).is_err() {
        return false;
    }
    let sources = std::iter::once("new ArrayBuffer(40 * 1024 * 1024)").chain(
        cfg!(feature = "v8-heap-sandbox").then_some(
            "new ArrayBuffer(4096, {maxByteLength: 40 * 1024 * 1024}).resize(40 * 1024 * 1024)",
        ),
    );
    let check = |source, expected| {
        let response = rook_runtime::execute_request(&Request {
            source: format!(
                "try {{ {source}; console.log('accepted'); }} catch (error) {{ console.log(error.name); }}"
            ),
            ..Default::default()
        });
        response.ok && response.console == [expected]
    };
    if !sources.clone().all(|source| check(source, "RangeError")) {
        return false;
    }
    drop(rust);
    sources.into_iter().all(|source| check(source, "accepted"))
}

fn resource_probe(mode: &str, session: bool) -> ExitCode {
    let mut input = io::BufReader::new(io::stdin().lock());
    if session {
        let envelope = rook_protocol::read_frame(&mut input, MAX_REQUEST_BYTES)
            .ok()
            .flatten()
            .and_then(|bytes| serde_json::from_slice::<rook_protocol::WorkerInput>(&bytes).ok());
        let Some(rook_protocol::WorkerInput {
            id: Some(id),
            command: rook_protocol::WorkerCommand::Load { .. },
        }) = envelope
        else {
            return ExitCode::FAILURE;
        };
        let mut response = Response::failure("native resource probe ready");
        #[cfg(target_os = "macos")]
        if mode == "--probe-resource-cpu-idle" {
            let Ok(limits) = process_policy::cpu_limits() else {
                return ExitCode::FAILURE;
            };
            response.result =
                Some(serde_json::json!([limits.rlim_cur, limits.rlim_max]).to_string());
        }
        #[cfg(target_os = "linux")]
        if mode == "--probe-resource-cpu-idle" {
            let Ok(limits) = linux_sandbox::cpu_limits() else {
                return ExitCode::FAILURE;
            };
            response.result =
                Some(serde_json::json!([limits.rlim_cur, limits.rlim_max]).to_string());
        }
        response.ok = true;
        response.realm_valid = true;
        if write_response(&mut io::stdout().lock(), id, response).is_err() {
            return ExitCode::FAILURE;
        }
    }
    if mode == "--probe-resource-rust-heap-exit" {
        // Leave the broker idle with a live document grant before an
        // infallible Rust allocation exits the worker.
        std::thread::sleep(std::time::Duration::from_millis(150));
        let impossible = vec![0x5au8; rook_protocol::WORKER_RUST_HEAP_BYTES + 1];
        std::hint::black_box(&impossible);
    } else if mode == "--probe-resource-cpu-idle" {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        std::thread::scope(|threads| {
            for _ in 0..2 {
                threads.spawn(move || {
                    let mut value = 1u64;
                    while std::time::Instant::now() < until {
                        for _ in 0..4096 {
                            value = value.wrapping_mul(6364136223846793005).wrapping_add(1);
                        }
                        std::hint::black_box(value);
                    }
                });
            }
            // CPU work continues across Reset/Load. These fixed controls let
            // the native gate verify a process-wide, rather than document,
            // budget before leaving the broker idle again.
            while let Ok(Some(bytes)) = rook_protocol::read_frame(&mut input, MAX_REQUEST_BYTES) {
                let Ok(envelope) = serde_json::from_slice::<rook_protocol::WorkerInput>(&bytes)
                else {
                    break;
                };
                let Some(id) = envelope.id else {
                    break;
                };
                let valid = match envelope.command {
                    rook_protocol::WorkerCommand::Load { .. } => true,
                    rook_protocol::WorkerCommand::Reset => false,
                    _ => break,
                };
                let mut response = Response::failure("native resource control");
                response.ok = true;
                response.error = None;
                response.realm_valid = valid;
                if write_response(&mut io::stdout().lock(), id, response).is_err() {
                    break;
                }
            }
        });
    } else {
        let mut retained = Vec::new();
        let hold = mode == "--probe-resource-memory-hold";
        for _ in 0..if hold { 48 } else { 80 } {
            let Some(block) = heap::RssProbeBlock::allocate() else {
                return ExitCode::FAILURE;
            };
            retained.push(block);
            std::thread::sleep(std::time::Duration::from_millis(if session {
                20
            } else {
                2
            }));
        }
        if hold {
            // Retain the sampled allocation while the trusted gate exercises
            // another worker. Session teardown closes this input pipe.
            let result = io::copy(&mut input.take(1), &mut io::sink());
            std::hint::black_box(&retained);
            return if matches!(result, Ok(0)) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
    }
    // Native work is bounded; the trusted helper also has its own deadline.
    eprintln!("native resource probe survived its expected budget");
    ExitCode::FAILURE
}

fn probe_protocol(mode: &str) -> ExitCode {
    let mut input = io::BufReader::new(io::stdin().lock());
    let envelope = match rook_protocol::read_frame(&mut input, MAX_REQUEST_BYTES) {
        Ok(Some(bytes)) => serde_json::from_slice::<rook_protocol::WorkerInput>(&bytes).ok(),
        _ => None,
    };
    let Some(envelope) = envelope else {
        return ExitCode::FAILURE;
    };
    let id = envelope.id.unwrap_or(0);
    let generation = match envelope.command {
        rook_protocol::WorkerCommand::Load { generation, .. } => generation,
        _ => 0,
    };
    let mut output = io::stdout().lock();
    if mode == "--probe-history-reset-drain" {
        let mut response = Response::failure("reset drain probe loaded");
        response.ok = true;
        response.realm_valid = true;
        let _ = write_response(&mut output, id, response);
        let reset = rook_protocol::read_frame(&mut input, MAX_REQUEST_BYTES)
            .ok()
            .flatten()
            .and_then(|bytes| serde_json::from_slice::<rook_protocol::WorkerInput>(&bytes).ok());
        let Some(rook_protocol::WorkerInput {
            id: Some(reset_id),
            command: rook_protocol::WorkerCommand::Reset,
        }) = reset
        else {
            return ExitCode::FAILURE;
        };
        // Model an old-realm synchronous operation finishing before the FIFO
        // Reset reply. The next Load has not received any grants yet.
        let event = rook_protocol::WorkerOutput::History {
            generation,
            request: rook_protocol::HistoryRequest {
                token: 1,
                previous: "https://storage.example/".into(),
                url: "https://storage.example/drained".into(),
            },
        };
        let mut bytes = serde_json::to_vec(&event).unwrap();
        bytes.push(b'\n');
        let _ = output.write_all(&bytes);
        let _ = output.flush();
        let reply = rook_protocol::read_frame(&mut input, MAX_REQUEST_BYTES)
            .ok()
            .flatten()
            .and_then(|bytes| serde_json::from_slice::<rook_protocol::WorkerInput>(&bytes).ok());
        if !matches!(reply,Some(rook_protocol::WorkerInput { id:None,command:rook_protocol::WorkerCommand::DeliverHistory { reply } }) if reply.generation==generation && reply.token==1)
        {
            return ExitCode::FAILURE;
        }
        return if write_response(&mut output, reset_id, Response::failure("realm reset")).is_ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    if mode.starts_with("--probe-history-") {
        let request = rook_protocol::HistoryRequest {
            token: if mode == "--probe-history-credit" {
                2
            } else {
                1
            },
            previous: "https://storage.example/".into(),
            url: if mode == "--probe-history-origin" {
                "https://attacker.example/path"
            } else {
                "https://storage.example/route"
            }
            .into(),
        };
        let event = rook_protocol::WorkerOutput::History {
            generation,
            request: request.clone(),
        };
        let mut bytes = serde_json::to_vec(&event).unwrap();
        bytes.push(b'\n');
        let _ = output.write_all(&bytes);
        let _ = output.flush();
        if !matches!(mode, "--probe-history-origin" | "--probe-history-credit") {
            let reply = rook_protocol::read_frame(&mut input, MAX_REQUEST_BYTES)
                .ok()
                .flatten()
                .and_then(|bytes| {
                    serde_json::from_slice::<rook_protocol::WorkerInput>(&bytes).ok()
                });
            if !matches!(reply,Some(rook_protocol::WorkerInput { id:None, command:rook_protocol::WorkerCommand::DeliverHistory { reply } }) if reply.generation==generation && reply.token==1)
            {
                return ExitCode::FAILURE;
            }
            if mode == "--probe-history-after-reset" {
                let mut response = Response::failure("history reset probe");
                response.ok = true;
                response.realm_valid = true;
                let _ = write_response(&mut output, id, response);
                let reset = rook_protocol::read_frame(&mut input, MAX_REQUEST_BYTES)
                    .ok()
                    .flatten()
                    .and_then(|bytes| {
                        serde_json::from_slice::<rook_protocol::WorkerInput>(&bytes).ok()
                    });
                let Some(rook_protocol::WorkerInput {
                    id: Some(id),
                    command: rook_protocol::WorkerCommand::Reset,
                }) = reset
                else {
                    return ExitCode::FAILURE;
                };
                let _ = write_response(&mut output, id, Response::failure("realm reset"));
            }
            if mode == "--probe-history-after-invalid-realm" {
                let _ = write_response(&mut output, id, Response::failure("invalid realm probe"));
            }
            let event = if mode == "--probe-history-no-cookie-grant" {
                rook_protocol::WorkerOutput::Cookie {
                    generation,
                    request: rook_protocol::CookieRequest {
                        token: 1,
                        set: None,
                    },
                }
            } else {
                rook_protocol::WorkerOutput::History {
                    generation,
                    request: if matches!(
                        mode,
                        "--probe-history-after-reset" | "--probe-history-after-invalid-realm"
                    ) {
                        rook_protocol::HistoryRequest {
                            token: 2,
                            previous: "https://storage.example/route".into(),
                            url: "https://storage.example/next".into(),
                        }
                    } else {
                        request
                    },
                }
            };
            let mut bytes = serde_json::to_vec(&event).unwrap();
            bytes.push(b'\n');
            let _ = output.write_all(&bytes);
            let _ = output.flush();
        }
        std::thread::sleep(std::time::Duration::from_secs(10));
        return ExitCode::SUCCESS;
    }
    if mode == "--probe-cookie-after-reset" {
        let event = rook_protocol::WorkerOutput::Cookie {
            generation,
            request: rook_protocol::CookieRequest {
                token: 1,
                set: None,
            },
        };
        let mut bytes = serde_json::to_vec(&event).unwrap();
        bytes.push(b'\n');
        let _ = output.write_all(&bytes);
        let _ = output.flush();
        if rook_protocol::read_frame(&mut input, MAX_REQUEST_BYTES).is_err() {
            return ExitCode::FAILURE;
        }
        let mut response = Response::failure("cookie reset probe");
        response.ok = true;
        response.realm_valid = true;
        let _ = write_response(&mut output, id, response);
        if let Ok(Some(bytes)) = rook_protocol::read_frame(&mut input, MAX_REQUEST_BYTES)
            && let Ok(envelope) = serde_json::from_slice::<rook_protocol::WorkerInput>(&bytes)
        {
            let _ = write_response(
                &mut output,
                envelope.id.unwrap_or(0),
                Response::failure("realm reset"),
            );
            let event = rook_protocol::WorkerOutput::Cookie {
                generation,
                request: rook_protocol::CookieRequest {
                    token: 2,
                    set: None,
                },
            };
            let mut bytes = serde_json::to_vec(&event).unwrap();
            bytes.push(b'\n');
            let _ = output.write_all(&bytes);
            let _ = output.flush();
        }
    } else if mode == "--probe-storage-after-reset" {
        let change = rook_protocol::StorageChange {
            sequence: 1,
            kind: rook_protocol::StorageKind::Local,
            mutation: rook_protocol::StorageMutation::Set {
                key: vec![107],
                value: vec![118],
            },
        };
        let event = rook_protocol::WorkerOutput::Storage { generation, change };
        let mut bytes = serde_json::to_vec(&event).unwrap();
        bytes.push(b'\n');
        let _ = output.write_all(&bytes);
        let _ = output.flush();
        let mut response = Response::failure("storage reset probe");
        response.ok = true;
        response.realm_valid = true;
        let _ = write_response(&mut output, id, response);
        if let Ok(Some(bytes)) = rook_protocol::read_frame(&mut input, MAX_REQUEST_BYTES)
            && let Ok(envelope) = serde_json::from_slice::<rook_protocol::WorkerInput>(&bytes)
        {
            let _ = write_response(
                &mut output,
                envelope.id.unwrap_or(0),
                Response::failure("realm reset"),
            );
            let event = rook_protocol::WorkerOutput::Storage {
                generation,
                change: rook_protocol::StorageChange {
                    sequence: 2,
                    kind: rook_protocol::StorageKind::Local,
                    mutation: rook_protocol::StorageMutation::Clear,
                },
            };
            let mut bytes = serde_json::to_vec(&event).unwrap();
            bytes.push(b'\n');
            let _ = output.write_all(&bytes);
            let _ = output.flush();
        }
    } else if mode == "--probe-stderr-flood" {
        let _ = output.write_all(b"{");
        let _ = output.flush();
        let _ = io::stderr().lock().write_all(&vec![b'x'; 16384]);
        std::thread::sleep(std::time::Duration::from_secs(5));
    } else {
        for _ in 0..100 {
            if mode == "--probe-reply-replay" {
                let _ = write_response(&mut output, id, Response::failure("trusted replay probe"));
            } else {
                let event = if matches!(mode, "--probe-cookie-no-grant" | "--probe-cookie-replay") {
                    rook_protocol::WorkerOutput::Cookie {
                        generation,
                        request: rook_protocol::CookieRequest {
                            token: 1,
                            set: None,
                        },
                    }
                } else if matches!(mode, "--probe-storage-no-grant" | "--probe-storage-replay") {
                    rook_protocol::WorkerOutput::Storage {
                        generation,
                        change: rook_protocol::StorageChange {
                            sequence: 1,
                            kind: rook_protocol::StorageKind::Local,
                            mutation: rook_protocol::StorageMutation::Set {
                                key: vec![107],
                                value: vec![118],
                            },
                        },
                    }
                } else if mode == "--probe-fetch-flood" {
                    rook_protocol::WorkerOutput::Fetch {
                        generation,
                        request: rook_protocol::FetchRequest {
                            token: 17,
                            url: "http://169.254.169.254/private".into(),
                            method: "GET".into(),
                            mode: "cors".into(),
                            redirect: "follow".into(),
                            credentials: "omit".into(),
                            headers: Vec::new(),
                            body: None,
                        },
                    }
                } else {
                    rook_protocol::WorkerOutput::Resource {
                        generation,
                        request: rook_protocol::ScriptRequest {
                            fallback_encoding: None,
                            kind: rook_protocol::ResourceKind::Script,
                            token: 17,
                            url: "http://169.254.169.254/latest/meta-data/".into(),
                            cors: rook_protocol::CorsMode::None,
                            integrity: None,
                            module: false,
                            module_kind: rook_protocol::ModuleKind::JavaScript,
                        },
                    }
                };
                if let Ok(mut bytes) = serde_json::to_vec(&event) {
                    bytes.push(b'\n');
                    let _ = output.write_all(&bytes);
                    let _ = output.flush();
                }
            }
        }
    }
    std::thread::sleep(std::time::Duration::from_secs(10));
    ExitCode::SUCCESS
}
