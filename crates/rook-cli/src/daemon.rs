//! Warm pre-sandboxed CLI daemon over an owner-only (0600) Unix domain socket.
//! Keeps a clean pre-sandboxed `rook-worker` alive between one-shot CLI calls
//! so macOS `/usr/bin/sandbox-exec` startup (~8.9 ms) is amortized while every
//! request still executes inside a fresh V8 isolate and full OS sandbox.
#[cfg(unix)]
use crate::{profiles::ProfileStore, resources::Service, worker};
#[cfg(unix)]
use rook_protocol::{MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, WorkerCommand};
use rook_protocol::{Request, Response};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::{
    io::{BufReader, Write},
    sync::Arc,
};

#[derive(Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum DaemonRequest {
    Status,
    Stop,
    Execute {
        request: Box<Request>,
        #[serde(default)]
        url: Option<String>,
        #[serde(default)]
        wait_ms: u64,
        #[serde(default)]
        profile_dir: Option<PathBuf>,
        #[serde(default)]
        profile_name: Option<String>,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum DaemonReply {
    Status {
        pid: u32,
        warm_worker_ready: bool,
        requests_served: u64,
    },
    Stopped,
    Executed {
        response: Box<Response>,
        #[serde(default)]
        http_status: Option<u16>,
    },
    Error {
        message: String,
    },
}

pub fn default_socket_path() -> PathBuf {
    if let Ok(path) = std::env::var("ROOK_DAEMON_SOCKET")
        && !path.is_empty()
    {
        return PathBuf::from(path);
    }
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR")
        && !runtime_dir.is_empty()
    {
        return PathBuf::from(runtime_dir).join("rook").join("daemon.sock");
    }
    let tmp = std::env::temp_dir();
    let user = std::env::var("USER").unwrap_or_else(|_| "user".into());
    let clean_user: String = user
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(32)
        .collect();
    tmp.join(format!("rook-daemon-{clean_user}"))
        .join("daemon.sock")
}

#[cfg(unix)]
pub fn serve(socket_path: &Path, policy: rook_net::Policy) -> Result<(), String> {
    use std::os::unix::{fs::PermissionsExt, net::UnixListener};
    if let Some(parent) = socket_path.parent() {
        if let Ok(meta) = std::fs::symlink_metadata(parent)
            && meta.file_type().is_symlink()
        {
            return Err("refusing to bind daemon socket inside a symlink directory".into());
        }
        std::fs::create_dir_all(parent).map_err(|e| format!("create daemon socket dir: {e}"))?;
        // Lock parent directory to owner-only (0700) BEFORE binding socket so no
        // other local user can race bind() -> chmod(0600).
        std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("chmod 0700 daemon socket dir: {e}"))?;
    }
    if let Ok(meta) = std::fs::symlink_metadata(socket_path) {
        if meta.file_type().is_symlink() {
            return Err("refusing to overwrite symlink at daemon socket path".into());
        }
        let _ = std::fs::remove_file(socket_path);
    }
    let listener =
        UnixListener::bind(socket_path).map_err(|e| format!("bind daemon socket: {e}"))?;
    std::fs::set_permissions(socket_path, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("chmod 0600 daemon socket: {e}"))?;

    struct SocketCleanup(PathBuf);
    impl Drop for SocketCleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _cleanup = SocketCleanup(socket_path.to_path_buf());

    let broker = rook_net::Broker::new(policy)?;
    let service = Service::new(broker);
    let mut warm_worker = Some(worker::Session::start(service.clone())?);
    let mut requests_served = 0u64;

    // Signal readiness to callers on stdout.
    {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "READY {}", socket_path.display());
        let _ = out.flush();
    }

    for stream in listener.incoming() {
        let mut stream = match stream {
            Ok(s) => s,
            Err(e) => return Err(format!("daemon accept failed: {e}")),
        };
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(15)));
        let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(15)));
        let frame = {
            let mut reader = BufReader::new(&stream);
            rook_protocol::read_frame(&mut reader, MAX_REQUEST_BYTES)
        };
        let req = match frame {
            Ok(Some(bytes)) => match serde_json::from_slice::<DaemonRequest>(&bytes) {
                Ok(r) => r,
                Err(e) => {
                    let _ = send_reply(
                        &mut stream,
                        &DaemonReply::Error {
                            message: format!("invalid daemon request: {e}"),
                        },
                    );
                    continue;
                }
            },
            Ok(None) => continue,
            Err(e) => {
                let _ = send_reply(&mut stream, &DaemonReply::Error { message: e });
                continue;
            }
        };
        match req {
            DaemonRequest::Status => {
                let _ = send_reply(
                    &mut stream,
                    &DaemonReply::Status {
                        pid: std::process::id(),
                        warm_worker_ready: warm_worker.is_some(),
                        requests_served,
                    },
                );
            }
            DaemonRequest::Stop => {
                drop(warm_worker.take());
                let _ = send_reply(&mut stream, &DaemonReply::Stopped);
                break;
            }
            DaemonRequest::Execute {
                mut request,
                url,
                wait_ms,
                profile_dir,
                profile_name,
            } => {
                if wait_ms > 2000 {
                    let _ = send_reply(
                        &mut stream,
                        &DaemonReply::Error {
                            message: "wait duration must be 0..2000 ms".into(),
                        },
                    );
                    continue;
                }
                let profile = match profile_name {
                    Some(name) => match ProfileStore::new(profile_dir, name) {
                        Ok(p) => Some(p),
                        Err(e) => {
                            let _ = send_reply(&mut stream, &DaemonReply::Error { message: e });
                            continue;
                        }
                    },
                    None => None,
                };
                let reply = run_one_shot(
                    &service,
                    &mut warm_worker,
                    &mut request,
                    url.as_deref(),
                    wait_ms,
                    profile.as_ref(),
                );
                requests_served += 1;
                let _ = send_reply(&mut stream, &reply);
                // Re-warm a clean sandboxed worker immediately after answering so
                // the next caller pays zero sandbox-exec latency.
                if warm_worker.is_none() {
                    warm_worker = worker::Session::start(service.clone()).ok();
                }
            }
        }
    }
    Ok(())
}

