use std::process::Command;

#[test]
fn every_command_rejects_missing_xq() {
    for command in ["validate", "solve", "forced-line"] {
        let output = Command::new(env!("CARGO_BIN_EXE_tsumego_cli"))
            .args([
                command,
                "--sgf",
                concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../fixtures/sgf/cases/missing_xq/problem.sgf"
                ),
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{command}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("Missing XQ"),
            "{command}"
        );
        assert!(output.stdout.is_empty());
    }
}
