use std::process::Command;

#[test]
fn cli_verbosity_is_local_and_does_not_echo_arguments() {
    let binary = env!("CARGO_BIN_EXE_neocicu-cli");
    for (args, expected, unexpected) in [
        (
            vec![],
            vec![],
            vec!["cli.start", "cli.scaffold", "cli.ready"],
        ),
        (
            vec!["--verbose"],
            vec!["cli.start", "cli.scaffold"],
            vec!["cli.ready"],
        ),
        (
            vec!["--verbose", "--verbose"],
            vec!["cli.start", "cli.scaffold", "cli.ready"],
            vec![],
        ),
        (vec!["--", "--verbose"], vec![], vec!["cli.start"]),
    ] {
        let output = Command::new(binary)
            .args(args)
            .arg("/private/path/secret-payload")
            .output()
            .unwrap();
        assert!(output.status.success());
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(!stdout.contains("secret-payload"));
        assert!(!stderr.contains("secret-payload"));
        assert!(!stdout.contains("cli.start"));
        for event in expected {
            assert!(stderr.contains(event), "missing {event}: {stderr}");
        }
        for event in unexpected {
            assert!(!stderr.contains(event), "unexpected {event}: {stderr}");
        }
    }
}

#[test]
fn diagnostic_child() {
    let Ok(mode) = std::env::var("NEOCICU_TEST_DIAGNOSTICS") else {
        return;
    };
    neocicu_cli::install_panic_hook();
    if mode == "panic" {
        panic!("private panic payload /secret/path");
    }
    let level = match mode.as_str() {
        "off" => None,
        "info" => Some(tracing::Level::INFO),
        "debug" => Some(tracing::Level::DEBUG),
        "trace" => Some(tracing::Level::TRACE),
        _ => unreachable!(),
    };
    neocicu_cli::init_logging(level).unwrap();
    tracing::error!(event = "test.error");
    tracing::warn!(event = "test.warn");
    tracing::info!(event = "test.info");
    tracing::debug!(event = "test.debug");
    tracing::trace!(event = "test.trace");
}

#[test]
fn process_filters_all_levels_and_sanitizes_panics() {
    let executable = std::env::current_exe().unwrap();
    for (mode, levels) in [("off", 0), ("info", 3), ("debug", 4), ("trace", 5)] {
        let output = Command::new(&executable)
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
            assert_eq!(stderr.contains(&format!("test.{event}")), index < levels);
        }
    }
    let output = Command::new(executable)
        .args(["--exact", "diagnostic_child", "--nocapture"])
        .env("NEOCICU_TEST_DIAGNOSTICS", "panic")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let combined = format!(
        "{}{}",
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap()
    );
    assert!(combined.contains("unexpected internal failure"));
    assert!(!combined.contains("private panic payload"));
    assert!(!combined.contains("/secret/path"));
    assert!(!combined.contains("observability.rs:"));
}
