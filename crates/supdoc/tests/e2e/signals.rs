//! Termination handling (§audit area 10): a SIGTERM to supdoc kills the running tool's process
//! group — no orphaned tool outlives the run. Unix only; the suite already is (`main.rs`).

use std::process::Command;

use crate::support::Project;

/// The command line `pgrep` looks for: the sleeping tool the run spawns.
const SLEEPER: &str = "sleep 97";

/// A recorded `basic` project whose Python blocks are formatted by a `slow.sh` inside the root
/// that sleeps far longer than the test, so the tool is running when the signal arrives.
fn slow_project() -> Project {
    let project = Project::fixture("basic");
    project.record();
    project.write(
        "supdoc.config.toml",
        "[features.code-blocks]\n[features.code-blocks.python]\n\
         formatter = { command = [\"./slow.sh\"] }\n\
         [features.code-blocks.python.ruff]\nlint = \"off\"\n",
    );
    project.write("docs/blocks.md", "# Blocks\n\n```py\nx = 1\n```\n");
    project.write("slow.sh", "#!/bin/sh\nexec sleep 97\n");
    let script = project.path("slow.sh");
    let mut permissions = std::fs::metadata(&script)
        .expect("the script should exist")
        .permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        permissions.set_mode(0o755);
        std::fs::set_permissions(&script, permissions)
            .expect("the script should be made executable");
    }
    project
}

/// Whether a process whose command line holds [`SLEEPER`] is running.
fn sleeper_running() -> bool {
    Command::new("pgrep")
        .args(["-f", SLEEPER])
        .output()
        .is_ok_and(|output| !output.stdout.is_empty())
}

/// Polls until `predicate` holds or `tries` 100 ms waits pass, then reports the last state.
fn eventually(tries: usize, predicate: impl Fn() -> bool) -> bool {
    for _ in 0..tries {
        if predicate() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    predicate()
}

#[test]
fn sigterm_kills_the_running_tool() {
    let project = slow_project();

    let mut child = Command::new(env!("CARGO_BIN_EXE_supdoc"))
        .args(["check"])
        .current_dir(project.path("."))
        .env("SUPDOC_TRUST", "1")
        .spawn()
        .expect("the run should start");

    assert!(
        eventually(100, sleeper_running),
        "the tool should be running before the signal"
    );
    // SIGTERM to supdoc alone: the handler must kill the tool's own process group.
    send_sigterm(child.id());
    let status = child.wait().expect("the run should be waitable");
    assert!(
        status.code().is_none() || status.code() == Some(143),
        "supdoc should end by the signal: {status}"
    );

    assert!(
        eventually(50, || !sleeper_running()),
        "the tool should be dead soon after the signal, not orphaned"
    );
}

/// Sends SIGTERM to the process `pid` through the `kill` utility, so the test needs no libc
/// binding of its own.
fn send_sigterm(pid: u32) {
    let sent = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .expect("the kill utility should start");
    assert!(sent.success(), "the signal should be sent to {pid}");
}
