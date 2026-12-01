//! Write atomicity under concurrency (§audit area 7): several `update --yes` processes writing
//! the same `supdoc.lock` at once all finish, and the file they leave behind parses and checks
//! clean — no interleaved or half-written lockfile.

use std::process::Command;

use crate::support::Project;

/// Four concurrent `update --yes` processes rewriting a stale lockfile leave a valid one.
#[test]
fn concurrent_updates_leave_a_valid_lockfile() {
    let project = Project::fixture("basic");
    project.record();
    // Change a documented target so every concurrent run has something to rewrite.
    project.replace("src/lib.rs", "x + A", "x + A + 0");

    let mut children = Vec::new();
    for _ in 0..4 {
        let child = Command::new(env!("CARGO_BIN_EXE_supdoc"))
            .args(["update", "--yes"])
            .current_dir(project.path("."))
            .spawn()
            .expect("the concurrent update should start");
        children.push(child);
    }
    for mut child in children {
        let status = child.wait().expect("the update should be waitable");
        assert!(
            status.success(),
            "every concurrent update should finish cleanly: {status}"
        );
    }

    // The lockfile the races left behind parses as a lockfile and checks clean.
    let _ = project.supdoc(&["check"]).assert_exit(0);
    assert!(
        project
            .locked_links("supdoc.lock")
            .contains("src/lib.rs#add"),
        "the rewritten lockfile should hold the recorded link:\n{}",
        project.read("supdoc.lock")
    );
}

/// A `fix --yes` and a concurrent `update --yes` both finish, and the checkout they leave
/// behind checks clean.
#[test]
fn concurrent_fix_and_update_leave_a_consistent_checkout() {
    let project = Project::fixture("basic");
    project.record();
    project.replace("src/lib.rs", "x + A", "x + A + 0");

    let mut children = Vec::new();
    for args in [["update", "--yes"], ["fix", "--yes"]] {
        let child = Command::new(env!("CARGO_BIN_EXE_supdoc"))
            .args(args)
            .current_dir(project.path("."))
            .spawn()
            .expect("the concurrent writer should start");
        children.push(child);
    }
    for mut child in children {
        let status = child.wait().expect("the writer should be waitable");
        assert!(
            status.success(),
            "every concurrent writer should finish cleanly: {status}"
        );
    }

    let check = project.supdoc(&["check"]);
    let _ = check.assert_exit(0);
}
