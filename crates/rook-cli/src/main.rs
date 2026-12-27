mod agent;
mod capture;
mod daemon;
mod frame_prefetch;
mod mcp;
mod navigation_history;
mod profiles;
mod resource_guard;
mod resources;
mod storage;
mod transport;
mod wait_wake;
mod wire;
mod worker;
#[cfg(target_os = "macos")]
mod worker_output;
use rook_protocol::{MAX_SOURCE_BYTES, Request, Response};
use std::{
    env,
    fs::File,
    io::{self, Read, Write},
    process::ExitCode,
};

fn main() -> ExitCode {
    rook_protocol::startup_profile::mark("cli.enter");
    let result = run();
    rook_protocol::startup_profile::mark("cli.run.return");
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            if env::args().next_back().as_deref() == Some("--json")
                && let Ok(json) = serde_json::to_string(&Response::failure(message.clone()))
            {
                println!("{json}");
            }
            eprintln!("rook: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<bool, String> {
    let mut args: Vec<_> = env::args().skip(1).collect();
    if args.is_empty() || args == ["--help"] {
        println!(concat!(
            "Rook ",
            env!("CARGO_PKG_VERSION"),
            " - Rust browser foundation / isolated V8 worker\n\nUsage:\n  rook js --eval '<script>' [--json]\n  rook js <file.js> [--json]\n  rook open <http(s) URL> [--eval <script>] [--markdown|--a11y|--metadata|--pdf <out.pdf>] [--profile <name>] [--proxy <url>] [--compat-profile default|standard] [--user-agent <ua>] [--accept-language <lang>] [--wait-ms 0..2000] [--json]\n  rook inspect-file <page.html> [--markdown|--a11y|--metadata|--pdf <out.pdf>] [--json]\n  rook page <request.json> [--json]\n  rook agent [--allow-loopback-origin <origin>] [--profile <name>] [--proxy <url>] [--compat-profile default|standard] [--user-agent <ua>] [--accept-language <lang>]\n  rook mcp [--allow-loopback-origin <origin>] [--user-flow-url <https-entry>] [--profile <name>] [--proxy <url>] [--compat-profile default|standard] [--user-agent <ua>] [--accept-language <lang>]\n  rook daemon start|stop|status [--proxy <url>] [--compat-profile default|standard]\n  rook sandbox-check\n  rook resource-check\n\nRust HTML/DOM subset + V8, bounded HTTP(S), local AI sessions; native PNG/SVG/PDF rendering."
        ));
        return Ok(true);
    }
    if args == ["resource-check"] {
        return worker::resource_check().map(|_| true);
    }
    if args == ["sandbox-check"] {
        return worker::sandbox_check().map(|_| true);
    }
    let json = args.last().is_some_and(|arg| arg == "--json");
    if json {
        args.pop();
    }
    let mut policy = rook_net::Policy::default();
    while let Some(index) = args.iter().position(|arg| arg == "--allow-loopback-origin") {
        if index + 1 >= args.len() {
            return Err("missing loopback origin".into());
        }
        let origin = args.remove(index + 1);
        args.remove(index);
        policy.allow_loopback_origin(&origin)?;
    }
    if let Some(index) = args.iter().position(|arg| arg == "--proxy") {
        if index + 1 >= args.len() {
            return Err("missing proxy URL".into());
        }
        let proxy_url = args.remove(index + 1);
        args.remove(index);
        policy.set_proxy(&proxy_url)?;
    }
    if let Some(index) = args.iter().position(|arg| arg == "--compat-profile") {
        if index + 1 >= args.len() {
            return Err("missing compat profile (default|standard)".into());
        }
        let compat = args.remove(index + 1);
        args.remove(index);
        policy.set_compat_profile(&compat)?;
    }
    if let Some(index) = args.iter().position(|arg| arg == "--user-agent") {
        if index + 1 >= args.len() {
            return Err("missing user-agent value".into());
        }
        let ua = args.remove(index + 1);
        args.remove(index);
        policy.set_user_agent(&ua)?;
    }
    if let Some(index) = args.iter().position(|arg| arg == "--accept-language") {
        if index + 1 >= args.len() {
            return Err("missing accept-language value".into());
        }
        let lang = args.remove(index + 1);
        args.remove(index);
        policy.set_accept_language(&lang)?;
    }
    let daemon_socket = if let Some(index) = args.iter().position(|arg| arg == "--daemon-socket") {
        if index + 1 >= args.len() {
            return Err("missing daemon socket path".into());
        }
        let path = std::path::PathBuf::from(args.remove(index + 1));
        args.remove(index);
        Some(path)
    } else if let Some(index) = args.iter().position(|arg| arg == "--daemon") {
        args.remove(index);
        Some(daemon::default_socket_path())
    } else if let Some(index) = args.iter().position(|arg| arg == "--socket") {
        if index + 1 >= args.len() {
            return Err("missing socket path".into());
        }
        let path = std::path::PathBuf::from(args.remove(index + 1));
        args.remove(index);
        Some(path)
    } else {
        None
    };
    if args.first().map(String::as_str) == Some("daemon") {
        let sock = daemon_socket.unwrap_or_else(daemon::default_socket_path);
        return match args.get(1).map(String::as_str) {
            Some("start") if args.len() == 2 => daemon::serve(&sock, policy).map(|_| true),
            Some("stop") if args.len() == 2 => match daemon::request(&sock, &daemon::DaemonRequest::Stop)? {
                daemon::DaemonReply::Stopped => {
                    println!("stopped");
                    Ok(true)
                }
                daemon::DaemonReply::Error { message } => Err(message),
                _ => Err("unexpected daemon reply".into()),
            },
            Some("status") if args.len() == 2 => match daemon::request(&sock, &daemon::DaemonRequest::Status)? {
                daemon::DaemonReply::Status {
                    pid,
                    warm_worker_ready,
                    requests_served,
                } => {
                    println!(
                        "{}",
                        serde_json::json!({
                            "pid": pid,
                            "socket": sock.display().to_string(),
                            "warm_worker_ready": warm_worker_ready,
                            "requests_served": requests_served,
                        })
                    );
                    Ok(true)
                }
                daemon::DaemonReply::Error { message } => Err(message),
                _ => Err("unexpected daemon reply".into()),
            },
            _ => Err("usage: rook daemon start|stop|status [--socket <path>] [--allow-loopback-origin <origin>]".into()),
        };
    }
    let profile_dir = if let Some(index) = args.iter().position(|arg| arg == "--profile-dir") {
        if index + 1 >= args.len() {
            return Err("missing profile directory".into());
        }
        let dir = std::path::PathBuf::from(args.remove(index + 1));
        args.remove(index);
        Some(dir)
    } else {
        None
    };
    let profile_name = if let Some(index) = args.iter().position(|arg| arg == "--profile") {
        if index + 1 >= args.len() {
            return Err("missing profile name".into());
        }
        let name = args.remove(index + 1);
        args.remove(index);
        Some(name)
    } else {
        None
    };
    let profile = profile_name
        .as_ref()
        .map(|name| profiles::ProfileStore::new(profile_dir.clone(), name.clone()))
        .transpose()?;
    let mut http_status = None;
    if args == ["agent"] {
        return agent::serve(policy, profile).map(|_| true);
    }
    if args == ["mcp"] || (args.len() == 3 && args[0] == "mcp" && args[1] == "--user-flow-url") {
        return match mcp::serve(policy, args.get(2).map(String::as_str), profile) {
            Ok(()) => Ok(true),
            Err(error) => {
                eprintln!("rook mcp: {error}");
                Ok(false)
            }
        };
    }
    let output_markdown = if let Some(index) = args.iter().position(|arg| arg == "--markdown") {
        args.remove(index);
        true
    } else {
        false
    };
    let output_a11y = if let Some(index) = args.iter().position(|arg| arg == "--a11y") {
        args.remove(index);
        true
    } else {
        false
    };
    let output_metadata = if let Some(index) = args.iter().position(|arg| arg == "--metadata") {
        args.remove(index);
        true
    } else {
        false
    };
    let output_pdf = if let Some(index) = args.iter().position(|arg| arg == "--pdf") {
        if index + 1 >= args.len() {
            return Err("missing PDF output path".into());
        }
        let path = args.remove(index + 1);
        args.remove(index);
        Some(path)
    } else {
        None
    };
    let capture_snapshot = if let Some(index) = args.iter().position(|arg| arg == "--result-only") {
        args.remove(index);
        false
    } else {
        true
    };
    let wait_ms = if let Some(index) = args.iter().position(|arg| arg == "--wait-ms") {
        if index + 1 >= args.len() {
            return Err("missing wait duration".into());
        }
        let value = args
            .remove(index + 1)
            .parse::<u64>()
            .map_err(|_| "invalid wait duration")?;
        args.remove(index);
        if value > 2000 {
            return Err("wait duration must be 0..2000 ms".into());
        }
        value
    } else {
        0
    };
    if wait_ms > 0 && args.first().is_some_and(|a| a == "js") {
        return Err("wait requires an HTML document".into());
    }
    if matches!(args.as_slice(), [command, _, flag, source]
        if command == "open" && flag == "--eval" && source.len() > MAX_SOURCE_BYTES)
    {
        return Err("source byte limit exceeded".into());
    }
    if let Some(sock) = &daemon_socket {
        let (mut request, target_url) = match args.as_slice() {
            [command, flag, text] if command == "js" && flag == "--eval" => (
                Request {
                    source: text.clone(),
                    ..Default::default()
                },
                None,
            ),
            [command, path] if command == "js" => (
                Request {
                    source: read_text(path, MAX_SOURCE_BYTES)?,
                    ..Default::default()
                },
                None,
            ),
            [command, path] if command == "inspect-file" => {
                let path = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
                let url = url::Url::from_file_path(&path)
                    .map_err(|_| "invalid file URL")?
                    .to_string();
                (
                    Request {
                        html: Some(read_text(
                            path.to_str().ok_or("path must be UTF-8")?,
                            rook_dom::MAX_HTML_BYTES,
                        )?),
                        url: Some(url),
                        ..Default::default()
                    },
                    None,
                )
            }
            [command, path] if command == "page" => (
                serde_json::from_str::<Request>(&read_text(
                    path,
                    rook_protocol::MAX_REQUEST_BYTES,
                )?)
                .map_err(|e| format!("invalid page request: {e}"))?,
                None,
            ),
            [command, url] if command == "open" => (Request::default(), Some(url.clone())),
            [command, url, flag, source] if command == "open" && flag == "--eval" => (
                Request {
                    source: source.clone(),
                    ..Default::default()
                },
                Some(url.clone()),
            ),
            _ => return Err("invalid arguments; run rook --help".into()),
        };
        if output_markdown {
            request
                .actions
                .push(rook_protocol::Action::ExtractMarkdown { selector: None });
            request.capture_snapshot = Some(false);
        } else if output_a11y {
            request
                .actions
                .push(rook_protocol::Action::InspectA11y { visible_only: true });
            request.capture_snapshot = Some(false);
        } else if output_metadata {
            request.actions.push(rook_protocol::Action::ExtractMetadata);
            request.capture_snapshot = Some(false);
        } else if output_pdf.is_some() {
            request.actions.push(rook_protocol::Action::RenderPdf);
            request.capture_snapshot = Some(false);
        } else if !capture_snapshot {
            request.capture_snapshot = Some(false);
        }
        let reply = daemon::request(
            sock,
            &daemon::DaemonRequest::Execute {
                request: Box::new(request),
                url: target_url,
                wait_ms,
                profile_dir,
                profile_name,
            },
        )?;
        let (mut response, status) = match reply {
            daemon::DaemonReply::Executed {
                response,
                http_status,
            } => (*response, http_status),
            daemon::DaemonReply::Error { message } => return Err(message),
            _ => return Err("unexpected daemon reply".into()),
        };
        response.http_status = status;
        return emit_cli_response(
            response,
            json,
            output_markdown,
            output_a11y,
            output_metadata,
            output_pdf.as_deref(),
        );
    }
    rook_protocol::startup_profile::mark("cli.broker.begin");
    let broker = if args.first().is_some_and(|a| a == "js") {
        None
    } else {
        let b = rook_net::Broker::new(policy)?;
        if let Some(p) = &profile {
            let mut dummy_vault = storage::Vault::default();
            let _ = p.load_into(&b.cookie_store(), &mut dummy_vault);
        }
        Some(b)
    };
    rook_protocol::startup_profile::mark("cli.broker.end");
    let mut prepared_worker = None;
    let mut request = match args.as_slice() {
        [command, flag, text] if command == "js" && flag == "--eval" => Request {
            source: text.clone(),
            ..Default::default()
        },
        [command, path] if command == "js" => Request {
            source: read_text(path, MAX_SOURCE_BYTES)?,
            ..Default::default()
        },
        [command, path] if command == "inspect-file" => {
            let path = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
            let url = url::Url::from_file_path(&path)
                .map_err(|_| "invalid file URL")?
                .to_string();
            Request {
                html: Some(read_text(
                    path.to_str().ok_or("path must be UTF-8")?,
                    rook_dom::MAX_HTML_BYTES,
                )?),
                url: Some(url),
                ..Default::default()
            }
        }
        [command, path] if command == "page" => {
            serde_json::from_str::<Request>(&read_text(path, rook_protocol::MAX_REQUEST_BYTES)?)
                .map_err(|e| format!("invalid page request: {e}"))?
        }
        [command, url] if command == "open" => {
            let broker = broker.as_ref().ok_or("network broker unavailable")?;
            let (session, fetched) = worker::Session::fetch_page(broker, url)?;
            prepared_worker = Some(session);
            http_status = Some(fetched.status);
            Request {
                html: Some(fetched.html),
                storage_origin: Some(fetched.url.clone()),
                url: Some(fetched.url),
                scripts_allowed: Some(fetched.scripts_allowed),
                inline_csp_sha256: fetched.inline_csp_sha256,
                stylesheet_policy: fetched.stylesheet_policy,
                document_encoding: Some(fetched.encoding),
                decoding_errors: fetched.decode_errors,
                ..Default::default()
            }
        }
        [command, url, flag, source] if command == "open" && flag == "--eval" => {
            let broker = broker.as_ref().ok_or("network broker unavailable")?;
            let (session, fetched) = worker::Session::fetch_page(broker, url)?;
            prepared_worker = Some(session);
            http_status = Some(fetched.status);
            Request {
                html: Some(fetched.html),
                storage_origin: Some(fetched.url.clone()),
                url: Some(fetched.url),
                source: source.clone(),
                scripts_allowed: Some(fetched.scripts_allowed),
                inline_csp_sha256: fetched.inline_csp_sha256,
                stylesheet_policy: fetched.stylesheet_policy,
                document_encoding: Some(fetched.encoding),
                decoding_errors: fetched.decode_errors,
                ..Default::default()
            }
        }
        _ => return Err("invalid arguments; run rook --help".into()),
    };
    if output_markdown {
        request
            .actions
            .push(rook_protocol::Action::ExtractMarkdown { selector: None });
        request.capture_snapshot = Some(false);
    } else if output_a11y {
        request
            .actions
            .push(rook_protocol::Action::InspectA11y { visible_only: true });
        request.capture_snapshot = Some(false);
    } else if output_metadata {
        request.actions.push(rook_protocol::Action::ExtractMetadata);
        request.capture_snapshot = Some(false);
    } else if output_pdf.is_some() {
        request.actions.push(rook_protocol::Action::RenderPdf);
        request.capture_snapshot = Some(false);
    } else if !capture_snapshot {
        request.capture_snapshot = Some(false);
    }
    if request.source.len() > MAX_SOURCE_BYTES {
        return Err("source byte limit exceeded".into());
    }
    let executed = if request.html.is_some() {
        let broker = broker.as_ref().ok_or("page broker unavailable")?;
        match prepared_worker {
            Some(mut session) => {
                if let Some(p) = &profile {
                    let _ = session.load_profile(p);
                }
                let res = session.execute_page(request, wait_ms);
                if let Some(p) = &profile {
                    let _ = session.save_profile(p);
                }
                res
            }
            None => worker::execute_page(request, broker, wait_ms),
        }
    } else {
        worker::execute(&request)
    };
    rook_protocol::startup_profile::mark("cli.execution.end");
    let mut response =
        executed.unwrap_or_else(|error| Response::failure(format!("worker failure: {error}")));
    response.http_status = http_status;
    emit_cli_response(
        response,
        json,
        output_markdown,
        output_a11y,
        output_metadata,
        output_pdf.as_deref(),
    )
}

fn emit_cli_response(
    response: Response,
    json: bool,
    output_markdown: bool,
    output_a11y: bool,
    output_metadata: bool,
    output_pdf: Option<&str>,
) -> Result<bool, String> {
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    if let Some(pdf_path) = output_pdf
        && response.ok
        && let Some(raw) = &response.result
        && let Ok(env) = serde_json::from_str::<serde_json::Value>(raw)
        && let Some(data_b64) = env.get("data").and_then(serde_json::Value::as_str)
    {
        use base64::Engine;
        let pdf_bytes = base64::engine::general_purpose::STANDARD
            .decode(data_b64)
            .map_err(|e| format!("decode PDF base64: {e}"))?;
        std::fs::write(pdf_path, &pdf_bytes).map_err(|e| format!("write PDF: {e}"))?;
        if json {
            serde_json::to_writer(&mut stdout, &response).map_err(|e| e.to_string())?;
            writeln!(stdout).map_err(|e| e.to_string())?;
        } else {
            writeln!(stdout, "Wrote {} bytes to {pdf_path}", pdf_bytes.len())
                .map_err(|e| e.to_string())?;
        }
    } else if json {
        serde_json::to_writer(&mut stdout, &response).map_err(|e| e.to_string())?;
        writeln!(stdout).map_err(|e| e.to_string())?;
    } else if output_markdown
        && response.ok
        && let Some(raw) = &response.result
        && let Ok(md) = serde_json::from_str::<serde_json::Value>(raw)
    {
        if let Some(text) = md.get("markdown").and_then(serde_json::Value::as_str) {
            writeln!(stdout, "{text}").map_err(|e| e.to_string())?;
        }
    } else if (output_a11y || output_metadata)
        && response.ok
        && let Some(raw) = &response.result
    {
        writeln!(stdout, "{raw}").map_err(|e| e.to_string())?;
    } else {
        for line in &response.console {
            writeln!(stdout, "{line}").map_err(|e| e.to_string())?;
        }
        if let Some(snapshot) = &response.snapshot {
            writeln!(stdout, "{}\n{}", snapshot.title, snapshot.text).map_err(|e| e.to_string())?;
        }
    }
    stdout.flush().map_err(|e| e.to_string())?;
    rook_protocol::startup_profile::mark("cli.stdout.flushed");
    if response.ok {
        Ok(true)
    } else {
        eprintln!(
            "rook: {}",
            response
                .error
                .unwrap_or_else(|| "worker execution failed".into())
        );
        Ok(false)
    }
}

fn read_text(path: &str, limit: usize) -> Result<String, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|e| format!("cannot read input: {e}"))?
        .take((limit + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err("source byte limit exceeded".into());
    }
    String::from_utf8(bytes).map_err(|_| "input must be UTF-8".into())
}
