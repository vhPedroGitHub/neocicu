use std::process::Command;

#[test]
fn mcp_diagnostics_stay_on_stderr_and_do_not_echo_input() {
    for (args, debug, trace) in [
        (vec![], false, false),
        (vec!["--verbose"], true, false),
        (vec!["--verbose", "--verbose"], true, true),
        (vec!["--", "--verbose"], false, false),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_neocicu-mcp"))
            .args(args)
            .arg("/private/path/secret-payload")
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(stderr.contains("mcp.start"), debug);
        assert_eq!(stderr.contains("mcp.scaffold"), debug);
        assert_eq!(stderr.contains("mcp.ready"), trace);
        assert!(!stderr.contains("secret-payload"));
        assert!(!stderr.contains("/private/path"));
    }
}
