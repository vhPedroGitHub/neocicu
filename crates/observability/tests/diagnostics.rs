use std::process::Command;
use tracing::Level;
use tracing_subscriber::filter::LevelFilter;

#[test]
fn diagnostic_child() {
    let Ok(mode) = std::env::var("NEOCICU_TEST_DIAGNOSTICS") else {
        return;
    };
    neocicu_observability::install_panic_hook("test");
    if mode == "panic" {
        panic!("private payload /secret/path");
    }
    let level = match mode.as_str() {
        "off" => LevelFilter::OFF,
        "debug" => LevelFilter::DEBUG,
        "trace" => LevelFilter::TRACE,
        _ => unreachable!(),
    };
    neocicu_observability::init_logging(level).unwrap();
    tracing::error!(target: "external.library", "private external /secret/path");
    for (level, event) in [
        (Level::ERROR, "test.error"),
        (Level::WARN, "test.warn"),
        (Level::INFO, "test.info"),
        (Level::DEBUG, "test.debug"),
        (Level::TRACE, "test.trace"),
    ] {
        neocicu_observability::lifecycle(level, event, "fixed message");
    }
}

#[test]
fn filters_levels_external_events_and_panic_details() {
    let exe = std::env::current_exe().unwrap();
    for (mode, count) in [("off", 0), ("debug", 4), ("trace", 5)] {
        let output = Command::new(&exe)
            .args(["--exact", "diagnostic_child", "--nocapture"])
            .env("NEOCICU_TEST_DIAGNOSTICS", mode)
            .output()
            .unwrap();
        assert!(output.status.success());
        let stderr = String::from_utf8(output.stderr).unwrap();
        for (index, event) in ["error", "warn", "info", "debug", "trace"]
            .iter()
            .enumerate()
        {
            assert_eq!(stderr.contains(&format!("test.{event}")), index < count);
        }
        assert!(!stderr.contains("private external"));
        assert!(!stderr.contains("/secret/path"));
        assert!(!String::from_utf8(output.stdout)
            .unwrap()
            .contains("test.error"));
    }
    let output = Command::new(exe)
        .args(["--exact", "diagnostic_child", "--nocapture"])
        .env("NEOCICU_TEST_DIAGNOSTICS", "panic")
        .env("RUST_BACKTRACE", "1")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(combined.contains("unexpected internal failure"));
    for secret in [
        "private payload",
        "/secret/path",
        "diagnostics.rs:",
        "stack backtrace",
    ] {
        assert!(!combined.contains(secret));
    }
}
