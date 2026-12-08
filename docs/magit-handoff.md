# Magit port: handoff notes (2026-12-07)

The owner's request: **finish porting Magit to Fred, in a separate worktree.**
"Finished" means full parity with upstream Magit at commit
`e9ed99c5e3cdd3fab31204f2809ce9d01d672c89`: menus, arguments, options,
workflow behavior, adapted from Emacs to Fred (global entry under `Space m`).
A subset of Magit, or thin wrappers around Git commands, does not count.

## Read first

1. `AGENTS.md` (binding project rules).
2. `docs/magit-port-notes.md`: the "Resume here" section, "Behavior decisions"
   and "Implementation and validation constraints".
3. `docs/magit-roadmap.md`: the scoring table, the execution queue and the
   five acceptance gates.
4. `docs/magit-user-bindings.md`: the exact `Space m` suffix layout. Do not
   change it.
5. The `docs/magit-*-acceptance.md` file for whichever track you work on.

## Where things are

- **Worktree**: `/Users/glyons/github/personal/fred.magit-parity`, branch
  `magit-parity`, cut from `main` at `07cf96c`. Do all work here. Never touch
  `main`, which has the owner's uncommitted GUI work. Never push.
- **Worktree tool**: the owner uses worktrunk (`wt list`, `wt switch --create
  <branch> -y`, `wt remove`, `wt merge`), not raw `git worktree`.
- **Upstream reference** (read-only): `/private/tmp/fred-magit-upstream/lisp/*.el`.
  `/private/tmp` can be wiped. If it is gone, re-create it:
  `git clone https://github.com/magit/magit /private/tmp/fred-magit-upstream && git -C /private/tmp/fred-magit-upstream checkout e9ed99c5e3cdd3fab31204f2809ce9d01d672c89`
- **Code**: `src/magit/` (core; `mod.rs` holds actions, keys and menus, plus
  `workflows.rs`, `stash.rs`, `repo.rs`, `options.rs` …) and
  `src/session/magit.rs` (dispatch, prompts, views).
- **Ledger**: `docs/magit-parity.csv`, one row per upstream command or option.
  Columns are `source_file,source_line,kind,symbol,state,fred_behavior,origin`.
  At the start of this work it had 916 `partial` and 94 `n/a` rows, and no
  `done` rows.
