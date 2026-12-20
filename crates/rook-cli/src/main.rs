mod agent;
mod capture;
mod frame_prefetch;
mod mcp;
mod navigation_history;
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
            " - Rust browser foundation / isolated V8 worker\n\nUsage:\n  rook js --eval '<script>' [--json]\n  rook js <file.js> [--json]\n  rook open <http(s) URL> [--eval <script>] [--wait-ms 0..2000] [--json]\n  rook inspect-file <page.html> [--json]\n  rook page <request.json> [--json]\n  rook agent [--allow-loopback-origin <origin>]\n  rook mcp [--allow-loopback-origin <origin>] [--user-flow-url <https-entry>]\n  rook sandbox-check\n  rook resource-check\n\nRust HTML/DOM subset + V8, bounded HTTP(S), local AI sessions; native PNG rendering is a bounded subset."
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
    let mut http_status = None;
    if args == ["agent"] {
        return agent::serve(policy).map(|_| true);
    }
    if args == ["mcp"] || (args.len() == 3 && args[0] == "mcp" && args[1] == "--user-flow-url") {
        return match mcp::serve(policy, args.get(2).map(String::as_str)) {
            Ok(()) => Ok(true),
            Err(error) => {
                eprintln!("rook mcp: {error}");
                Ok(false)
            }
        };
    }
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
    rook_protocol::startup_profile::mark("cli.broker.begin");
    let broker = if args.first().is_some_and(|a| a == "js") {
        None
    } else {
        Some(rook_net::Broker::new(policy)?)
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
    if !capture_snapshot {
        request.capture_snapshot = Some(false);
    }
    if request.source.len() > MAX_SOURCE_BYTES {
        return Err("source byte limit exceeded".into());
    }
    let executed = if request.html.is_some() {
        let broker = broker.as_ref().ok_or("page broker unavailable")?;
        match prepared_worker {
            Some(mut session) => session.execute_page(request, wait_ms),
            None => worker::execute_page(request, broker, wait_ms),
        }
    } else {
        worker::execute(&request)
    };
    rook_protocol::startup_profile::mark("cli.execution.end");
    let mut response =
        executed.unwrap_or_else(|error| Response::failure(format!("worker failure: {error}")));
    response.http_status = http_status;
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    if json {
        serde_json::to_writer(&mut stdout, &response).map_err(|e| e.to_string())?;
        writeln!(stdout).map_err(|e| e.to_string())?;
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
