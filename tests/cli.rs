use std::process::Command;

#[test]
fn version_reports_the_embedded_release_version() {
    let version = option_env!("OAK_RELEASE_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
    let result = Command::new(env!("CARGO_BIN_EXE_oak"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&result.stdout).trim_end(),
        format!("oak {version}")
    );
}