- **Work list**: `docs/magit-scenarios.md`, which is generated. Rows with
  status `none` (560) or `default only` (113) have no real test yet. Rows
  marked `gap:` in `docs/magit-key-map.md` are known key gaps:
  - `+`/`=`/`~` only change diff context in diff buffers.
  - `+`/`=` only change the log limit in log buffers.
  - The `C-t` / `\` text-mode toggle is missing.
  - `a` on a status file or hunk does nothing.
  - `s`/`u` on a status module section does nothing.

## Score and tracks

The roadmap score is **5/100**: only track 1 (baseline) is accepted. A track
earns its points only when **all five gates** pass:

1. Source and option mapping is done.
2. Menus and keys match.
3. Every behavior is implemented.
4. Real-Git scenario tests exist, including error and recovery paths.
5. An independent review is done and its findings are fixed.

Partial work scores 0.

| Track | Upstream files | Status |
|---|---|---|
| 2 menus/sections | magit-section.el, magit-mode.el, transient behavior | not started |
| 3 status/refresh | magit-status.el | not started |
| 4 diff/apply/reset | magit-diff.el, magit-apply.el, magit-reset.el | not started |
| 5 commit | magit-commit.el, git-commit.el | not started |
| 6 stash | magit-stash.el | **in progress, uncommitted (see below)** |
| 7 sequence/merge | magit-sequence.el, git-rebase.el, magit-merge.el, magit-ediff.el | not started |
| 8–16 | log, branch, network, tags/notes, blame/bisect, modules, repo files, patch/bundle, config | not started |

The empty worktrees `fred.magit-t02-menus`, `-t03-status`, `-t04-diff`,
`-t05-commit` and `-t07-sequence` came from an abandoned attempt to run the
tracks in parallel; every agent hit the account rate limit before writing
anything. They have no changes, so remove them with `wt remove` or ignore
them. **Work one track at a time and commit after each closed item.**

Open items already known for track 2:
- per-suffix levels (`C-x l`, then a suffix)
- transient history (`M-p`/`M-n`)
- suffix help (`C-h`)
- hunk-level folding
- the three-state `magit-section-cycle` and `magit-section-cycle-global`
- expanding bisect log items
- the text-mode toggle

## Committed so far

- `de16012` `test(magit): per-track scenario files for the acceptance work`
  adds one scenario file per track, `src/session/tests/magit_tNN_*.rs`. Each is
  declared at the end of `mod tests` in `src/session.rs` and starts with
  `use super::*`. New tests go in the track's file.

## Uncommitted: track 6 (stash), partway done

These changes are in `src/magit/workflows.rs` and `src/session/magit.rs`
(+64/−45). They build, but **the test suite has not been run on them**.

- `Repo::save_stash` (`src/magit/workflows.rs`) now ports upstream
  `magit-stash-save` and `magit-stash-create` (magit-stash.el:426–490) for
  **every** stash and snapshot variant. It builds the commits with plumbing in
  a private temp index, stores them with `update-ref refs/stash`, then cleans
  up according to the variant's `keep` mode:

  | Operation | (index, worktree, keep) |
  |---|---|
  | Stash, StashUntracked | (t, t, "") |
  | StashStaged | (t, f, "worktree") |
  | StashKeepIndex | (t, t, "index") |
  | StashWorktree | (f, t, "index") |
  | SnapshotBoth / Index / Worktree | (t,t / t,f / f,t, "all") |

  - Cleanup by `keep` mode:
    - `""` → `reset --hard HEAD --`.
    - `"index"` → `checkout -- .`.
    - `"worktree"` → pipe `diff --cached --binary` into `apply --reverse --cached`, then into `apply --reverse`. `--binary` is a deliberate addition beyond upstream, so staged binary files don't fail after the stash is stored.
    - `"all"` → leave the index and worktree untouched.
    - Then, for untracked stashes: `clean --force -d [-x]`.
  - Messages:
    - Snapshots use `WIP on BRANCH: %h %s`.
    - Stashes with an empty message use `On BRANCH: %h %s`.
    - Otherwise the typed message is used verbatim. Upstream does the same; `git stash -m` would prefix it.
  - Errors are upstream's: `No unstaged|staged|local changes to save`,
    `You do not have the initial commit yet`,
    `Cannot save the current index state` (conflicts).
  - Deliberate deviation: the worktree file list is
    `diff --name-only -z --` (index vs worktree), not upstream's
    `diff --name-only HEAD`. This gives the exact worktree tree even when a
    staged change was reverted in the worktree.
- `Repo::operation` no longer turns any stash op into `git stash push`. It
  returns an error that points callers at `save_stash`.
- The prompt is now `Stash message (default: On…:…): `. In the session,
  `Action::Submit` sends every "Stash message" prompt to `save_stash`, and
  `StashStaged` now receives the `z` menu's `-u`/`-a` arguments.

### Remaining for track 6

Upstream reference: `magit-stash.el`.

1. **Fix tests this rewrite breaks.**
   `magit_stash_menu_all_option_saves_ignored_files` (src/session.rs, ~6492)
   expects a pending `git stash --all` invocation; assert the saved stash and
   cleaned files instead. Run `cargo test --lib magit_stash` and fix anything
   else.
2. **`magit-stash-both` merge guard.** When a merge is in progress
   (`Repo::merge_in_progress`, src/magit/merge.rs:31), ask
   `Stashing and resetting during a merge conflict.  Applying the resulting stash won't restore the merge state.  Proceed anyway? `
   (y or n) after reading the message. Answering no → `Abort`.
3. **Read-stash prompts for apply/pop/drop/branch/branch-here/format-patch/show.**
   Upstream reads the stash with completion (`magit-read-stash`,
   magit-git.el:3108). The default is the stash at point, otherwise
   `stash@{0}`. The prompts are "Apply stash", "Pop stash", "Drop stash",
   "Branch stash", "Create patch from stash" and "Show stash".
   - A single drop has **no** yes/no confirmation upstream. Remove Fred's
     `Prompt::DropStash` "Type yes" step.
   - Print `Deleted refs/stash@{N} (was SHORT)` after a drop.
   - Plan: move Apply/Pop/Drop into `stash::Op` (src/magit/stash.rs) through
     the existing `Question::Stash` / `stash_prompts` / `stash_step` chain, so
     they work from any buffer. Keep the object id as the default value so
     renumbering stays safe (`check_stash` guards this).
   - Update `magit_stash_list_drop_requires_yes_and_preserves_source` and
     `magit_stash_drop_rejects_stale_confirmation` in src/session.rs to match.
4. **Apply fallback** (`magit-stash--apply-1`). Steps in order:
   1. Try `stash apply --index`, then plain `stash apply` (this part exists).
   2. Otherwise compute conflicts: the files in `diff --name-only S^..S`
      that are also unstaged or untracked.
   3. With no conflicts, or with `stash-apply-3way` in `magit-no-confirm`,
      use `--3way`.
   4. Otherwise ask:
      `Could not apply stash because of unstaged changes.\n\nTo do a three-way merge, these files have to be staged\n  FILE…`
      with the choices `[s]` stage file(s) and apply with `git apply --3way`,
      `[r]` apply with `git apply --reject`, or `[c]` cancel.
   5. With `--3way`, stage the conflicting files first.
   6. Pipe `diff S^..S` into `apply ARG -`. Exit 1 without a leading
      `error: ` counts as success (conflicts were installed).

   Implement the question as a follow-up `branch::Next::Ask` step.
