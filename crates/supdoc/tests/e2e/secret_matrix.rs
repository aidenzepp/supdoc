//! The hostile-value matrix extended to every command and every output format (§audit area 6): a
//! project whose outside files hold a secret, with a hostile lockfile whose source climbs out of
//! the root, run through every command in each of the four output formats — text, JSON, JSONL and
//! GitHub annotations. No run may show any part of the secret on either stream.

use std::fs;

use crate::support::{Project, Run};

/// The two parts of the secret the outside files hold. Both must appear in no run's output.
const SECRET_PARTS: [&str; 2] = ["audit-s3cr3t-hunter2", "audit-token-9f2c"];

/// The `monorepo` fixture with the secret planted outside `services/web`'s root (in the monorepo
/// root's `settings.py` and `.env`) and a hostile lockfile inside it whose source climbs out of the
/// root to the secret file.
fn hostile_project() -> Project {
    let project = Project::fixture("monorepo");
    // The fixture's own config extends the monorepo's, whose namespaces sit outside this root;
    // a plain config keeps every command past config load and into the hostile lockfile.
    fs::write(
        project.path("services/web/supdoc.config.toml"),
        "include = [\"docs\"]\n",
    )
    .expect("the config should be writable");
    fs::write(
        project.path("settings.py"),
        format!("PASSWORD = \"{}\"\n", SECRET_PARTS[0]),
    )
    .expect("the outside settings.py should be writable");
    fs::write(
        project.path(".env"),
        format!("DATABASE_URL=\"{}\"\n", SECRET_PARTS[1]),
    )
    .expect("the outside .env should be writable");
    fs::write(
        project.path("services/web/supdoc.lock"),
        // A `[[link]]` whose source climbs out of the root: a parse refusal that names the path,
        // which is where an outside file's text could leak if the parser echoed it.
        "# supdoc lockfile\nversion = 1\n\n[[link]]\nsource = \"../../settings.py\"\n\
             target = \"src/lib.rs\"\n\
             hash = \"9f2c8e4b9f2c8e4b9f2c8e4b9f2c8e4b9f2c8e4b9f2c8e4b9f2c8e4b9f2c8e4b\"\n",
    )
    .expect("the hostile lockfile should be writable");
    project
}

/// Fails if either stream of `run` shows any part of the outside secret.
fn assert_no_secret(run: &Run) {
    for leak in SECRET_PARTS {
        assert!(
            !run.stdout.contains(leak) && !run.stderr.contains(leak),
            "`supdoc {}` showed `{leak}`\nstdout:\n{}\nstderr:\n{}",
            run.args,
            run.stdout,
            run.stderr
        );
    }
}

/// Every command supdoc has, run from `services/web` against the hostile lockfile, without the
/// command's own arguments. Commands that write preview (`update`, `fix`, `skill install` have no
/// `--yes` here), so the fixture stays stable across the whole matrix.
const COMMANDS: [&[&str]; 12] = [
    &["check"],
    &["list"],
    &["resolve", "src/lib.rs#add"],
    &["update"],
    &["fix"],
    &["config", "show"],
    &["namespace", "list"],
    &["schema", "check"],
    &["trust"],
    &["skill", "install"],
    &["completions", "bash"],
    &["upgrade"],
];

/// The four output formats, as the flags that choose them: the text default, the `--json` and
/// `--jsonl` shorthands, and GitHub annotations.
const FORMATS: [&[&str]; 4] = [&[], &["--json"], &["--jsonl"], &["--output", "github"]];

#[test]
fn no_command_in_any_output_format_shows_an_outside_secret() {
    let project = hostile_project();
    for command in COMMANDS {
        for format in FORMATS {
            let mut args = command.to_vec();
            args.extend_from_slice(format);
            let run = project.supdoc_in("services/web", &args);
            assert_no_secret(&run);
        }
    }
}

#[test]
fn init_in_a_hostile_directory_shows_no_outside_secret() {
    let project = hostile_project();
    fs::create_dir(project.path("services/web/nested"))
        .expect("the nested directory should be creatable");

    for format in FORMATS {
        let mut args = vec!["init"];
        args.extend_from_slice(format);
        let run = project.supdoc_in("services/web/nested", &args);
        assert_no_secret(&run);
    }
}

#[test]
fn errors_from_the_hostile_lockfile_name_the_path_not_its_text() {
    let project = hostile_project();

    for format in FORMATS {
        let mut args = vec!["check"];
        args.extend_from_slice(format);
        let run = project.supdoc_in("services/web", &args);

        let _ = run.assert_exit(78);
        assert!(
            run.stderr.contains("lock-parse") && run.stderr.contains("settings.py"),
            "`supdoc {}` should refuse the lockfile naming its path:\n{}",
            run.args,
            run.stderr
        );
        assert_no_secret(&run);
    }
}
