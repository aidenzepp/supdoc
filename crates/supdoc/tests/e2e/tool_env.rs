//! What a spawned tool's environment and custom command can and cannot reach (§audit area 2): a
//! custom command runs only in a trusted checkout, and its environment is the [`ToolEnv`]
//! allowlist — a canary variable set on supdoc's own process never reaches it.

use std::fs;
use std::path::Path;

use crate::support::Project;

/// The canary set on supdoc's own process: no spawned tool may ever see it.
const CANARY: &str = "audit-env-canary-hunter2";

/// A recorded `basic` project whose Python blocks are formatted by a `dump-env.sh` inside the
/// root, which dumps its whole environment to `env-dump.txt` in the root and leaves the block
/// unchanged on stdout.
fn dump_env_project() -> Project {
    let project = Project::fixture("basic");
    project.record();
    project.write(
        "supdoc.config.toml",
        "[features.code-blocks]\n[features.code-blocks.python]\n\
         formatter = { command = [\"./dump-env.sh\"] }\n\
         [features.code-blocks.python.ruff]\nlint = \"off\"\n",
    );
    project.write("docs/blocks.md", "# Blocks\n\n```py\nx = 1\n```\n");
    project.write("dump-env.sh", "#!/bin/sh\nprintenv > env-dump.txt\ncat\n");
    let script = project.path("dump-env.sh");
    set_executable(&script);
    project
}

/// Marks `path` executable, as the shebang needs.
fn set_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    let mut permissions = fs::metadata(path)
        .expect("the script should exist")
        .permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions).expect("the script should be made executable");
}

#[test]
fn a_custom_command_never_sees_a_stray_variable() {
    let project = dump_env_project();

    let run = project.supdoc_in_with(
        ".",
        &["check"],
        &[
            ("SUPDOC_TRUST", Path::new("1")),
            ("AUDIT_CANARY", Path::new(CANARY)),
            ("PATH", Path::new("/usr/bin:/bin")),
        ],
    );

    let _ = run.assert_exit(0);
    let dump = project.read("env-dump.txt");
    assert!(
        !dump.contains(CANARY),
        "the canary variable reached the custom command's environment:\n{dump}"
    );
    assert!(
        dump.contains("PATH="),
        "the dump should hold the run's environment:\n{dump}"
    );
}

#[test]
fn a_custom_command_is_held_until_trust_and_leaves_no_dump_without_it() {
    let project = dump_env_project();

    // Untrusted: the custom command never runs, so it never writes its dump.
    for trust in [
        ("SUPDOC_TRUST", Path::new("0")),
        ("SUPDOC_TRUST", Path::new("")),
    ] {
        let run = project.supdoc_in_with(".", &["check"], &[trust]);

        // A held block is a warning, not a failure: check exits 0 with `code-block-not-trusted`.
        let _ = run.assert_exit(0);
        assert!(
            run.stdout.contains("code-block-not-trusted"),
            "`SUPDOC_TRUST={}` should hold the command with a warning:\n{}",
            trust.1.display(),
            run.stdout
        );
        assert!(
            !project.path("env-dump.txt").exists(),
            "`SUPDOC_TRUST={}` ran the custom command",
            trust.1.display()
        );
    }
}
