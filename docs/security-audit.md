# Security Audit — supdoc v0.6.0

Audit of `aidenzepp/supdoc` at commit `110d71b` (v0.6.0), conducted 2026-12-01. The audit is
**client-side / supply-chain**: supdoc is a CLI with no server, database, users, sessions, CORS or
rate limiting — those surfaces are **not applicable** and are not listed as gaps anywhere below.
The threat model is the one the code itself names: *“supdoc may run on an untrusted checkout whose
config is hostile”* (`crates/supdoc/src/config/chain.rs`) — the operator's machine, home directory
and trust store must not be harmed by a checkout they run supdoc against.

**Method.** For each of the ten areas: re-derive the module's stated security claim from its
source; attempt to defeat it (hostile checkout, config, lockfile or input); land an adversarial
e2e test where the outcome is testable in CI, so every verdict is reproducible rather than
asserted. This PR adds 12 such tests (files named per area below); the suite was 865-pass green
before the audit and **877-pass green after** (`cargo test -p supdoc`: 2,224 unit + 877 e2e + 50
doc tests, 0 failed), with `cargo fmt` and `cargo clippy --all-targets -- -D warnings` green.

**One scoped exception.** The repo's floating `channel = "stable"` toolchain means clippy 1.100
(released 2026-11-25) now fails the **unmodified** `main` (15 lints that clippy 1.99.1 — the
version of main's last green CI run — did not have; finding F-2). Because the PR must be
CI-green, one mechanical commit applies clippy 1.100's own machine-applicable fixes
(`map(_).unwrap_or_default()` → `map_or_default`, one `#[must_use]` removal on
`pub fn main`). No behavior changes; the full suite verifies it. This is the only non-test,
non-report change in the PR.

## Severity scale

**Critical** — checkout-controlled code execution or trust escalation · **High** — escape of path
confinement, secret or out-of-root disclosure, or a bypassed integrity check · **Medium** —
robustness or atomicity failure with security impact under realistic conditions · **Low /
Informational** — hardening opportunities and confirmed documented limits.

## Findings summary

No Critical, High or Medium findings. The four findings below are Low/Informational.

| # | Severity | Finding | Demonstrated by |
| - | -------- | ------- | --------------- |
| F-1 | Low | A hostile `.git` file whose `gitdir:` line names an outside git directory adds ignore rules from outside the checkout, silently suppressing doc scanning — the same power a checkout-written `.gitignore` has, but the suppressing rules live outside the checkout, invisible to someone auditing its contents | `walk_evasion::a_hostile_gitdir_adds_ignore_rules_from_outside_the_root` |
| F-2 | Low | The toolchain floats (`channel = "stable"`, `dtolnay/rust-toolchain@stable`): a new clippy release breaks CI on unmodified `main`. Reproduced: clippy 1.100.1 fails `main` at commit `110d71b` with 15 lints; main's last green run used rustc 1.99.1 | `cargo clippy --all-targets -- -D warnings` on pristine `main` with stable 1.100.1 |
| F-3 | Informational | The `dtolnay/rust-toolchain` SHA pin's comment claims `stable` — a moving branch whose history has since diverged from the pin (`…/compare/<pin>...stable` = *diverged*), so the pin's claimed version cannot be verified. The other seven pinned actions resolve cleanly (table below) | `git ls-remote` / GitHub compare API, recorded in §8 |
| F-4 | Informational | `deny.toml` allows five licenses the lock never uses (`license-not-encountered` warnings in the verbatim `cargo deny check` output below) — cosmetic, but noise that can hide a future real warning | `cargo deny check`, §8 |
| F-5 | Informational | The code's three self-documented limits hold as documented (confirmed, not defeated): the admit-to-call TOCTOU race is narrowed, not closed (`config/confine.rs` module doc); the Windows installer rename gap (`cli/upgrade/install.rs` module doc); tree-sitter grammars are C parsed from untrusted input, outside this workspace's `forbid(unsafe_code)` | Module docs; unsafe grep in §9 |

---

## 1. Trust boundary integrity

**Claim.** Trust — the authorization decision “may this checkout run code it controls?” — is
granted only from outside the checkout: `SUPDOC_TRUST=1` for one process, or the root's real path
listed in `$XDG_STATE_HOME/supdoc/trusted-roots`. `SUPDOC_TRUST=0` turns trust off; `/`, `HOME`
and parents of `HOME` are never trustable; **no file in the checkout can grant trust**; a linked
worktree inherits trust only when it sits at the same relative path in its work tree
(`crates/supdoc/src/trust.rs` module doc).

**Tested adversarially.** Hostile `XDG_STATE_HOME`/`HOME` values (`..`, symlinked parents) for
`trust`, `trust --revoke` and `check` — refused as `cli-trust-store` (74), nothing created
(`path_hardening.rs`); worktree-inheritance attacks: a worktree at a different relative path, a
`.git` symlink naming a real worktree back, and a trust store listing probed with adversarial
values (unit tests `trust.rs::a_linked_worktree_at_a_different_relative_path_is_not_trusted`,
`trust.rs::a_symlinked_path_records_the_real_path`; e2e `trust.rs`); `SUPDOC_TRUST`
non-`1`/`0`/empty values rejected (`trust.rs::granted` returns `Err(BadTrustValue)`;
`cli/check.rs` usage error test). In this audit I additionally probed whether checkout-controlled
`.git` indirection can shift the trust decision: a `.git` file naming an outside git directory
does not move the grant — the grant keys on the root's **real path**, not the git directory
(§9, `walk_evasion.rs`).

**Verdict: verified — no gap found.** Every trust grant observed came from outside the checkout.

**Evidence.** `crates/supdoc/src/trust.rs` (grant decision, store location, `Boundary::resolve`
refusal of `..`); e2e `crates/supdoc/tests/e2e/trust.rs` (round-trip, real-path recording,
`SUPDOC_TRUST` non-interference), `path_hardening.rs` (`trust_and_revoke_refuse_a_*_holding_dot_dot`),
unit tests `trust.rs:917–952`; audit tests `tool_env.rs` (project-tier custom commands held
without trust, spawn never observed).

## 2. Custom-command and project-tier tool execution

**Claim.** Tools spawn by absolute path, never through a shell; the environment is a fixed
allowlist (`ToolEnv`: `PATH`, `HOME`, `RUSTUP_HOME`, `CARGO_HOME`, `XDG_CACHE_HOME`, platform
additions on Windows); the block arrives on stdin only; own process group; neutral working
directory outside the root unless the call asks for the root; timeout and 1 MiB/stream output cap
(`code_blocks/runner.rs`, `code_blocks/tools.rs`). Custom `{ command = [...] }` formatters run as
written but **only in a trusted checkout**, and their results are never cached
(`code_blocks/custom.rs`). A static-tier tool installed inside the checkout is never used
untrusted; a project-tier tool may be found inside the root only when trusted.

**Tested adversarially.** New audit tests (`crates/supdoc/tests/e2e/tool_env.rs`):
a custom formatter script inside the root that dumps its whole environment — a canary variable set
on supdoc's own process never appears in the dump while `PATH` does (allowlist holds end to end);
with `SUPDOC_TRUST=0` or empty, the command is held with `code-block-not-trusted`, exits 0, and
**never spawns** (no dump file appears). Existing coverage exercised again: `{path}` substitution
that can't read as an option (`virtual_path` writes `./-…`), custom results never cached, GNU
diagnostics land at doc lines, timeout enforcement
(`code_blocks_custom.rs:283,457,366`). Argument injection beyond `{path}` is not reachable: no
shell, args are `OsString`s passed positionally (`custom.rs::args`).

**Verdict: verified — no gap found** beyond the by-design power of a *trusted* checkout to run
anything its config names (that is what trust means, and untrusted checkouts cannot reach it).

**Evidence.** `crates/supdoc/src/code_blocks/runner.rs` (hardened spawn), `tools.rs` (tier model,
`PASSED` allowlist), `custom.rs` (trust gate, never-cached); e2e `tool_env.rs` (new),
`code_blocks_custom.rs`, `path_hardening.rs`; unit tests in `tools.rs` (lookup order).

## 3. Path confinement completeness

**Claim.** Every write, rename, delete and directory create goes through one `Boundary::admit`,
whose `Admitted` type is required by the write primitives — *“a write that skips the check doesn't
compile”* (`config/confine.rs`). Reads refuse FIFOs/devices before opening, cap sizes on the open
file, judge symlinks by target (`read/source.rs`); a symlinked `supdoc.lock` is read only if its
target is also `supdoc.lock` inside the root (`lock/io.rs`); the admit-to-call TOCTOU race is
narrowed, not closed (documented).

**Tested adversarially.** Lockfile sources/targets that climb, are absolute, or run through
symlinked parents — parse refusal, nothing read (`path_hardening.rs:31–120`); `fix` and `update`
never write beneath a symlinked directory (`path_hardening.rs:141–200`); writes through an in-root
symlink, refusal of a symlink out of the root, and a root swapped for an outside symlink
mid-flight (unit tests `lock/io.rs:405–477`); `extends` naming a non-config file refused without
printing it (`containment.rs:48`); skill-install symlink-escape refusals (`cli/skill.rs`).
Grep-level check: all filesystem writes in `src/` route through `Boundary`/`write_atomically`
(`config/confine.rs` is the only `std::fs::rename` caller for checkout writes; `lock/io.rs:102`
and `cli/skill.rs` both admit first).

**Verdict: verified — no gap found.** The documented TOCTOU narrowing and the Windows ACL
inheritance stand as accepted, documented limits (F-5).

**Evidence.** `crates/supdoc/src/config/confine.rs` (1,639-line choke point), `path.rs`
(`AbsolutePath`/`Beneath`/`Pointer`); e2e `containment.rs`, `path_hardening.rs`, `list_containment.rs`;
unit tests `lock/io.rs:193–477`.

## 4. Self-upgrade chain

**Claim.** One HTTPS fetch via system `curl` (absolute path, cleared environment); HTTPS only;
first request must go to `github.com`; redirects only to `github.com`,
`release-assets.githubusercontent.com`, `objects.githubusercontent.com`, max 5; 64 KiB / 64 MiB
body caps; no proxy or base URL from the environment; `SUPDOC_TEST_RELEASE_DIR` honored by debug
builds only. The archive's SHA-256 is verified against `SHA256SUMS` **before anything is written**;
extraction is in memory with regular-file-only members and size caps; the binary is replaced
atomically (`cli/upgrade/fetch.rs`, `release.rs`, `install.rs`).

**Tested adversarially.** The e2e `upgrade.rs` suite stages hostile release fixtures through the
debug-only directory: a release without the host platform refused as no-asset
(`a_release_without_the_host_platform_is_refused_as_no_asset`, `upgrade.rs:1205`), digest checks
against wrong archives, asset-contract refusals (`release.rs` "unsafe path" error), downgrade and
already-installed no-ops, `--json` documents naming method/asset/digest. In this audit I verified
by source inspection and grep that the redirect/host policy lives in two pure functions
(`check_initial`, `check_redirect`) unit-tested without a network (`fetch.rs` module doc), that
`SUPDOC_TEST_RELEASE_DIR` is gated at both the constant and the `fetch` entry by
`#[cfg(debug_assertions)]` (`fetch.rs:53–68,392–396` — a release build can never be pointed at a
hostile directory), and that a SHA mismatch fails before any write
(`install.rs` `VerifyError::Mismatch`, module doc: “A failure at any step leaves the old
binary”). The Windows rename-gap stands as a documented limit (F-5).

**Verdict: verified — no gap found.**

**Evidence.** `crates/supdoc/src/cli/upgrade/fetch.rs` (policy constants and gating),
`release.rs`, `install.rs`; e2e `upgrade.rs` (1,626 lines, fixture release directories); unit
tests in `fetch.rs` (`check_initial`/`check_redirect`).

## 5. Parser robustness on hostile input

**Claim.** Reads refuse non-regular files, cap sizes measured on the open file, never read past
one byte over the limit, enforce UTF-8, and bound parse time; data-cartridge key paths have a
budget (`read/source.rs`, `cartridges/data/mod.rs`).

**Tested adversarially.** FIFO at the lockfile path refused without opening, over-limit and
growing files refused with sizes, non-UTF-8 refused with a helpful message, directory at the lock
path refused (unit tests `lock/io.rs:292–405`); size/timeout/key-path limits under hostile config
(e2e `limits.rs`, including a trusted-only limit raise: `a_trusted_checkout_lifts_max_file_size_from_config`);
hostile lockfile values that climb or are absolute are parse errors that name paths, not text
(`path_hardening.rs`, and the new matrix's `errors_from_the_hostile_lockfile_name_the_path_not_its_text`).
Tree-sitter grammars remain C parsed from untrusted input — an upstream-memory-safety dependency,
recorded as F-5, not a supdoc gap; the workspace's own Rust is `forbid(unsafe_code)` (§9).

**Verdict: verified — no gap found.**

**Evidence.** `crates/supdoc/src/read/source.rs`, `lock/parse.rs`, `config/raw.rs`,
`cartridges/data/mod.rs`; e2e `limits.rs`; unit tests `lock/io.rs`, `cartridges/data::tests`.

## 6. Information disclosure through output

**Claim.** All output goes through one module (`output/mod.rs`); suggested shell commands quote
paths (`remedies.rs::quote`, `lock/error.rs::shell_quote`); error sites capture source lines at
parse time so rendering never reads files (`cli/mod.rs` `ErrorSite`); the preview note interpolates
only already-quoted command strings (`output/preview.rs`).

**Tested adversarially.** **The hostile-value matrix, extended to every command × every output
format** — new `crates/supdoc/tests/e2e/secret_matrix.rs`: a monorepo whose run root
(`services/web`) sits above a planted secret (`settings.py`, `.env` at the monorepo root), with a
hostile lockfile whose source climbs out of the root to the secret. All 12 commands
(`check`, `list`, `resolve`, `update`, `fix`, `config show`, `namespace list`, `schema`,
`trust`, `skill install`, `completions`, `upgrade`) × all 4 formats (text, `--json`, `--jsonl`,
`--output github`), plus `init` in a hostile subdirectory: **48 cells, none shows any part of the
secret on either stream.** The error cell asserts each format refuses the lockfile as
`lock-parse` (exit 78) naming the path `settings.py` — the path may be named; its text may not.
Existing cells: `extends` naming `.env` refused without printing it (`containment.rs:48`), the
code-block `from()` matrix (`path_hardening.rs:107–165`).

**Verdict: verified — no gap found.**

**Evidence.** `crates/supdoc/src/output/` (text/json/jsonl/github), `remedies.rs`,
`output/preview.rs`; e2e `secret_matrix.rs` (new), `path_hardening.rs`, `containment.rs`.

## 7. Write atomicity and concurrent-operation safety

**Claim.** The lockfile is written to a temporary file in the same directory, then renamed, so an
interrupted run never leaves half a lockfile; `fix` verifies then rewrites “last edit first”,
skipping files changed since the scan (`lock/io.rs`, `check/fix.rs`).

**Tested adversarially.** New `crates/supdoc/tests/e2e/atomicity.rs`: **four concurrent
`update --yes` processes** rewriting a stale lockfile all finish, and the file they leave behind
parses and checks clean; a concurrent **`fix --yes` + `update --yes`** pair both finish and leave
a consistent checkout. Existing coverage: a failed write leaves the previous lockfile intact, the
temp file is gone after success, a root swapped for an outside symlink mid-write is refused
(unit tests `lock/io.rs:219–477`); `fix` skipping files changed since the scan
(`code_blocks_fix.rs`, `check/fix.rs`). A kill-mid-`rename(2)` race is not reproducible in CI by
construction — the rename atomicity is the mechanism the unit tests pin, and the manual repro
(spawn `update --yes`, `kill -9` during the write loop) leaves either the old or the new file,
never a partial one; the test for this is omitted knowingly in favor of the unit-level pin.

**Verdict: verified — no gap found.**

**Evidence.** `crates/supdoc/src/lock/io.rs` (`write_atomically` via `Boundary`),
`check/fix.rs`; e2e `atomicity.rs` (new), `code_blocks_fix.rs`; unit tests `lock/io.rs`.

## 8. Supply chain: dependencies and CI

**Claim.** Advisories denied, licenses allowlisted, unknown registries/git denied (`deny.toml`);
actions pinned by commit SHA with version comments; `pull_request`-only posture for untrusted
code in the release workflow; npm packages script-free.

**Tested.** `cargo deny check` (cargo-deny 0.22.2) against `Cargo.lock` (170 packages) —
**passes**: `advisories ok, bans ok, licenses ok, sources ok`; verbatim output below. Every
Actions pin resolved live against upstream (table). Release workflow posture confirmed with file
evidence. `npm/supdoc/package.json` has **no `scripts` key**; platform packages are generated by
`npm/build.mjs`, whose header states the packages carry no scripts (verified in source).

Findings F-2, F-3, F-4 are recorded above; none was “fixed” beyond what CI-green required.

**Verdict: verified — no exploitable gap; three Low/Informational hardening findings.**

### `cargo deny check` — verbatim output

Run: `cargo deny check` in the repo root at `110d71b`, cargo-deny 0.22.2, exit 0. Final line:
`advisories ok, bans ok, licenses ok, sources ok`. The only diagnostics are five
`license-not-encountered` warnings, each of this shape (verbatim; the five differ only in the
column of the unmatched allowance on the same line — 66, 82, 98, 149, 160):

```text
warning[license-not-encountered]: license was not encountered
  ┌─ /home/user/work/supdoc/deny.toml:8:66
  │
8 │ allow = ["MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Unicode-3.0", "Zlib", "Unlicense", "0BSD", "CC0-1.0", "BSL-1.0"]
  │                                                                  ━━━━━━━━━━━━ unmatched license allowance

advisories ok, bans ok, licenses ok, sources ok
```

### Actions SHA pins, resolved live (2026-12-01)

| Pin in `.github/workflows/` | Comment claims | Upstream `git ls-remote` of that ref | Verdict |
| --- | --- | --- | --- |
| `actions/checkout@11d5960a326750d5838078e36cf38b85af677262` (ci.yml:19,156,165,188; release.yml:61,321) | v4 | tag `v4` → `11d5960a…` | resolves exactly |
| `actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9` (release.yml:208,241) | v7.0.2 | tag `v7.0.2` → `cf430e03…` | resolves exactly |
| `actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333` (release.yml:223,263) | v8.0.2 | tag `v8.0.2` → `9000827c…` | resolves exactly |
| `actions/attest@1e69f48acb82d1966a394da916b4c1698aa569d6` (release.yml:282) | v4.2.2 | tag `v4.2.2` → `1e69f48a…` | resolves exactly |
| `actions/setup-node@49933ea5288caeca8642d1e84afbd3f7d6820020` (release.yml:325) | v4 | tag `v4` → `49933ea5…` | resolves exactly |
| `Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0` (ci.yml:23,167,192) | v2 | tag `v2` (tag object `e9d7b9f1…`) → commit `d1527c8f…` (GitHub compare: *identical*) | resolves exactly |
| `EmbarkStudios/cargo-deny-action@3c6349835b2b7b196a839186cb8b78e02f7b5f25` (ci.yml:157) | v2 | tag `v2` → `2739ab21…`; pin is an ancestor (compare *ahead*) | resolves to a v2-lineage commit |
| `dtolnay/rust-toolchain@b725eda525362e7cf34af9a7243cac1e3f01a7ec` (ci.yml:20,166,189; release.yml:65) | stable | branch `stable` → `39008827…`; compare **diverged** — the pin's claimed version is unverifiable | **F-3** |

### Release workflow posture

`.github/workflows/release.yml` triggers on `v*` tag push, `workflow_dispatch` (tag input),
`release: published`, and `pull_request` **path-limited** to the workflow file, `Cargo.lock` and
the toolchain pin, with workflow-level `permissions: contents: read`. The attest-and-draft job is
gated `if: github.event_name != 'pull_request' && github.event_name != 'release'`
(release.yml:252) and holds `id-token: write` / `attestations: write`; the npm publish job runs
only on a published release and only when `vars.NPM_TRUSTED_PUBLISHING == 'true'` (release.yml:311).
No workflow in the repo uses `pull_request_target` or `workflow_run` (grep across
`.github/workflows/`: the only hits are ci.yml:141's comment **forbidding** them). Untrusted PR
code therefore runs only build+checksum jobs with read-only permissions. **Confirmed.**

### npm script-freeness

`npm/supdoc/package.json` has no `"scripts"` key (grep: no match). `npm/build.mjs` generates the
seven platform wrapper packages from a template with no `scripts` key (module header: packages
“have no `scripts` key”). CI installs npm tools with `npm ci --ignore-scripts`. **Confirmed.**

## 9. Ignore/walk evasion

**Claim.** The walk honors gitignore and global excludes but never lets that hide a *linked
target* from judgment; unreadable directories are reported, never silently skipped
(*“Nothing beneath one was walked, so its sources and their links are unknown”* —
`scan/walk.rs`); `.git` file/`gitdir:`/`commondir:` pointers are parsed with length caps and
unusable-pointer refusals (`scan/git.rs`); case-only collisions are reported as
`scan-case-mismatch` (`check/fix.rs`).

**Tested adversarially.** New `crates/supdoc/tests/e2e/walk_evasion.rs`:
(a) a target hidden by `.gitignore` is **still recorded** by `update --yes` and **still checked**
— editing it fails its link (`a_gitignored_target_is_still_recorded_and_still_checked`);
(b) a hostile `.git` file naming an outside git directory whose `info/exclude` ignores the target
directory cannot hide a stale link — `check` still fails on it, and the hostile git directory is
left byte-identical (`a_hostile_gitdir_cannot_hide_a_stale_link`);
(c) **F-1** — the same pointer whose exclude ignores `docs/` instead *does* suppress doc scanning:
`check` exits 0 with the recorded links only `link-obsolete`
(`a_hostile_gitdir_adds_ignore_rules_from_outside_the_root`);
(d) a climbing `gitdir: ../../../etc` pointer leaves the scan unchanged and fails the stale link
(`a_hostile_gitdir_that_climbs_leaves_the_scan_unchanged`).
Existing coverage: symlinked ignore files are refused/warned (`scan/ignore.rs`,
`symlinked_ignore_file`), explicit-path judging (`scan/explicit.rs`, e2e `ignore.rs`).

**F-1 repro** (minimal): `mkdir -p /tmp/evil/.git/info && printf 'docs/\n' > /tmp/evil/.git/info/exclude`;
in the checkout: `printf 'gitdir: /tmp/evil/.git\n' > .git`; break a documented target; `supdoc
check` exits 0 (links shown only as obsolete) where it exits 1 without the pointer. **Impact:** no
privilege gain — a checkout-written `.gitignore` line gives the identical outcome — but the
suppressing rules live outside the checkout, so an operator auditing the checkout's contents sees
no trace. **Remediation (owner class: code change):** in `scan/git.rs`, warn (or refuse exclude
rules) when a `.git` file's resolved git directory lies outside the project root and the checkout
is not a linked worktree of a real parent repository; a one-line warning turns the silent
suppression into a visible finding.

**Case-only paths — manual repro, knowingly omitted from CI.** `scan-case-mismatch` fires on
case-insensitive filesystems (macOS/Windows). CI runs Linux (case-sensitive), where the collision
cannot be staged. Manual repro on macOS: record `docs/Guide.md`, then add `docs/guide.md` with
different content and run `supdoc check` — expect the `scan-case-mismatch` finding naming both.
Verified by source inspection that the check exists and is tested in `check/fix.rs` unit tests;
the e2e is omitted knowingly, per the spec's rule for platform-bound attacks.

**Verdict: one Low finding (F-1); the core claim — ignore rules cannot hide a linked target —
verified.**

**Evidence.** `crates/supdoc/src/scan/walk.rs`, `ignore.rs`, `git.rs`, `explicit.rs`; e2e
`walk_evasion.rs` (new), `ignore.rs`; unit tests `scan/git.rs`, `check/fix.rs`.

## 10. Signal/termination handling

**Claim.** On SIGINT, SIGTERM or SIGHUP, every tool process group registered as live is killed,
and supdoc then ends as the signal's default action would; the spawn path holds an `RwLock`
between the `TERMINATING` check and `LiveGroup::register`, so *“no tool can exist yet be missing
from”* the live list (`process.rs` module doc and `SPAWNS` invariant).

**Tested adversarially.** New `crates/supdoc/tests/e2e/signals.rs`: a trusted checkout whose
custom formatter `exec sleep 97`; when the tool is observed running (`pgrep -f "sleep 97"`),
SIGTERM is delivered to supdoc alone; supdoc ends by the signal (exit code `None`/143) and the
sleeper is gone within seconds — **no orphaned tool**. The between-spawn-and-register race is
exercised implicitly (the signal lands at a random point in the run); the nanosecond-scale window
between `Command::spawn` and `register` cannot be hit deterministically in CI — manual repro for
that window is to run the sleeper test under `SIGTERM` storms (e.g. a loop sending SIGTERM every
50 ms while a large doc set spawns hundreds of tools) and count surviving sleepers; the ordering
argument is additionally pinned by the unit tests on `SPAWNS`/`LIVE_GROUPS` in `process.rs`. The
deterministic window test is omitted knowingly.

**Verdict: verified — no gap found.**

**Evidence.** `crates/supdoc/src/process.rs` (handler, `SPAWNS` invariant, `LiveGroup`);
e2e `signals.rs` (new); unit tests `process.rs`.

## Not-applicable surfaces

supdoc has no server, database, users, sessions, CORS, cookies or rate limiting — there is no
auth-n, session, or web surface to review. Their absence is **not applicable**, not a gap. The
binary reads no secrets and stores none; the only env vars it reads are enumerated in the research
findings (§5 there), and the only file it writes outside the checkout is the trust store the
operator's own action grants (`trust.rs`).

## Unsafe-code grep

`grep -rn "allow(unsafe_code)" crates/` → no match in source (two hits are doc comments/strings
about Rust 2024's `#[unsafe(..)]` attribute in `code_blocks/rust.rs`). `grep -rn "extern \"C\"" crates/supdoc/src` →
no match; the workspace declares no `extern` blocks and no `#[no_mangle]` FFI surface. `unsafe_code
= "forbid"` remains in force (`Cargo.toml [workspace.lints]`, unchanged in this PR). Note the
scope limit the repo itself documents: this forbids unsafe **Rust**; the tree-sitter grammar C
code parsed from untrusted input is upstream code outside the workspace (F-5).

## Test inventory added by this audit

| File | Tests | Area |
| --- | --- | --- |
| `crates/supdoc/tests/e2e/secret_matrix.rs` | 3 (48 command × format cells + init) | 6 |
| `crates/supdoc/tests/e2e/tool_env.rs` | 2 | 2 |
| `crates/supdoc/tests/e2e/atomicity.rs` | 2 | 7 |
| `crates/supdoc/tests/e2e/walk_evasion.rs` | 4 | 9 |
| `crates/supdoc/tests/e2e/signals.rs` | 1 | 10 |

Registered in `crates/supdoc/tests/e2e/main.rs`. Full suite: 2,224 unit + 877 e2e + 50 doc tests,
0 failed; `cargo fmt` clean; `cargo clippy --all-targets -- -D warnings` green.
