#![cfg(feature = "startup-profile")]

use std::process::Command;

#[test]
fn profile_keeps_the_allocation_probe_silent_and_other_workers_observable() {
    let worker = env!("CARGO_BIN_EXE_rook-worker");
    let probe = Command::new(worker)
        .arg("--probe-resource-rust-heap")
        .output()
        .unwrap();
    assert!(probe.status.success(), "{probe:?}");
    assert_eq!(
        probe.stdout,
        format!("{}\n", rook_protocol::WORKER_RUST_HEAP_BYTES).as_bytes()
    );
    assert!(probe.stderr.is_empty(), "{probe:?}");

    // A fresh worker with empty input must still emit the startup record
    // and report the invalid request on its ordinary response channel.
    let ordinary = Command::new(worker).output().unwrap();
    let response: serde_json::Value = serde_json::from_slice(&ordinary.stdout).unwrap();
    assert_eq!(response["ok"], false);
    assert!(
        response["error"]
            .as_str()
            .unwrap()
            .contains("invalid request")
    );
    let marks = String::from_utf8(ordinary.stderr).unwrap();
    assert!(marks.lines().any(|row| {
        serde_json::from_str::<serde_json::Value>(row)
            .is_ok_and(|record| record["label"] == "worker.enter")
    }));
}
