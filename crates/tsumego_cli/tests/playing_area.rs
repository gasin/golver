use std::process::Command;

#[test]
fn every_command_rejects_missing_xq() {
    for command in ["validate", "solve", "forced-line", "collect-proof-costs"] {
        let mut cli = Command::new(env!("CARGO_BIN_EXE_tsumego_cli"));
        cli.arg(command);
        if command == "collect-proof-costs" {
            cli.args(["--budget", "4096", "--output", "unused.pairs"]);
        }
        let output = cli
            .args([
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