5. **Multi-stash drop.** With a region of stash rows, ask
   `Drop N stashes` (magit-confirm `drop-stashes`) and drop them in reverse
   order. Fred has no row-region selection in Magit views yet; track 4's
   region work needs the same thing.
6. **`magit-stash-clear`** acts on the ref of the stashes section at point
   (default `refs/stash`), with the prompt `Drop all stashes in REF`.
7. **`magit-stash-branch-here`**: after `checkout -b`, run upstream's
   `magit-branch-maybe-adjust-upstream` (find Fred's equivalent in
   `src/magit/branch.rs`), then apply.
8. **`magit-stash-format-patch`**: upstream overwrites `0001-%f.patch`.
   Fred refuses to overwrite as a safety choice. Either match upstream or
   record the deviation in the ledger.
9. **Stash list** (`magit-stash-list`):
   - The heading is `Stashes` (or `Stashes [REF]`), not Fred's `Stashes (N)`.
   - Implement the `magit-stashes-margin` option (INIT STYLE WIDTH AUTHOR
     AUTHOR-WIDTH, defaulting from `magit-log-margin` with AUTHOR off).
   - Show a rebase autostash as an `AUTOSTASH` row.
   - Moving in the list re-shows the stash in an open stash buffer.
10. **Stash show** (`magit-stash-show`):
    - The header is `Stash@{N} subject`.
    - Use the diff arguments of `magit-stash-mode` (default `--no-ext-diff`,
      `--stat` removed).
    - Sections are Notes, Unstaged (`S^2..S`), Staged (`S^..S^2`) and
      Untracked (`S^..S^3`). Fred's order already matches.
11. **Scenario tests** in `src/session/tests/magit_t06_stash.rs`, covering
    every `magit-stash.el` row in `docs/magit-scenarios.md`:
    - each `z` menu suffix
    - the `Q` (stash-push) arguments `-u -a -k -K`
    - `transient:magit-stash:--all` and `--include-untracked`
    - the `gz` jump (`magit-jump-to-stashes`)
    - each error and abort path
12. **Ledger and docs.** Set the `magit-stash.el` rows in
    `docs/magit-parity.csv` to their real state: `done` only if the row is
    fully ported **and** scenario-tested. Then update the roadmap (track 6
    points and execution queue) in the same commit, as AGENTS.md requires.

## How to work a track

For every ledger row in the track's upstream files:

1. Read the upstream implementation, not just the name or docstring.
2. Fix every divergence. That includes limits the CSV's `fred_behavior`
   column already admits, and the track's `gap:` key rows.
3. Add a dispatch-level scenario test (real keys, a menu path, or
   `:Magit NAME`) against a real temporary Git repository. Assert the Git
   state and/or the buffer text, and cover the error, abort and recovery
   paths. For an option, set a non-default value with
   `crate::magit::options::set_for_test("name = value")` and assert the
   change.
4. Update the ledger row.

Emacs-only mechanisms (Lisp hooks, faces, windows) get the nearest Fred
equivalent. Mark a row `n/a` only with a concrete reason.

Test harness (`mod tests` in src/session.rs):
- `T::open(Some("f.txt"), Some("one\n"))`, `t.keys(" ms")`, `t.msg()`,
  `t.cmdline_text()`
- `magit_repo(&t)` (runs `git init -b main` in `t.dir`), `magit_wait`,
  `magit_settle`
- fixtures: `magit_stash_fixture`, `magit_committed_fixture`

Local bare repos stand in for remotes. Tests never touch the network or
global Git config.

Coverage matrix (rows are keyed by the dispatched action or the option that
was read):

```
FRED_MAGIT_COVERAGE=/tmp/cov cargo test --lib
FRED_MAGIT_COVERAGE=/tmp/cov cargo test --lib write_scenario_matrix -- --ignored
```

### Before each commit

- `cargo test --lib`. One failure is pre-existing and unrelated:
  `highlight::tests::every_theme_colours_every_bundled_language`.
- `cargo clippy --all-targets -- -D warnings -A clippy::too_many_arguments`.
- `rustfmt --edition 2024 <files you touched>`. Don't run `cargo fmt`.
- These guards must stay green: `ui_map_is_current`, `key_map_is_current`,
  `menu_names_are_current`, `renders_match_upstream`. If you change menus or
  keys, regenerate with the ignored tests `write_ui_map`, `write_key_map`,
  `write_menu_names` and `write_menu_levels`.
- No new dependencies. Pass argv arrays, never shell strings. Use literal
  pathspecs. Never overwrite unsaved buffers.
- Commit style: `feat(magit): …`, `fix(magit): …`, `test(magit): …`.
  Update `docs/magit-roadmap.md` (points and execution queue) in every
  implementation commit.

After a track's tests pass, have someone else review it (gate 5), fix the
findings, and only then award its roadmap points.
