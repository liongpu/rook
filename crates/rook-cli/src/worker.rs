use rook_launch::{Child, PipedChild};
use rook_protocol::{MAX_RESPONSE_BYTES, Request, Response, WORKER_TIMEOUT_MS};
use std::{
    io::{BufReader, PipeReader, PipeWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub fn execute(request: &Request) -> Result<Response, String> {
    let input = serde_json::to_vec(request).map_err(|e| e.to_string())?;
    let (bytes, _) = invoke(&[], &input)?;
    serde_json::from_slice(&bytes).map_err(|e| format!("invalid worker response: {e}"))
}

fn sibling() -> Result<PathBuf, String> {
    let current = std::env::current_exe().map_err(|e| e.to_string())?;
    let name = format!("rook-worker{}", std::env::consts::EXE_SUFFIX);
    current
        .parent()
        .ok_or("cannot find executable directory")?
        .join(name)
        .canonicalize()
        .map_err(|_| "missing rook-worker beside rook; build/package both executables".into())
}

fn spawn_sandboxed(worker: &Path, arguments: &[&str]) -> Result<PipedChild, String> {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::CString;
        let worker_path = worker.to_str().ok_or("worker path must be UTF-8")?;
        if worker_path.chars().any(char::is_control) {
            return Err("unsupported worker path".into());
        }
        let quoted = serde_json::to_string(worker_path).map_err(|e| e.to_string())?;
        let profile = format!(
            r#"
(version 1)
(deny default)
(allow process-exec (literal {quoted}))
(allow file-read-metadata)
(allow file-read* (literal {quoted})
    (literal "/")
    (subpath "/System/Library") (subpath "/usr/lib")
    (subpath "/usr/share/zoneinfo")
    (literal "/dev/urandom") (literal "/dev/random") (literal "/dev/null"))
(allow sysctl-read)
(allow signal (target self))
"#
        );
        let profile = CString::new(profile).map_err(|e| e.to_string())?;
        let worker = CString::new(worker_path).map_err(|e| e.to_string())?;
        let arguments = arguments
            .iter()
            .map(|value| CString::new(*value))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        let argv = [c"-p", profile.as_c_str(), worker.as_c_str()]
            .into_iter()
            .chain(arguments.iter().map(|value| value.as_c_str()))
            .chain([c"--broker-handshake"])
            .collect::<Vec<_>>();
        rook_launch::spawn(
            c"/usr/bin/sandbox-exec",
            &argv,
            &[c"TZ=UTC", c"LANG=en_US.UTF-8"],
        )
        .map_err(|e| format!("cannot launch sandboxed worker: {e}"))
    }
    #[cfg(target_os = "linux")]
    {
        use std::ffi::CString;
        let worker_path = worker.to_str().ok_or("worker path must be UTF-8")?;
        if worker_path.chars().any(char::is_control) {
            return Err("unsupported worker path".into());
        }
        let worker_c = CString::new(worker_path).map_err(|e| e.to_string())?;
        let arguments = arguments
            .iter()
            .map(|value| CString::new(*value))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        let argv = arguments
            .iter()
            .map(|value| value.as_c_str())
            .chain([c"--broker-handshake"])
            .collect::<Vec<_>>();
        rook_launch::spawn(
            worker_c.as_c_str(),
            &argv,
            &[c"TZ=UTC", c"LANG=en_US.UTF-8"],
        )
        .map_err(|e| format!("cannot launch Linux sandboxed worker: {e}"))
    }
    #[cfg(target_os = "windows")]
    {
        use std::ffi::CString;
        let worker_path = worker.to_str().ok_or("worker path must be UTF-8")?;
        if worker_path.chars().any(char::is_control) {
            return Err("unsupported worker path".into());
        }
        let worker_c = CString::new(worker_path).map_err(|e| e.to_string())?;
        let arguments = arguments
            .iter()
            .map(|value| CString::new(*value))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        let argv = arguments
            .iter()
            .map(|value| value.as_c_str())
            .chain([c"--broker-handshake"])
            .collect::<Vec<_>>();
        rook_launch::spawn(
            worker_c.as_c_str(),
            &argv,
            &[
                c"LOCALAPPDATA=C:\\",
                c"PATH=C:\\Windows\\System32",
                c"SYSTEMDRIVE=C:",
                c"SYSTEMROOT=C:\\Windows",
                c"TEMP=C:\\",
                c"TMP=C:\\",
                c"TZ=UTC",
                c"USERPROFILE=C:\\",
                c"WINDIR=C:\\Windows",
            ],
        )
        .map_err(|e| format!("cannot launch Windows sandboxed worker: {e}"))
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = (worker, arguments);
        Err(
            "OS sandbox backend not implemented for this platform; refusing unsandboxed execution"
                .into(),
        )
    }
}

pub(crate) struct Job(pub(crate) Child, pub(crate) bool);
impl Job {
    fn signal_if_running(&mut self) -> bool {
        if !self.1 {
            return false;
        }
        match self.0.try_wait() {
            Ok(None) => {
                let _ = self.0.kill();
                true
            }
            Ok(Some(_)) => false,
            Err(_) => {
                self.1 = false;
                false
            }
        }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        if self.signal_if_running() {
            let _ = self.0.wait();
        }
    }
}

#[cfg(unix)]
fn read_bootstrap_ready(
    stdout: &mut (impl Read + std::os::fd::AsFd),
    timeout: Duration,
) -> Result<(), String> {
    use rustix::{
        event::{PollFd, PollFlags, poll},
        fs::{OFlags, fcntl_getfl, fcntl_setfl},
        io::Errno,
    };
    use std::io::ErrorKind;

    let deadline = Instant::now() + timeout;
    let flags = fcntl_getfl(&*stdout).map_err(|e| format!("worker bootstrap pipe flags: {e}"))?;
    fcntl_setfl(&*stdout, flags | OFlags::NONBLOCK)
        .map_err(|e| format!("worker bootstrap pipe setup: {e}"))?;
    let result = (|| {
        let expected = rook_protocol::WORKER_BOOTSTRAP_READY;
        let mut bytes = [0; rook_protocol::WORKER_BOOTSTRAP_READY.len()];
        let mut read = 0;
        while read < bytes.len() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("worker bootstrap deadline exceeded".into());
            }
            let millis =
                i32::try_from(remaining.as_nanos().div_ceil(1_000_000)).unwrap_or(i32::MAX);
            let mut pipe = [PollFd::new(&*stdout, PollFlags::IN)];
            match poll(&mut pipe, millis) {
                Ok(0) | Err(Errno::INTR) => continue,
                Ok(_) if pipe[0].revents().intersects(PollFlags::IN | PollFlags::HUP) => {}
                Ok(_) => return Err("worker bootstrap pipe unavailable".into()),
                Err(e) => return Err(format!("worker bootstrap pipe wait: {e}")),
            }
            match stdout.read(&mut bytes[read..]) {
                Ok(0) => return Err("invalid worker bootstrap frame".into()),
                Ok(count) => {
                    let next = read + count;
                    if bytes[read..next] != expected[read..next] {
                        return Err("invalid worker bootstrap frame".into());
                    }
                    read = next;
                }
                Err(e) if matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock) => {}
                Err(e) => return Err(format!("worker bootstrap pipe read: {e}")),
            }
        }
        Ok(())
    })();
    // The caller transfers stdout to a blocking reader only after the barrier.
    // Read exactly READY above so subsequent frames remain ordered in the pipe.
    let restore =
        fcntl_setfl(&*stdout, flags).map_err(|e| format!("worker bootstrap pipe restore: {e}"));
    result.and(restore)
}

#[cfg(target_os = "windows")]
fn read_bootstrap_ready(stdout: &mut PipeReader, timeout: Duration) -> Result<(), String> {
    rook_launch::read_bootstrap_prefix(stdout, rook_protocol::WORKER_BOOTSTRAP_READY, timeout)
}

#[cfg(not(any(unix, target_os = "windows")))]
fn read_bootstrap_ready(_: &mut PipeReader, _: Duration) -> Result<(), String> {
    Err("OS sandbox bootstrap backend unavailable".into())
}

