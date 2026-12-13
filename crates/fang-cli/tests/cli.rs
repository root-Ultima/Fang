//! CLI integration tests exercising `fang` end-to-end against the wire-accurate virtual desk.

use std::process::Command;

fn fang_bin() -> &'static str {
    env!("CARGO_BIN_EXE_fang")
}

#[test]
fn version_outputs_fang_banner() {
    let out = Command::new(fang_bin())
        .args(["version"])
        .output()
        .expect("run fang version");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("fang "), "stdout was: {stdout}");
}

#[test]
fn virtual_list_and_profile_apply_succeed_with_json() {
    let out = Command::new(fang_bin())
        .args(["--virtual", "--json", "list"])
        .output()
        .expect("run fang --virtual --json list");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let devices: serde_json::Value =
        serde_json::from_slice(&out.stdout).expect("valid JSON device list");
    assert_eq!(devices.as_array().map(Vec::len), Some(4));

    let apply = Command::new(fang_bin())
        .args(["--virtual", "--json", "profile", "apply", "esports-8k"])
        .output()
        .expect("run profile apply");
    assert!(
        apply.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&apply.stderr)
    );
    let report: serde_json::Value =
        serde_json::from_slice(&apply.stdout).expect("valid JSON apply report");
    assert_eq!(report["profile"], "esports-8k");
    assert_eq!(report["devices"].as_array().map(Vec::len), Some(4));
}

#[test]
fn catalog_and_udev_commands_work() {
    let cat = Command::new(fang_bin())
        .args(["--json", "catalog", "viper"])
        .output()
        .expect("run catalog search");
    assert!(cat.status.success());
    let items: serde_json::Value = serde_json::from_slice(&cat.stdout).expect("json catalog");
    assert!(items.as_array().map_or(0, Vec::len) >= 8);

    let udev = Command::new(fang_bin())
        .args(["udev"])
        .output()
        .expect("run udev generator");
    assert!(udev.status.success());
    let rules = String::from_utf8_lossy(&udev.stdout);
    assert!(rules.contains("ATTRS{idVendor}==\"1532\""));
}
