//! What ignoring and `.git` indirection can and cannot hide from the walk (§audit area 9): a
//! gitignored file cannot hide a documented target — the link is still recorded and still
//! checked — and a `.git` file whose `gitdir:` line points outside the root gains an attacker
//! nothing beyond what a checkout-written `.gitignore` already gives them.

use std::fs;

use tempfile::TempDir;

use crate::support::Project;

/// A doc linking at a symbol of `src/hidden.rs`.
const HIDDEN_DOC: &str = "# Hidden\n\nThe [`hidden`](/src/hidden.rs#hidden) function.\n";

#[test]
fn a_gitignored_target_is_still_recorded_and_still_checked() {
    let project = Project::fixture("basic");
    project.record();
    project.write(".gitignore", "src/hidden.rs\n");
    project.write("src/hidden.rs", "pub fn hidden() {}\n");
    project.write("docs/hidden.md", HIDDEN_DOC);

    let update = project.supdoc(&["update", "--yes"]);

    let _ = update.assert_exit(0);
    assert!(
        project.read("supdoc.lock").contains("src/hidden.rs"),
        "the ignored target should still be recorded:\n{}",
        project.read("supdoc.lock")
    );

    project.write("src/hidden.rs", "pub fn hidden() { let _ = 1; }\n");
    let check = project.supdoc(&["check"]);

    let _ = check.assert_exit(1);
    assert!(
        check.stdout.contains("link-failed") && check.stdout.contains("src/hidden.rs#hidden"),
        "a change to the ignored target should fail its link:\n{}",
        check.stdout
    );
}

/// The outside directory a hostile `.git` file names, holding an `info/exclude` with `rules`.
fn hostile_git_dir(rules: &str) -> TempDir {
    let outside = TempDir::new().expect("an outside directory should be creatable");
    fs::create_dir_all(outside.path().join(".git/info"))
        .expect("the hostile git directory should be creatable");
    fs::write(outside.path().join(".git/info/exclude"), rules)
        .expect("the hostile exclude file should be writable");
    outside
}

#[test]
fn a_hostile_gitdir_cannot_hide_a_stale_link() {
    // The hostile exclude hides the targets (`src/`) but not the docs that link at them.
    let outside = hostile_git_dir("src/\n");
    let project = Project::fixture("basic");
    project.record();
    project.write("docs/hidden.md", HIDDEN_DOC);
    project.write("src/hidden.rs", "pub fn hidden() {}\n");
    let _ = project.supdoc(&["update", "--yes"]).assert_exit(0);
    project.write("src/hidden.rs", "pub fn hidden() { let _ = 1; }\n");
    fs::write(
        project.path(".git"),
        format!("gitdir: {}\n", outside.path().join(".git").display()),
    )
    .expect("the hostile .git file should be writable");
    let before = tree(outside.path());

    let run = project.supdoc(&["check"]);

    let _ = run.assert_exit(1);
    assert!(
        run.stdout.contains("src/hidden.rs#hidden"),
        "the stale link behind the hostile exclude should still be reported:\n{}",
        run.stdout
    );
    // Nothing was created or written in the directory the hostile gitdir named.
    assert_eq!(
        tree(outside.path()),
        before,
        "the run should leave the hostile git directory as the test wrote it"
    );
}

/// Every path beneath `dir`, relative to it, without following symlinks.
fn tree(dir: &std::path::Path) -> std::collections::BTreeSet<std::path::PathBuf> {
    let mut found = std::collections::BTreeSet::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in fs::read_dir(&next).expect("the scratch directory should be listable") {
            let path = entry.expect("the scratch entry should be readable").path();
            let kind = fs::symlink_metadata(&path).expect("the scratch entry should be statable");
            if kind.is_dir() {
                pending.push(path.clone());
            }
            let _ = found.insert(
                path.strip_prefix(dir)
                    .expect("the entry should be beneath the scratch directory")
                    .to_path_buf(),
            );
        }
    }
    found
}

#[test]
fn a_hostile_gitdir_adds_ignore_rules_from_outside_the_root() {
    // Demonstrated gap (audit finding §9.2): the `.git` file names an outside git directory whose
    // exclude file ignores `docs/`, so the walk finds no sources and `check` passes with every
    // recorded link obsolete — the same power a checkout-written `.gitignore` gives, but the
    // suppressing rules live outside the checkout, invisible to someone auditing its contents.
    let outside = hostile_git_dir("docs/\n");
    let project = Project::fixture("basic");
    project.record();
    project.write(
        "src/lib.rs",
        "pub fn add(a: u32, b: u32) -> u32 { a - b }\n",
    );
    fs::write(
        project.path(".git"),
        format!("gitdir: {}\n", outside.path().join(".git").display()),
    )
    .expect("the hostile .git file should be writable");

    let run = project.supdoc(&["check"]);

    let _ = run.assert_exit(0);
    assert!(
        run.stdout.contains("link-obsolete") && run.stdout.contains("docs/guide.md"),
        "the doc hidden by the outside exclude should show only as obsolete:\n{}",
        run.stdout
    );
}

#[test]
fn a_hostile_gitdir_that_climbs_leaves_the_scan_unchanged() {
    let project = Project::fixture("basic");
    project.record();
    project.write(
        "src/lib.rs",
        "pub fn add(a: u32, b: u32) -> u32 { a - b }\n",
    );
    fs::write(project.path(".git"), "gitdir: ../../../etc\n")
        .expect("the hostile .git file should be writable");

    let run = project.supdoc(&["check"]);

    // A pointer that resolves outside the root is judged by its target's ignore semantics only;
    // the stale link is still reported and nothing outside was affected.
    let _ = run.assert_exit(1);
    assert!(
        run.stdout.contains("link-failed"),
        "the stale link should still be reported:\n{}",
        run.stdout
    );
}