// Both sides wait at this bounded native barrier. A queued/public request
// cannot reach the worker until the broker has permanently sealed startup CPU
// accounting. Failed/missing/replayed handshakes retire the still-owned child.
fn bootstrap(
    job: &Arc<std::sync::Mutex<Job>>,
    guard: &crate::resource_guard::Guard,
    stdin: &mut PipeWriter,
    stdout: &mut PipeReader,
    fetched: Option<&AtomicBool>,
) -> Result<(), String> {
    let result = (|| {
        read_bootstrap_ready(stdout, Duration::from_millis(WORKER_TIMEOUT_MS))?;
        guard.finish_bootstrap()?;
        // Only prime an isolate when there is still network work to overlap.
        let acknowledgement = if fetched.is_some_and(|done| !done.load(Ordering::Acquire)) {
            rook_protocol::PARENT_BOOTSTRAP_PRIME
        } else {
            rook_protocol::PARENT_BOOTSTRAP_START
        };
        stdin
            .write_all(acknowledgement)
            .and_then(|_| stdin.flush())
            .map_err(|_| "worker bootstrap acknowledgement failed".into())
    })();
    if result.is_err() {
        kill_job(job);
    }
    if let Some(reason) = guard.error() {
        return Err(reason);
    }
    result
}

fn invoke(arguments: &[&str], input: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let PipedChild {
        child,
        mut stdin,
        mut stdout,
        stderr,
    } = spawn_sandboxed(&sibling()?, arguments)?;
    let job = Arc::new(std::sync::Mutex::new(Job(child, true)));
    let guard = crate::resource_guard::Guard::start(job.clone(), None, None, || {})?;
    let started = Instant::now();
    bootstrap(&job, &guard, &mut stdin, &mut stdout, None)?;
    let exceeded = Arc::new(AtomicBool::new(false));
    std::thread::scope(|threads| {
        let excess = exceeded.clone();
        let output = threads.spawn(move || read_bounded(stdout, MAX_RESPONSE_BYTES, excess));
        let excess = exceeded.clone();
        let errors = threads.spawn(move || read_bounded(stderr, 8192, excess));
        let writer = threads.spawn(move || {
            let result = stdin.write_all(input);
            drop(stdin);
            result
        });
        let status = loop {
            if exceeded.load(Ordering::Relaxed) {
                kill_job(&job);
                break Err("worker IPC output limit exceeded".to_owned());
            }
            if started.elapsed() >= Duration::from_millis(WORKER_TIMEOUT_MS) {
                kill_job(&job);
                break Err("worker hard deadline exceeded".to_owned());
            }
            if let Some(reason) = guard.error() {
                break Err(reason);
            }
            {
                let mut owned = job.lock().map_err(|_| "worker ownership poisoned")?;
                match owned.0.try_wait() {
                    Ok(Some(status)) => break Ok(status),
                    Ok(None) => {}
                    Err(error) => {
                        owned.1 = false;
                        break Err(error.to_string());
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        if let Ok(mut owned) = job.lock()
            && owned.1
        {
            let _ = owned.0.wait();
        }
        let bytes = output.join().map_err(|_| "worker stdout reader failed")??;
        let diagnostics = errors.join().map_err(|_| "worker stderr reader failed")??;
        let written = writer.join().map_err(|_| "worker stdin writer failed")?;
        if let Some(reason) = guard.error() {
            return Err(reason);
        }
        let status = status?;
        if !status.success() {
            return Err(format!(
                "worker exited with {status}: {}",
                String::from_utf8_lossy(&diagnostics)
            ));
        }
        written.map_err(|e| format!("worker input failed: {e}"))?;
        if exceeded.load(Ordering::Relaxed) {
            return Err("worker IPC output limit exceeded".into());
        }
        Ok((bytes, diagnostics))
    })
}

fn read_bounded(
    reader: impl Read,
    limit: usize,
    exceeded: Arc<AtomicBool>,
) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take((limit + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        exceeded.store(true, Ordering::Relaxed);
    }
    Ok(bytes)
}

pub fn sandbox_check() -> Result<(), String> {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("rook-sandbox-{}-{unique}", std::process::id()));
    std::fs::create_dir(&directory).map_err(|e| e.to_string())?;
    let result = (|| {
        let sentinel = directory.join("private.txt");
        std::fs::write(&sentinel, b"private sandbox sentinel").map_err(|e| e.to_string())?;
        let sentinel = sentinel.to_str().ok_or("sentinel path must be UTF-8")?;
        let (bytes, _) = invoke(&["--probe-sandbox", sentinel], &[])?;
        let results: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        for permission in [
            "read_denied",
            "write_denied",
            "network_denied",
            "process_denied",
        ] {
            if results[permission] != true {
                return Err(format!("sandbox probe failed: {permission}"));
            }
        }
        let stalled = invoke(&["--probe-stall"], &[]);
        if !matches!(&stalled, Err(error) if error.contains("hard deadline")) {
            return Err("parent hard deadline probe failed".into());
        }
        let flooded = invoke(&["--probe-flood"], &[]);
        if !matches!(&flooded, Err(error) if error.contains("IPC output limit")) {
            return Err("IPC bound probe failed".into());
        }
        let mut results = results;
        check_worker_rust_heap_limit()?;
        results["worker_rust_heap_enforced"] = true.into();
        results["parent_deadline_enforced"] = true.into();
        results["ipc_bound_enforced"] = true.into();
        for (mode, key) in [
            ("--probe-event-flood", "resource_event_bound_enforced"),
            ("--probe-fetch-flood", "fetch_event_bound_enforced"),
            ("--probe-reply-replay", "response_id_enforced"),
            ("--probe-stderr-flood", "persistent_stderr_bound_enforced"),
            ("--probe-storage-no-grant", "storage_origin_grant_enforced"),
            ("--probe-storage-replay", "storage_sequence_enforced"),
            (
                "--probe-storage-after-reset",
                "storage_reset_revocation_enforced",
            ),
            ("--probe-cookie-no-grant", "cookie_origin_grant_enforced"),
            ("--probe-cookie-replay", "cookie_sequence_enforced"),
            (
                "--probe-cookie-after-reset",
                "cookie_reset_revocation_enforced",
            ),
            ("--probe-history-origin", "history_origin_rewrite_enforced"),
            ("--probe-history-replay", "history_sequence_enforced"),
            (
                "--probe-history-after-reset",
                "history_reset_revocation_enforced",
            ),
            (
                "--probe-history-after-invalid-realm",
                "history_invalid_realm_revocation_enforced",
            ),
            (
                "--probe-history-no-cookie-grant",
                "history_cannot_create_cookie_grant",
            ),
            ("--probe-history-credit", "history_credit_enforced"),
        ] {
            let service =
                crate::resources::Service::new(rook_net::Broker::new(rook_net::Policy::default())?);
            let mut session = Session::start_mode(service.clone(), mode)?;
            let started = Instant::now();
            let response = session.call(rook_protocol::WorkerCommand::Load {
                generation: 0,
                storage: Default::default(),
                inline_csp_sha256: Vec::new(),
                style_access: None,
                user_agent_override: None,
                language_override: None,
                request: Request {
                    html: Some("<p>probe</p>".into()),
                    url: Some("https://storage.example/".into()),
                    storage_origin: if matches!(
                        mode,
                        "--probe-storage-replay"
                            | "--probe-storage-after-reset"
                            | "--probe-cookie-replay"
                            | "--probe-cookie-after-reset"
                    ) {
                        Some("https://storage.example/".into())
                    } else {
                        None
                    },
                    ..Default::default()
                },
            });
            if matches!(
                mode,
                "--probe-storage-after-reset"
                    | "--probe-cookie-after-reset"
                    | "--probe-history-after-reset"
            ) {
                if !response.as_ref().is_ok_and(|r| r.ok) {
                    return Err("storage reset probe load failed".into());
                }
                let _ = session.call(rook_protocol::WorkerCommand::Reset);
            }
            loop {
                let exited = session
                    .job
                    .lock()
                    .map_err(|_| "probe process lock poisoned")?
                    .0
                    .try_wait()
                    .map_err(|e| e.to_string())?
                    .is_some();
                if exited && session.exceeded.load(Ordering::Relaxed) {
                    break;
                }
                if started.elapsed() > Duration::from_secs(1) {
                    return Err(format!("persistent IPC probe failed: {mode}"));
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            if service.pool_started() {
                return Err("invalid resource probe reached network pool".into());
            }
            results[key] = true.into();
        }
        {
            let service =
                crate::resources::Service::new(rook_net::Broker::new(rook_net::Policy::default())?);
            let mut session = Session::start_mode(service.clone(), "--probe-history-reset-drain")?;
            let response = session.call(rook_protocol::WorkerCommand::Load {
                generation: 0,
                storage: Default::default(),
                inline_csp_sha256: Vec::new(),
                style_access: None,
                user_agent_override: None,
                language_override: None,
                request: Request {
                    html: Some("<p>drain</p>".into()),
                    url: Some("https://storage.example/".into()),
                    ..Default::default()
                },
            })?;
            if !response.ok {
                return Err("history reset drain probe load failed".into());
            }
            session
                .call(rook_protocol::WorkerCommand::Reset)
                .map_err(|e| format!("history Reset FIFO drain failed: {e}"))?;
            let started = Instant::now();
            loop {
                if let Some(status) = session
                    .job
                    .lock()
                    .map_err(|_| "probe process lock poisoned")?
                    .0
                    .try_wait()
                    .map_err(|e| e.to_string())?
                {
                    if !status.success() || session.exceeded.load(Ordering::Relaxed) {
                        return Err("history Reset FIFO probe did not exit cleanly".into());
                    }
                    break;
                }
                if started.elapsed() > Duration::from_secs(1) {
                    return Err("history Reset FIFO probe exit deadline".into());
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            if service.pool_started() {
                return Err("history Reset probe started network pool".into());
            }
            results["history_reset_FIFO_drain_enforced"] = true.into();
        }
        println!("{results}");
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(directory);
    result
}

pub fn resource_check() -> Result<(), String> {
    #[cfg(not(unix))]
    return Err("native resource guard backend unsupported".into());
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        let service =
            crate::resources::Service::new(rook_net::Broker::new(rook_net::Policy::default())?);
        let mut healthy = Session::start(service.clone())?;
        let load = || rook_protocol::WorkerCommand::Load {
            generation: 0,
            storage: Default::default(),
            inline_csp_sha256: Vec::new(),
            style_access: None,
            user_agent_override: None,
            language_override: None,
            request: Request {
                html: Some("<p>healthy</p>".into()),
                url: Some("https://resource.example/".into()),
                storage_origin: Some("https://resource.example/".into()),
                ..Default::default()
            },
        };
        if !healthy.call(load())?.ok {
            return Err("healthy resource sentinel load failed".into());
        }
        let mut rows = Vec::new();
        for (mode, expected) in [
            ("--probe-resource-cpu-idle", "CPU"),
            ("--probe-resource-memory-idle", "memory"),
        ] {
            let mut target = Session::start_mode(service.clone(), mode)?;
            let initial = target.call(load())?;
            if !initial.ok
                || !target
                    .storage
                    .lock()
                    .map_err(|_| "storage poisoned")?
                    .active()
            {
                return Err("resource probe did not establish a document grant".into());
            }
            let started = Instant::now();
            let mut reset_cpu = None;
            let mut kernel_cpu_seconds = None;
            if expected == "CPU" {
                let attestation: [u64; 2] = serde_json::from_str(
                    initial
                        .result
                        .as_deref()
                        .ok_or("worker kernel CPU limit absent")?,
                )
                .map_err(|error| error.to_string())?;
                if attestation[0] > attestation[1]
                    || attestation[1] > rook_protocol::WORKER_CPU_CEILING_SECONDS
                {
                    return Err("worker kernel CPU limit is above its ceiling".into());
                }
                kernel_cpu_seconds = Some(attestation);
                while target.guard.last().is_none_or(|u| u.cpu_ns < 250_000_000) {
                    if started.elapsed() > Duration::from_secs(5) {
                        return Err("CPU producer did not start".into());
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                let before = target.guard.last().unwrap().cpu_ns;
                if !target.call(rook_protocol::WorkerCommand::Reset)?.ok || !target.call(load())?.ok
                {
                    return Err("native CPU producer Reset/Load failed".into());
                }
                let after = target.guard.last().unwrap().cpu_ns;
                if after < before {
                    return Err("Reset/Load cleared CPU usage".into());
                }
                reset_cpu = Some(serde_json::json!({"before":before,"after":after,"correct":true}));
            }
            let reason = loop {
                if let Some(reason) = target.guard.error() {
                    break reason;
                }
                if started.elapsed() > Duration::from_secs(45) {
                    return Err(format!("native resource probe deadline: {mode}"));
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            if !(reason.contains(expected)
                || (expected == "memory" && reason.contains("footprint")))
            {
                return Err(format!("wrong native resource rejection: {reason}"));
            }
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                let storage_revoked = !target
                    .storage
                    .lock()
                    .map_err(|_| "storage poisoned")?
                    .active();
                let scope_revoked = target.scope.lock().is_ok_and(|scope| {
                    scope.document_url().is_empty() && scope.cookie_document.is_none()
                });
                let status = target
                    .job
                    .lock()
                    .map_err(|_| "job poisoned")?
                    .0
                    .try_wait()
                    .map_err(|e| e.to_string())?;
                if storage_revoked
                    && scope_revoked
                    && let Some(status) = status
                {
                    if status.signal() != Some(9) {
                        return Err("native budget did not SIGKILL owned worker".into());
                    }
                    break;
                }
                if Instant::now() >= deadline {
                    return Err("native budget failed to revoke/reap while idle".into());
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            let last = target.guard.last().ok_or("native resource sample absent")?;
            for command in [rook_protocol::WorkerCommand::Reset, load()] {
                if !target.call(command).is_err_and(|e| e == reason) {
                    return Err("resource-killed worker could resume".into());
                }
            }
            let response = healthy.call(rook_protocol::WorkerCommand::Execute(Request {
                source: "6*7".into(),
                ..Default::default()
            }))?;
            if !response.ok
                || response.result.as_deref() != Some("42")
                || !healthy
                    .storage
                    .lock()
                    .map_err(|_| "storage poisoned")?
                    .active()
            {
                return Err("resource trip affected a separate worker/session grant".into());
            }
            rows.push(serde_json::json!({"mode":mode,"correct":true,"reason":reason,"signal":9,"after_Load_idle":true,"Reset_Load_CPU_preserved":reset_cpu,"kernel_cpu_limits_seconds":kernel_cpu_seconds,"scope_storage_cookie_grants_revoked":true,"Reset_Load_rejected":true,"other_worker_healthy":true,"elapsed_idle_ms":started.elapsed().as_millis(),"last":{"cpu_ns":last.cpu_ns,"resident_bytes":last.resident_bytes,"observed_peak_footprint_bytes":last.peak_footprint_bytes}}));
        }
        let error = invoke(&["--probe-resource-memory-oneshot"], &[])
            .err()
            .ok_or("one-shot native memory probe survived")?;
        if !error.contains("memory budget") && !error.contains("footprint budget") {
            return Err(format!("one-shot resource probe wrong rejection: {error}"));
        }
        if service.pool_started() {
            return Err("native resource probes acquired network IO".into());
        }
        rows.push(serde_json::json!({"name":"one-shot native memory budget","correct":true,"error":error}));
        let worker_pool = check_worker_pool(&service, &mut healthy, load)?;
        let rust_heap = check_worker_rust_heap(&service, &mut healthy, load)?;
        println!(
            "{}",
            serde_json::json!({"scope":"Shared requested Rust and tracked V8 backing-store budget, parent-enforced sampled per-worker budgets, and an aggregate worker RSS budget per broker. Sampling and scheduling overshoot remain for the process counters.","limits":{"cpu_ns":crate::resource_guard::CPU_NS,"resident_bytes":crate::resource_guard::MEMORY_BYTES,"peak_footprint_bytes":crate::resource_guard::MEMORY_BYTES,"interval_ms":crate::resource_guard::INTERVAL.as_millis()},"results":rows,"worker_pool":worker_pool,"rust_heap":rust_heap})
        );
        Ok(())
    }
}

fn check_worker_rust_heap_limit() -> Result<(), String> {
    let (output, diagnostics) = invoke(&["--probe-resource-rust-heap"], &[])?;
    if output != format!("{}\n", rook_protocol::WORKER_RUST_HEAP_BYTES).as_bytes()
        || !diagnostics.is_empty()
    {
        return Err("Worker allocation probe did not confirm its shared limit and reuse".into());
    }
    Ok(())
}

#[cfg(unix)]
fn check_worker_rust_heap(
    service: &Arc<crate::resources::Service>,
    healthy: &mut Session,
    load: impl Fn() -> rook_protocol::WorkerCommand,
) -> Result<serde_json::Value, String> {
    use rook_protocol::WORKER_RUST_HEAP_BYTES;
    use std::os::unix::process::ExitStatusExt;

    check_worker_rust_heap_limit()?;

    let mut target = Session::start_mode(service.clone(), "--probe-resource-rust-heap-exit")?;
    if !target.call(load())?.ok
        || !target.storage.lock().is_ok_and(|storage| storage.active())
        || !target
            .scope
            .lock()
            .is_ok_and(|scope| scope.cookie_document.is_some() && !scope.document_url().is_empty())
    {
        return Err("Rust heap probe did not establish document grants".into());
    }

    let deadline = Instant::now() + Duration::from_secs(3);
    let status = loop {
        let status = target
            .job
            .lock()
            .map_err(|_| "job poisoned")?
            .0
            .try_wait()
            .map_err(|error| error.to_string())?;
        if let Some(status) = status
            && target.storage.lock().is_ok_and(|storage| !storage.active())
            && target.scope.lock().is_ok_and(|scope| {
                scope.document_url().is_empty() && scope.cookie_document.is_none()
            })
        {
            break status;
        }
        if Instant::now() >= deadline {
            return Err("Rust heap exhaustion failed to retire/revoke while idle".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    if status.signal() != Some(6)
        || target.guard.error().is_some()
        || target.call(rook_protocol::WorkerCommand::Reset).is_ok()
        || target.call(load()).is_ok()
    {
        return Err(format!("unexpected Rust heap retirement status: {status}"));
    }
    let response = healthy.call(rook_protocol::WorkerCommand::Execute(Request {
        source: "6*7".into(),
        ..Default::default()
    }))?;
    if !response.ok || response.result.as_deref() != Some("42") || service.pool_started() {
        return Err(
            "Rust heap retirement affected the healthy worker or started network IO".into(),
        );
    }
    Ok(serde_json::json!({
        "correct": true,
        "limit_bytes": WORKER_RUST_HEAP_BYTES,
        "fallible_allocation_reallocation_and_reuse": true,
        "shared_backing_store_limit_and_reuse": true,
        "infallible_allocation_signal": status.signal(),
        "sampled_guard_tripped": false,
        "scope_storage_cookie_grants_revoked_while_idle": true,
        "Reset_Load_rejected": true,
        "other_worker_healthy": true,
    }))
}

#[cfg(unix)]
fn check_worker_pool(
    service: &Arc<crate::resources::Service>,
    healthy: &mut Session,
    load: impl Fn() -> rook_protocol::WorkerCommand,
) -> Result<serde_json::Value, String> {
    use crate::resource_guard::{MEMORY_BYTES, WORKER_POOL_RSS_BYTES};
    use std::os::unix::process::ExitStatusExt;

    let start_holder = || -> Result<Session, String> {
        let mut worker = Session::start_mode(service.clone(), "--probe-resource-memory-hold")?;
        if !worker.call(load())?.ok {
            return Err("worker pool probe Load failed".into());
        }
        Ok(worker)
    };
    let held_rss = |worker: &Session| -> Result<u64, String> {
        let deadline = Instant::now() + Duration::from_secs(6);
        loop {
            if let Some(reason) = worker.guard.error() {
                return Err(reason);
            }
            if let Some(usage) = worker.guard.last()
                && usage.resident_bytes >= 190 * 1024 * 1024
            {
                return Ok(usage.resident_bytes);
            }
            if Instant::now() >= deadline {
                return Err("worker pool probe did not reach the expected RSS".into());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    };

    let first = start_holder()?;
    held_rss(&first)?;
    let second = start_holder()?;
    held_rss(&second)?;
    let mut victim = start_holder()?;
    let deadline = Instant::now() + Duration::from_secs(6);
    let reason = loop {
        if let Some(reason) = victim.guard.error()
            && !victim
                .storage
                .lock()
                .map_err(|_| "storage poisoned")?
                .active()
            && victim.scope.lock().is_ok_and(|scope| {
                scope.document_url().is_empty() && scope.cookie_document.is_none()
            })
            && let Some(status) = victim
                .job
                .lock()
                .map_err(|_| "job poisoned")?
                .0
                .try_wait()
                .map_err(|error| error.to_string())?
        {
            if status.signal() != Some(9) || !reason.contains("worker pool RSS budget") {
                return Err(format!("wrong aggregate worker retirement: {reason}"));
            }
            break reason;
        }
        if Instant::now() >= deadline {
            return Err("worker pool exceeded its idle retirement deadline".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    };

    let rss = [&first, &second, &victim, &*healthy]
        .map(|worker| worker.guard.last().map_or(0, |usage| usage.resident_bytes));
    if rss.iter().any(|&bytes| bytes == 0 || bytes > MEMORY_BYTES)
        || rss.iter().sum::<u64>() <= WORKER_POOL_RSS_BYTES
        || !victim
            .call(rook_protocol::WorkerCommand::Reset)
            .is_err_and(|error| error == reason)
        || !victim.call(load()).is_err_and(|error| error == reason)
    {
        return Err(
            "worker pool trip did not preserve individual budgets or retire the grant".into(),
        );
    }
    drop(first);
    let replacement = start_holder()?;
    held_rss(&replacement)?;
    held_rss(&second)?;
    let response = healthy.call(rook_protocol::WorkerCommand::Execute(Request {
        source: "6*7".into(),
        ..Default::default()
    }))?;
    if !response.ok || response.result.as_deref() != Some("42") || service.pool_started() {
        return Err("worker pool trip affected the healthy session or started network work".into());
    }
    Ok(serde_json::json!({
        "correct": true,
        "limit_bytes": WORKER_POOL_RSS_BYTES,
        "last_worker_resident_bytes": rss,
        "signal": 9,
        "reason": reason,
        "retired_while_idle": true,
        "scope_storage_cookie_grants_revoked": true,
        "Reset_Load_rejected": true,
        "other_worker_healthy": true,
        "headroom_reused_with_retired_session_held": true,
    }))
}

pub(crate) fn kill_job(job: &Arc<std::sync::Mutex<Job>>) {
    let mut job = job.lock().unwrap_or_else(|p| p.into_inner());
    if job.signal_if_running() && job.0.wait().is_err() {
        job.1 = false;
    }
}

/// A single sandboxed worker process with bounded, one-at-a-time NDJSON IPC.
/// Neither a page nor a caller-supplied path can choose this executable.
pub struct Session {
    job: Arc<std::sync::Mutex<Job>>,
    requests: Option<crate::wire::Sender>,
    responses: Option<std::sync::mpsc::Receiver<Result<Response, String>>>,
    threads: Vec<std::thread::JoinHandle<()>>,
    exceeded: Arc<AtomicBool>,
    dead: bool,
    scope: Arc<std::sync::Mutex<crate::resources::Scope>>,
    service: Arc<crate::resources::Service>,
    storage: Arc<std::sync::Mutex<crate::storage::Vault>>,
    capture_snapshot: bool,
    sequence: u64,
    expected: Arc<std::sync::atomic::AtomicU64>,
    guard: crate::resource_guard::Guard,
}

struct LaunchOverlap<'a> {
    guarded: Option<std::sync::mpsc::SyncSender<()>>,
    fetched: &'a AtomicBool,
}

// The broker may fetch the requested document once the owned child and its
// guard exist. The prepared Session is joined before the caller can send page
// bytes or create grants, so bootstrap sealing still precedes all worker input.
fn launch_and_fetch<S: Send, D>(
    launch: impl FnOnce(std::sync::mpsc::SyncSender<()>, &AtomicBool) -> Result<S, String> + Send,
    fetch: impl FnOnce() -> Result<D, String>,
) -> Result<(S, D), String> {
    let fetched = AtomicBool::new(false);
    std::thread::scope(|threads| {
        let (ready, guarded) = std::sync::mpsc::sync_channel(1);
        let fetched = &fetched;
        let worker = std::thread::Builder::new()
            .name("rook-page-start".into())
            .spawn_scoped(threads, move || launch(ready, fetched))
            .map_err(|e| format!("cannot start prepared page launch: {e}"))?;
        let document = guarded.recv().is_ok().then(fetch);
        fetched.store(true, Ordering::Release);
        let worker = worker
            .join()
            .map_err(|_| "prepared page launch thread failed")??;
        let document = document.ok_or("guarded page launch was not acknowledged")??;
        Ok((worker, document))
    })
}

impl Session {
    pub fn start(service: Arc<crate::resources::Service>) -> Result<Self, String> {
        Self::start_mode(service, "--serve")
    }
    pub(crate) fn prepare_frame(
        service: Arc<crate::resources::Service>,
        fetched: &AtomicBool,
    ) -> Result<Self, String> {
        Self::start_bound(
            service,
            "--serve-prepared",
            Arc::new(rook_net::CookieStore::default()),
            Some(LaunchOverlap {
                guarded: None,
                fetched,
            }),
        )
    }
    pub fn start_page(broker: &rook_net::Broker) -> Result<Self, String> {
        Self::start_bound(
            crate::resources::Service::new(broker.clone()),
            "--serve-prepared",
            broker.cookie_store(),
            None,
        )
    }
    pub fn fetch_page(
        broker: &rook_net::Broker,
        url: &str,
    ) -> Result<(Self, rook_net::Fetched), String> {
        Self::fetch_bound(
            crate::resources::Service::new(broker.clone()),
            broker,
            || broker.fetch(url),
        )
    }
    pub fn fetch_session_page(
        service: Arc<crate::resources::Service>,
        url: &str,
        scripting_enabled: bool,
    ) -> Result<(Self, rook_net::Fetched), String> {
        let broker = service
            .session_broker(Arc::new(rook_net::CookieStore::default()))
            .with_document_scripting(scripting_enabled);
        Self::fetch_bound(service, &broker, || broker.fetch(url))
    }
    pub fn fetch_session_frame(
        service: Arc<crate::resources::Service>,
        url: &str,
        embedding: Arc<rook_net::FrameEmbedding>,
        scripting_enabled: bool,
    ) -> Result<(Self, rook_net::Fetched), String> {
        let broker = service
            .session_broker(Arc::new(rook_net::CookieStore::default()))
            .with_document_scripting(scripting_enabled)
            .for_frame(embedding);
        Self::fetch_bound(service, &broker, || broker.fetch(url))
    }
    fn fetch_bound(
        service: Arc<crate::resources::Service>,
        broker: &rook_net::Broker,
        fetch: impl FnOnce() -> Result<rook_net::Fetched, String>,
    ) -> Result<(Self, rook_net::Fetched), String> {
        launch_and_fetch(
            |ready, fetched| {
                Self::start_bound(
                    service,
                    "--serve-prepared",
                    broker.cookie_store(),
                    Some(LaunchOverlap {
                        guarded: Some(ready),
                        fetched,
                    }),
                )
            },
            || {
                rook_protocol::startup_profile::mark("cli.fetch.begin");
                let fetched = fetch()?;
                rook_protocol::startup_profile::mark("cli.fetch.end");
                Ok(fetched)
            },
        )
    }
    fn start_mode(service: Arc<crate::resources::Service>, mode: &str) -> Result<Self, String> {
        Self::start_bound(
            service,
            mode,
            Arc::new(rook_net::CookieStore::default()),
            None,
        )
    }
    pub fn network_broker(&self) -> Result<rook_net::Broker, String> {
        Ok(self.service.session_broker(
            self.scope
                .lock()
                .map_err(|_| "document scope poisoned")?
                .cookies
                .clone(),
        ))
    }
    pub(crate) fn resource_service(&self) -> &crate::resources::Service {
        &self.service
    }
    pub(crate) fn child_service(&self) -> Arc<crate::resources::Service> {
        self.service.clone()
    }
    pub(crate) fn cancellation(&self) -> crate::resource_guard::Cancellation {
        self.guard.cancellation()
    }
    fn resource_task(
        &self,
        request: rook_protocol::ScriptRequest,
        timeout: Duration,
    ) -> impl FnOnce() -> Result<rook_protocol::ResourceReply, String> + Send + use<> {
        let service = self.service.clone();
        let scope = self.scope.clone();
        move || service.blocking(&scope, &request, timeout)
    }
    pub fn document_url(&self) -> Result<String, String> {
        Ok(self
            .scope
            .lock()
            .map_err(|_| "document scope poisoned")?
            .document_url()
            .into())
    }
    fn start_bound(
        service: Arc<crate::resources::Service>,
        mode: &str,
        cookies: Arc<rook_net::CookieStore>,
        overlap: Option<LaunchOverlap<'_>>,
    ) -> Result<Self, String> {
        rook_protocol::startup_profile::mark("cli.worker_spawn.begin");
        let PipedChild {
            child,
            mut stdin,
            mut stdout,
            stderr,
        } = spawn_sandboxed(&sibling()?, &[mode])?;
        rook_protocol::startup_profile::mark("cli.worker_spawn.end");
        let job = Arc::new(std::sync::Mutex::new(Job(child, true)));
        let expected = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let (requests, incoming) = crate::wire::channel(
            rook_protocol::MAX_RESOURCES + rook_protocol::MAX_FETCH_REQUESTS + 16,
        );
        let (outgoing, responses) = std::sync::mpsc::sync_channel(1);
        let exceeded = Arc::new(AtomicBool::new(false));
        let scope = Arc::new(std::sync::Mutex::new(
            crate::resources::Scope::with_cookies(cookies),
        ));
        let storage = Arc::new(std::sync::Mutex::new(crate::storage::Vault::default()));
        let budget_scope = scope.clone();
        let budget_storage = storage.clone();
        #[cfg(unix)]
        let diagnostic_wait = {
            let mut diagnostics = crate::worker_output::Diagnostics::new(stderr, exceeded.clone())
                .map_err(|error| format!("cannot initialize worker diagnostics: {error}"))?;
            Some(Box::new(move |deadline| diagnostics.wait_until(deadline))
                as crate::resource_guard::DiagnosticWait)
        };
        #[cfg(not(unix))]
        let diagnostic_wait = {
            let stderr_exceeded = exceeded.clone();
            let stderr_job = job.clone();
            std::thread::spawn(move || {
                let _ = read_bounded(stderr, 8192, stderr_exceeded.clone());
                if stderr_exceeded.load(Ordering::Relaxed) {
                    kill_job(&stderr_job);
                }
            });
            None
        };
        let guard = crate::resource_guard::Guard::start(
            job.clone(),
            Some(service.worker_rss.clone()),
            diagnostic_wait,
            move || {
                if let Ok(mut scope) = budget_scope.lock() {
                    scope.invalidate();
                    scope.cookie_document = None;
                    scope.cookies.clear();
                }
                if let Ok(mut storage) = budget_storage.lock() {
                    storage.revoke();
                }
            },
        )?;
        if let Some(ready) = overlap.as_ref().and_then(|launch| launch.guarded.as_ref()) {
            if !guard.alive() {
                return Err(guard
                    .error()
                    .unwrap_or_else(|| "prepared worker exited before bootstrap".into()));
            }
            ready
                .send(())
                .map_err(|_| "prepared page launch receiver closed")?;
        }
        bootstrap(
            &job,
            &guard,
            &mut stdin,
            &mut stdout,
            overlap.map(|launch| launch.fetched),
        )?;
        let read_storage = storage.clone();
        let read_scope = scope.clone();
        let read_service = service.clone();
        let read_writer = requests.clone();
        let excess = exceeded.clone();
        let read_job = job.clone();
        let read_expected = expected.clone();
        let execution = guard.execution_monitor();
        let reader = std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let frame = match rook_protocol::read_frame(&mut reader, MAX_RESPONSE_BYTES) {
                    Ok(Some(bytes)) => {
                        match serde_json::from_slice::<rook_protocol::WorkerOutput>(&bytes) {
                            Ok(rook_protocol::WorkerOutput::ExecutionWindow {
                                sequence,
                                remaining_us,
                            }) => match execution.update(sequence, remaining_us) {
                                Ok(()) => continue,
                                Err(error) => Err(error),
                            },
                            Ok(rook_protocol::WorkerOutput::Reply { id, response }) => {
                                if id == 0
                                    || read_expected
                                        .compare_exchange(
                                            id,
                                            0,
                                            Ordering::AcqRel,
                                            Ordering::Acquire,
                                        )
                                        .is_err()
                                {
                                    Err("unexpected/replayed worker response ID".into())
                                } else {
                                    match read_storage.lock() {
                                        Ok(mut storage) => {
                                            storage.finish_reply(id);
                                            if let Ok(mut scope) = read_scope.lock() {
                                                scope.cookie_finish_reply(id, response.realm_valid);
                                            }
                                            if !response.realm_valid {
                                                storage.revoke();
                                            }
                                            Ok(*response)
                                        }
                                        Err(_) => Err("storage scope poisoned".into()),
                                    }
                                }
                            }
                            Ok(rook_protocol::WorkerOutput::History {
                                generation,
                                request,
                            }) => {
                                let sent = read_scope
                                    .lock()
                                    .map_err(|_| "history scope poisoned".to_string())
                                    .and_then(|mut scope| scope.history(generation, &request))
                                    .and_then(|reply| {
                                        let mut bytes =
                                            serde_json::to_vec(&rook_protocol::WorkerInput {
                                                id: None,
                                                command:
                                                    rook_protocol::WorkerCommand::DeliverHistory {
                                                        reply,
                                                    },
                                            })
                                            .map_err(|e| e.to_string())?;
                                        bytes.push(b'\n');
                                        read_writer.try_send(bytes).map_err(|_| {
                                            "history reply input unavailable".to_string()
                                        })
                                    });
                                if sent.is_err() {
                                    excess.store(true, Ordering::Relaxed);
                                    let _ = outgoing.try_send(Err("invalid history event".into()));
                                    kill_job(&read_job);
                                    break;
                                }
                                continue;
                            }
                            Ok(rook_protocol::WorkerOutput::Cookie {
                                generation,
                                request,
                            }) => {
                                let reply = read_scope
                                    .lock()
                                    .map_err(|_| "cookie scope poisoned".to_string())
                                    .and_then(|mut scope| scope.cookie(generation, &request));
                                let sent = reply.and_then(|reply| {
                                    let mut bytes =
                                        serde_json::to_vec(&rook_protocol::WorkerInput {
                                            id: None,
                                            command: rook_protocol::WorkerCommand::DeliverCookie {
                                                reply,
                                            },
                                        })
                                        .map_err(|e| e.to_string())?;
                                    bytes.push(b'\n');
                                    read_writer
                                        .try_send(bytes)
                                        .map_err(|_| "cookie reply input unavailable".to_string())
                                });
                                if sent.is_err() {
                                    excess.store(true, Ordering::Relaxed);
                                    let _ = outgoing.try_send(Err("invalid cookie event".into()));
                                    kill_job(&read_job);
                                    break;
                                }
                                continue;
                            }
                            Ok(rook_protocol::WorkerOutput::Storage { generation, change }) => {
                                if !read_storage
                                    .lock()
                                    .is_ok_and(|mut store| store.apply(generation, &change).is_ok())
                                {
                                    excess.store(true, Ordering::Relaxed);
                                    let _ = outgoing.try_send(Err("invalid storage event".into()));
                                    kill_job(&read_job);
                                    break;
                                }
                                continue;
                            }
                            Ok(rook_protocol::WorkerOutput::FrameMessage {
                                generation,
                                message,
                            }) => {
                                let queued = read_scope
                                    .lock()
                                    .map_err(|_| "frame message scope poisoned".to_owned())
                                    .and_then(|mut scope| {
                                        scope.queue_frame_message(generation, message)
                                    });
                                match queued {
                                    Ok(queued) => {
                                        if queued {
                                            read_service.frame_message_wake.notify();
                                        }
                                        continue;
                                    }
                                    Err(error) => Err(error),
                                }
                            }
                            Ok(rook_protocol::WorkerOutput::Resource {
                                generation,
                                request,
                            }) => {
                                read_service.submit(
                                    &read_scope,
                                    generation,
                                    request,
                                    &read_writer,
                                    &excess,
                                );
                                if excess.load(Ordering::Relaxed) {
                                    let _ = outgoing
                                        .try_send(Err("invalid worker resource event".into()));
                                    if let Ok(mut scope) = read_scope.lock() {
                                        scope.invalidate();
                                    }
                                    kill_job(&read_job);
                                    break;
                                }
                                continue;
                            }
                            Ok(rook_protocol::WorkerOutput::CancelFetch { generation, token }) => {
                                let valid = read_scope.lock().is_ok_and(|mut scope| {
                                    scope.cancel_fetch(generation, token).is_ok()
                                });
                                if !valid {
                                    excess.store(true, Ordering::Relaxed);
                                    let _ =
                                        outgoing.try_send(Err("invalid fetch cancellation".into()));
                                    kill_job(&read_job);
                                    break;
                                }
                                continue;
                            }
                            Ok(rook_protocol::WorkerOutput::Fetch {
                                generation,
                                request,
                            }) => {
                                read_service.submit_fetch(
                                    &read_scope,
                                    generation,
                                    request,
                                    &read_writer,
                                    &excess,
                                );
                                if excess.load(Ordering::Relaxed) {
                                    let _ =
                                        outgoing.try_send(Err("invalid worker fetch event".into()));
                                    if let Ok(mut scope) = read_scope.lock() {
                                        scope.invalidate();
                                    }
                                    kill_job(&read_job);
                                    break;
                                }
                                continue;
                            }
                            Err(error) => Err(format!("invalid worker frame: {error}")),
                        }
                    }
                    Ok(None) => {
                        let _ = outgoing.try_send(Err("session worker closed".into()));
                        if let Ok(mut scope) = read_scope.lock() {
                            scope.invalidate();
                        }
                        kill_job(&read_job);
                        break;
                    }
                    Err(error) => {
                        let _ = outgoing.try_send(Err(error));
                        if let Ok(mut scope) = read_scope.lock() {
                            scope.invalidate();
                        }
                        kill_job(&read_job);
                        break;
                    }
                };
                let failed = frame.is_err();
                if outgoing.try_send(frame).is_err() {
                    excess.store(true, Ordering::Relaxed);
                    if let Ok(mut scope) = read_scope.lock() {
                        scope.invalidate();
                    }
                    kill_job(&read_job);
                    break;
                }
                if failed {
                    excess.store(true, Ordering::Relaxed);
                    if let Ok(mut scope) = read_scope.lock() {
                        scope.invalidate();
                    }
                    kill_job(&read_job);
                    break;
                }
            }
        });
        let writer = std::thread::spawn(move || {
            while let Ok(frame) = incoming.recv() {
                let bytes = &frame.bytes;
                if bytes.is_empty() {
                    break;
                }
                if stdin.write_all(bytes).and_then(|_| stdin.flush()).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            job,
            requests: Some(requests),
            responses: Some(responses),
            threads: vec![writer, reader],
            exceeded,
            dead: false,
            scope,
            storage,
            service,
            capture_snapshot: true,
            sequence: 0,
            expected,
            guard,
        })
    }
    pub(crate) fn pop_frame_message(&self) -> Option<rook_protocol::FrameMessage> {
        self.scope.lock().ok()?.pop_frame_message()
    }
    pub fn call(&mut self, command: rook_protocol::WorkerCommand) -> Result<Response, String> {
        self.call_with_wait_wake(command, None)
    }
    pub(crate) fn can_accept_work(&self) -> bool {
        !self.dead && self.guard.alive()
    }
    pub(crate) fn execution_deadline_retired(&self) -> bool {
        self.guard.error().as_deref() == Some(crate::resource_guard::EXECUTION_RETIRED)
    }
    pub(crate) fn call_with_wait_wake(
        &mut self,
        command: rook_protocol::WorkerCommand,
        wake: Option<(&crate::wait_wake::WaitWake, u64)>,
    ) -> Result<Response, String> {
        fn execution_timeout() -> Response {
            let mut response = Response::failure("execution deadline exceeded");
            response
                .warnings
                .push(crate::resource_guard::EXECUTION_RETIRED.into());
            response
        }
        if let Some(error) = self.guard.error() {
            if error == crate::resource_guard::EXECUTION_RETIRED {
                return Ok(execution_timeout());
            }
            return Err(error);
        }
        if !self.can_accept_work() {
            return Err("session worker unavailable; close and recreate session".into());
        }
        let mut result = self.call_inner(command, wake);
        if let Some(error) = self.guard.error() {
            result = Err(error);
        }
        if result.is_err() {
            if let Ok(mut storage) = self.storage.lock() {
                storage.revoke();
            }
            if let Ok(mut scope) = self.scope.lock() {
                scope.invalidate();
                scope.cookie_document = None;
                scope.cookies.clear();
            }
            self.dead = true;
            kill_job(&self.job);
        }
        if result
            .as_ref()
            .is_err_and(|error| error == crate::resource_guard::EXECUTION_RETIRED)
        {
            return Ok(execution_timeout());
        }
        result
    }
    pub(crate) fn begin_retirement(&mut self) {
        if self.dead {
            return;
        }
        self.dead = true;
        if let Ok(mut storage) = self.storage.lock() {
            storage.revoke();
        }
        if let Ok(mut scope) = self.scope.lock() {
            scope.invalidate();
            scope.cookie_document = None;
            scope.cookies.clear();
        }
        self.job
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .signal_if_running();
    }
    fn call_inner(
        &mut self,
        command: rook_protocol::WorkerCommand,
        wake: Option<(&crate::wait_wake::WaitWake, u64)>,
    ) -> Result<Response, String> {
        self.guard.check()?;
        // Drain old document writes through Reset's FIFO reply before granting
        // the next origin. Public load metadata does not grant storage access.
        if matches!(command, rook_protocol::WorkerCommand::Load { .. })
            && self
                .storage
                .lock()
                .map_err(|_| "storage poisoned")?
                .active()
        {
            self.call(rook_protocol::WorkerCommand::Reset)?;
        }
        let scope = &self.scope;
        let storage = &self.storage;
        let service = &self.service;
        let capture_snapshot = &mut self.capture_snapshot;
        let command = self.guard.authorize(|| {
            let command = match command {
                rook_protocol::WorkerCommand::Load {
                    mut request,
                    inline_csp_sha256,
                    user_agent_override,
                    language_override,
                    ..
                } => {
                    *capture_snapshot = request.capture_snapshot.unwrap_or(true);
                    let stylesheet_policy = request.stylesheet_policy.take();
                    let style_access = stylesheet_policy
                        .as_ref()
                        .map(rook_protocol::StylesheetPolicy::access);
                    let policy = service.policy();
                    let user_agent_override = user_agent_override
                        .or_else(|| request.user_agent_override.take())
                        .or_else(|| policy.effective_user_agent().map(str::to_owned));
                    let language_override = language_override
                        .or_else(|| request.language_override.take())
                        .or_else(|| policy.effective_navigator_language());
                    let generation = scope.lock().map_err(|_| "document scope poisoned")?.begin(
                        request.url.as_deref().unwrap_or("about:blank"),
                        request.scripts_allowed.unwrap_or(true)
                            && request.scripting_enabled.unwrap_or(true),
                        stylesheet_policy,
                    )?;
                    if request
                        .storage_origin
                        .as_ref()
                        .is_some_and(|origin| Some(origin) != request.url.as_ref())
                    {
                        return Err("storage provenance differs from loaded URL".into());
                    }
                    scope
                        .lock()
                        .map_err(|_| "document scope poisoned")?
                        .cookie_document = request.storage_origin.clone();
                    let storage = storage
                        .lock()
                        .map_err(|_| "storage poisoned")?
                        .begin(request.storage_origin.as_deref(), generation)?;
                    rook_protocol::WorkerCommand::Load {
                        generation,
                        storage,
                        request,
                        inline_csp_sha256,
                        style_access,
                        user_agent_override,
                        language_override,
                    }
                }
                rook_protocol::WorkerCommand::Resume { reply, .. } => {
                    rook_protocol::WorkerCommand::Resume {
                        generation: scope
                            .lock()
                            .map_err(|_| "document scope poisoned")?
                            .generation(),
                        reply,
                    }
                }
                rook_protocol::WorkerCommand::DeliverFrameMessage { delivery, .. } => {
                    rook_protocol::WorkerCommand::DeliverFrameMessage {
                        generation: scope
                            .lock()
                            .map_err(|_| "document scope poisoned")?
                            .generation(),
                        delivery,
                    }
                }
                command => command,
            };
            Ok(command)
        })?;
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or("worker request sequence exhausted")?;
        let id = self.sequence;
        if matches!(command, rook_protocol::WorkerCommand::Reset) {
            self.scope
                .lock()
                .map_err(|_| "cookie scope poisoned")?
                .cookie_reset_after(id);
            self.storage
                .lock()
                .map_err(|_| "storage poisoned")?
                .reset_after_reply(id);
        }
        let profile_started = rook_protocol::execution_profile::timestamp();
        let profile_kind = match &command {
            rook_protocol::WorkerCommand::Load { .. } => "load",
            rook_protocol::WorkerCommand::Resume { .. } => "resume",
            rook_protocol::WorkerCommand::Wait { .. } => "wait",
            _ => "command",
        };
        let input = rook_protocol::WorkerInput {
            id: Some(id),
            command,
        };
        let deadline = Instant::now() + Duration::from_millis(WORKER_TIMEOUT_MS);
        self.expected.store(id, Ordering::Release);
        self.guard.check()?;
        if !self.guard.alive() {
            return Err("session worker unavailable".into());
        }
        let writer = self.requests.as_ref().ok_or("worker closed")?;
        rook_protocol::emit_worker_input(input, |bytes, bulk| {
            if bulk {
                writer.bulk(bytes, deadline, None).map_err(String::from)
            } else {
                writer.try_send(bytes)
            }
        })?;
        let _armed = wake.map(|(source, observed)| source.arm(observed, id, writer));
        let response = self
            .responses
            .as_ref()
            .ok_or("worker closed")?
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| "session worker hard deadline or disconnect")??;
        rook_protocol::execution_profile::broker_reply(profile_started, id, profile_kind);
        self.guard.check()?;
        if self.exceeded.load(Ordering::Relaxed) {
            return Err("session IPC output limit exceeded".into());
        }
        if !response.ok && !response.realm_valid {
            self.scope
                .lock()
                .map_err(|_| "document scope poisoned")?
                .invalidate();
        }
        Ok(response)
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        rook_protocol::startup_profile::mark("cli.session_drop.begin");
        self.begin_retirement();
        kill_job(&self.job);
        self.guard.stop();
        rook_protocol::startup_profile::mark("cli.worker_reaped");
        if let Some(sender) = self.requests.take() {
            let _ = sender.try_send(Vec::new());
        }
        self.responses.take();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
        rook_protocol::startup_profile::mark("cli.session_drop.end");
    }
}

pub fn execute_page(
    request: Request,
    broker: &rook_net::Broker,
    wait_ms: u64,
) -> Result<Response, String> {
    Session::start_page(broker)?.execute_page(request, wait_ms)
}

impl Session {
    pub fn execute_page(&mut self, mut request: Request, wait_ms: u64) -> Result<Response, String> {
        // Keep only the delayed evaluation work. The complete HTML and all
        // provenance move together into the initial guarded Load.
        let after_wait = (wait_ms > 0).then(|| Request {
            source: std::mem::take(&mut request.source),
            actions: std::mem::take(&mut request.actions),
            capture_snapshot: request.capture_snapshot.replace(false),
            ..Default::default()
        });
        rook_protocol::startup_profile::mark("cli.load.begin");
        let response = self.call(rook_protocol::WorkerCommand::Load {
            generation: 0,
            storage: Default::default(),
            inline_csp_sha256: std::mem::take(&mut request.inline_csp_sha256),
            style_access: None,
            user_agent_override: request.user_agent_override.take(),
            language_override: request.language_override.take(),
            request,
        })?;
        rook_protocol::startup_profile::mark("cli.load.reply");
        let mut response = self.settle(response)?;
        if !response.ok || response.navigation.is_some() {
            return Ok(response);
        }
        let Some(after_wait) = after_wait else {
            return Ok(response);
        };
        let mut console = std::mem::take(&mut response.console);
        response = self.call(rook_protocol::WorkerCommand::Wait {
            selector: None,
            text: None,
            text_gone: None,
            network_idle: false,
            await_promise: false,
            document_complete: false,
            timeout_ms: wait_ms,
            capture_snapshot: false,
        })?;
        append_console(&mut console, &mut response)?;
        if !response.ok || response.navigation.is_some() {
            response.console = console;
            return Ok(response);
        }
        response = self.call(rook_protocol::WorkerCommand::Execute(after_wait))?;
        append_console(&mut console, &mut response)?;
        response.console = console;
        Ok(response)
    }
}

fn append_console(console: &mut Vec<String>, response: &mut Response) -> Result<(), String> {
    console.append(&mut response.console);
    if console.iter().map(|line| line.len() + 1).sum::<usize>() > rook_protocol::MAX_OUTPUT_BYTES {
        return Err("page wait console output limit exceeded".into());
    }
    Ok(())
}
impl Session {
    #[cfg_attr(not(unix), allow(dead_code))]
    pub fn cookies(&self) -> Arc<rook_net::CookieStore> {
        self.scope
            .lock()
            .map(|s| s.cookies.clone())
            .unwrap_or_default()
    }
    pub fn network_log(&self, clear: bool) -> Vec<crate::resources::NetworkLogEntry> {
        let Ok(scope) = self.scope.lock() else {
            return Vec::new();
        };
        let Ok(mut entries) = scope.network_log.lock() else {
            return Vec::new();
        };
        let list: Vec<_> = entries.iter().cloned().collect();
        if clear {
            entries.clear();
        }
        list
    }
    pub fn record_navigation(
        &self,
        method: &str,
        url: &str,
        status: Option<u16>,
        bytes: usize,
        duration_ms: u64,
        error: Option<&str>,
    ) {
        if let Ok(scope) = self.scope.lock() {
            crate::resources::push_network_log(
                &scope.network_log,
                crate::resources::NetworkLogEntry {
                    method: method.to_owned(),
                    url: url.to_owned(),
                    resource_type: "document".into(),
                    status,
                    bytes,
                    duration_ms,
                    blocked: false,
                    error: error.map(|e| e.chars().take(256).collect()),
                },
            );
        }
    }
    pub fn set_request_policy(
        &self,
        block_resource_types: Vec<String>,
        block_url_patterns: Vec<String>,
    ) -> Result<crate::resources::RequestPolicy, String> {
        let policy =
            crate::resources::validate_request_policy(block_resource_types, block_url_patterns)?;
        let scope = self.scope.lock().map_err(|_| "scope poisoned")?;
        let mut slot = scope
            .request_policy
            .lock()
            .map_err(|_| "request policy poisoned")?;
        *slot = policy.clone();
        Ok(policy)
    }
    pub fn load_profile(&self, profile: &crate::profiles::ProfileStore) -> Result<bool, String> {
        let cookies = {
            let scope = self.scope.lock().map_err(|_| "scope poisoned")?;
            scope.cookies.clone()
        };
        let mut vault = self.storage.lock().map_err(|_| "storage poisoned")?;
        profile.load_into(&cookies, &mut vault)
    }
    pub fn save_profile(&self, profile: &crate::profiles::ProfileStore) -> Result<(), String> {
        let cookies = {
            let scope = self.scope.lock().map_err(|_| "scope poisoned")?;
            scope.cookies.clone()
        };
        let vault = self.storage.lock().map_err(|_| "storage poisoned")?;
        profile.save_from(&cookies, &vault)
    }
    pub fn settle(&mut self, response: Response) -> Result<Response, String> {
        self.settle_with_prefetch(response, None)
    }
    pub(crate) fn settle_with_prefetch(
        &mut self,
        mut response: Response,
        mut frames: Option<crate::frame_prefetch::ParserLoad<'_>>,
    ) -> Result<Response, String> {
        let started = Instant::now();
        let mut count = 0usize;
        let mut console = Vec::new();
        let mut console_bytes = 0usize;
        loop {
            for line in std::mem::take(&mut response.console) {
                console_bytes = console_bytes.saturating_add(line.len() + 1);
                if console_bytes > rook_protocol::MAX_OUTPUT_BYTES {
                    return Err("load console output limit exceeded".into());
                }
                console.push(line);
            }
            if started.elapsed() >= Duration::from_secs(12) {
                let _ = self.call(rook_protocol::WorkerCommand::Reset);
                return Err("document script loading deadline exceeded".into());
            }
            if response.ok
                && response.navigation.is_none()
                && let Some(prefetches) = response.frame_prefetches.take()
                && let Some(frames) = &mut frames
            {
                frames.observe(self, prefetches, !response.document_complete)?;
            }
            let Some(resource) = response.resource_request.take() else {
                if !response.ok
                    || response.navigation.is_some()
                    || response.document_complete
                    || response.frame_load_pending
                {
                    response.console = console;
                    return Ok(response);
                }
                let wait = rook_protocol::WorkerCommand::Wait {
                    selector: None,
                    text: None,
                    text_gone: None,
                    network_idle: false,
                    await_promise: false,
                    document_complete: true,
                    timeout_ms: 2000,
                    capture_snapshot: self.capture_snapshot,
                };
                response = match &mut frames {
                    Some(frames) => frames.wait_for_load(self, wait),
                    None => self.call(wait),
                }?;
                continue;
            };
            if !response.ok {
                return Err("failed worker response requested a resource".into());
            }
            count += 1;
            if count > rook_protocol::MAX_SCRIPT_RESOURCES {
                return Err("broker script resource count limit exceeded".into());
            }
            let task = self.resource_task(
                resource,
                Duration::from_secs(12).saturating_sub(started.elapsed()),
            );
            let reply = match &mut frames {
                Some(frames) => frames.wait_for_script(self, task)?,
                None => task()?,
            };
            response = self.call(rook_protocol::WorkerCommand::Resume {
                generation: 0,
                reply,
            })?;
        }
    }
}

#[cfg(test)]
mod prepared_page_tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn bootstrap_reads_split_ready_and_preserves_the_next_frame() {
        use rustix::fs::fcntl_getfl;

        let (mut reader, mut writer) = std::io::pipe().unwrap();
        let flags = fcntl_getfl(&reader).unwrap();
        let (first, rest) = rook_protocol::WORKER_BOOTSTRAP_READY.split_at(5);
        writer.write_all(first).unwrap();
        let write = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            writer.write_all(&[rest, b"{}\n"].concat()).unwrap();
        });
        read_bootstrap_ready(&mut reader, Duration::from_secs(1)).unwrap();
        assert_eq!(fcntl_getfl(&reader).unwrap(), flags);
        let frame = rook_protocol::read_frame(&mut BufReader::new(reader), 64).unwrap();
        assert_eq!(frame.as_deref(), Some(b"{}\n".as_slice()));
        write.join().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn bootstrap_rejects_invalid_frame_or_truncated_eof() {
        for bytes in [b"bad ready frame\n".as_slice(), b"rook-".as_slice()] {
            let (mut reader, mut writer) = std::io::pipe().unwrap();
            writer.write_all(bytes).unwrap();
            drop(writer);
            assert_eq!(
                read_bootstrap_ready(&mut reader, Duration::from_secs(1)),
                Err("invalid worker bootstrap frame".into()),
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn bootstrap_deadline_still_applies_after_a_partial_read() {
        let (mut reader, mut writer) = std::io::pipe().unwrap();
        writer.write_all(b"rook-").unwrap();
        let wait = Duration::from_millis(20);
        let start = Instant::now();
        assert_eq!(
            read_bootstrap_ready(&mut reader, wait),
            Err("worker bootstrap deadline exceeded".into()),
        );
        assert!(start.elapsed() >= wait);
    }

    #[test]
    fn document_fetch_overlaps_guarded_launch_before_session_is_returned() {
        let (fetched, wait) = std::sync::mpsc::sync_channel(1);
        let (worker, document) = launch_and_fetch(
            move |ready, done| {
                assert!(!done.load(Ordering::Acquire));
                ready.send(()).unwrap();
                wait.recv_timeout(Duration::from_secs(1))
                    .map_err(|_| "fetch did not overlap launch")?;
                Ok("sealed worker")
            },
            || {
                fetched.send(()).unwrap();
                Ok("document")
            },
        )
        .unwrap();
        assert_eq!((worker, document), ("sealed worker", "document"));
    }
    #[test]
    fn failed_guarded_launch_does_not_start_fetch() {
        let result = launch_and_fetch::<(), ()>(
            |_, _| Err("owned launch failure".into()),
            || panic!("fetch before guard exists"),
        );
        assert_eq!(result.unwrap_err(), "owned launch failure");
    }
    #[test]
    fn failed_fetch_joins_and_releases_prepared_worker() {
        struct Owned(Arc<AtomicBool>);
        impl Drop for Owned {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Release);
            }
        }
        let dropped = Arc::new(AtomicBool::new(false));
        let marker = dropped.clone();
        let result = launch_and_fetch::<Owned, ()>(
            move |ready, _| {
                ready.send(()).unwrap();
                Ok(Owned(marker))
            },
            || Err("owned fetch failure".into()),
        );
        assert!(matches!(result,Err(e) if e=="owned fetch failure"));
        assert!(dropped.load(Ordering::Acquire));
    }
}