#[cfg(unix)]
fn run_one_shot(
    service: &Arc<Service>,
    warm_worker: &mut Option<worker::Session>,
    request: &mut Request,
    url: Option<&str>,
    wait_ms: u64,
    profile: Option<&ProfileStore>,
) -> DaemonReply {
    let mut session = match warm_worker.take() {
        Some(w) => w,
        None => match worker::Session::start(service.clone()) {
            Ok(w) => w,
            Err(e) => return DaemonReply::Error { message: e },
        },
    };
    if let Some(p) = profile {
        let _ = session.load_profile(p);
    }
    let mut http_status = None;
    if let Some(target_url) = url {
        let cookies = session.cookies();
        let broker = service.session_broker(cookies);
        match broker.fetch(target_url) {
            Ok(fetched) => {
                http_status = Some(fetched.status);
                request.html = Some(fetched.html);
                request.storage_origin = Some(fetched.url.clone());
                request.url = Some(fetched.url);
                request.scripts_allowed = Some(fetched.scripts_allowed);
                request.inline_csp_sha256 = fetched.inline_csp_sha256;
                request.stylesheet_policy = fetched.stylesheet_policy;
                request.document_encoding = Some(fetched.encoding);
                request.decoding_errors = fetched.decode_errors;
            }
            Err(e) => {
                *warm_worker = Some(session);
                return DaemonReply::Error { message: e };
            }
        }
    }
    let executed = if request.html.is_some() {
        session.execute_page(request.clone(), wait_ms)
    } else {
        // Pure JS mode (`rook js`): run in an empty HTML-free realm on the warm sandboxed worker.
        let mut js_req = request.clone();
        js_req.html = Some(String::new());
        js_req.capture_snapshot = Some(false);
        session.execute_page(js_req, 0)
    };
    if let Some(p) = profile {
        let _ = session.save_profile(p);
    }
    let response = executed.unwrap_or_else(|e| Response::failure(format!("worker failure: {e}")));
    // Reset the worker cleanly so no page state, cookies, or storage carry over
    // to the next one-shot CLI call. If reset fails or deadline retired the worker,
    // drop it so a brand new sandboxed worker is pre-warmed.
    let reusable = response.ok
        && !session.execution_deadline_retired()
        && session.call(WorkerCommand::Reset).is_ok()
        && !session.execution_deadline_retired();
    if reusable && profile.is_none() {
        session.cookies().clear();
        *warm_worker = Some(session);
    }
    DaemonReply::Executed {
        response: Box::new(response),
        http_status,
    }
}

#[cfg(unix)]
fn send_reply(stream: &mut impl Write, reply: &DaemonReply) -> Result<(), String> {
    let mut bytes = serde_json::to_vec(reply).map_err(|e| e.to_string())?;
    if bytes.len() >= MAX_RESPONSE_BYTES {
        return Err("daemon response size limit exceeded".into());
    }
    bytes.push(b'\n');
    stream
        .write_all(&bytes)
        .and_then(|_| stream.flush())
        .map_err(|e| e.to_string())
}

#[cfg(unix)]
pub fn request(socket_path: &Path, req: &DaemonRequest) -> Result<DaemonReply, String> {
    use std::os::unix::net::UnixStream;
    let mut stream = UnixStream::connect(socket_path).map_err(|e| {
        format!(
            "cannot connect to rook daemon at {}: {e}",
            socket_path.display()
        )
    })?;
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(20)));
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(10)));
    let mut bytes = serde_json::to_vec(req).map_err(|e| e.to_string())?;
    if bytes.len() >= MAX_REQUEST_BYTES {
        return Err("daemon request size limit exceeded".into());
    }
    bytes.push(b'\n');
    stream
        .write_all(&bytes)
        .and_then(|_| stream.flush())
        .map_err(|e| format!("write daemon request: {e}"))?;
    let mut reader = BufReader::new(&stream);
    let frame = rook_protocol::read_frame(&mut reader, MAX_RESPONSE_BYTES)?
        .ok_or("rook daemon closed connection without reply")?;
    serde_json::from_slice(&frame).map_err(|e| format!("invalid daemon reply: {e}"))
}

#[cfg(not(unix))]
pub fn serve(_socket_path: &Path, _policy: rook_net::Policy) -> Result<(), String> {
    Err("rook daemon requires Unix domain sockets".into())
}

#[cfg(not(unix))]
pub fn request(_socket_path: &Path, _req: &DaemonRequest) -> Result<DaemonReply, String> {
    Err("rook daemon requires Unix domain sockets".into())
}
