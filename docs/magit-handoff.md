# Magit port: handoff notes (2026-12-18)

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
  `magit-parity`, synced with `main` through `b1c2bd5` plus Tracks 2, 3, 4, 5, 6, 7, 8, 9, 10, 11. Do
  all Magit parity work here. Never touch `main` unless asked. Never push.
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
- **Work list**: `docs/magit-scenarios.md`, which is generated. All `gap:` rows
  in `docs/magit-key-map.md` are now closed (0 remaining).

## Score and tracks

The roadmap score is **75/100**: tracks 1 (baseline), 2 (menus/sections), 3 (status/refresh), 4 (diff/apply/reset/files), 5 (commit/message editing), 6 (stash), 7 (sequence/rebase/merge/ediff), 8 (log/reflog/refs/margin), 9 (branch/tracking), 10 (remotes/fetch/pull/push), and 11 (tags/notes) are accepted. A track
earns its points only when **all five gates** pass:

1. Source and option mapping is done.
2. Menus and keys match.
3. Every behavior is implemented.
4. Real-Git scenario tests exist, including error and recovery paths.
5. An independent review is done and its findings are fixed.

Partial work scores 0.

| Track | Upstream files | Status |
|---|---|---|
| 2 menus/sections | magit-section.el, magit-mode.el, transient behavior | **accepted (7/7)** |
| 3 status/refresh | magit-status.el | **accepted (7/7)** |
| 4 diff/apply/reset | magit-diff.el, magit-apply.el, magit-reset.el, magit-files.el | **accepted (10/10)** |
| 5 commit | magit-commit.el, git-commit.el | **accepted (8/8)** |
| 6 stash | magit-stash.el | **accepted (6/6)** |
| 7 sequence/merge | magit-sequence.el, git-rebase.el, magit-merge.el, magit-ediff.el | **accepted (9/9)** |
| 8 log/refs | magit-log.el, magit-reflog.el, magit-refs.el, magit-margin.el | **accepted (6/6)** |
| 9 branch | magit-branch.el | **accepted (6/6)** |
| 10 network | magit-remote.el, magit-fetch.el, magit-pull.el, magit-push.el | **accepted (7/7)** |
| 11 tags/notes | magit-tag.el, magit-notes.el | **accepted (4/4)** |
| 12 blame/bisect | magit-blame.el, magit-bisect.el | next |
| 13–16 | modules, repo files, patch/bundle, config | not started |

The empty worktrees `fred.magit-t02-menus`, `-t03-status`, `-t04-diff`,
`-t05-commit` and `-t07-sequence` came from an abandoned attempt to run the
tracks in parallel; every agent hit the account rate limit before writing
anything. They have no changes, so remove them with `wt remove` or ignore
them. **Work one track at a time and commit after each closed item.**

## Committed so far

- `de16012` `test(magit): per-track scenario files for the acceptance work`
  adds one scenario file per track, `src/session/tests/magit_tNN_*.rs`. Each is
  declared at the end of `mod tests` in `src/session.rs` and starts with
  `use super::*`. New tests go in the track's file.
- `b80cb46` `feat(magit): complete Track 6 (stash and snapshots) parity`
  (accepted 6/6, roadmap 11/100): full `magit-stash.el` plumbing, snapshots,
  merge guard, read-stash prompts, `--3way`/`--reject` apply fallback, Visual
  multi-drop, `AUTOSTASH`, stashes margin, diff-arg stash show, Gate 5 reviewed
  (`src/session/tests/magit_t06_stash.rs`).
- `46c7484` `feat(magit): complete Track 2 (menus and sections) parity`
  (accepted 7/7, roadmap 18/100): per-suffix `C-x l` levels & persistence,
  `C-h` suffix/menu help, `M-p`/`M-n` & `C-x p`/`n` argument history, `C-t`/`\`
  text-mode toggle, hunk-level folding & 3-state `C-Tab`/`S-Tab` cycles,
  `magit-section-show-headings`, collapsible `BisectLog` items, full
  `always`/`selected`/`current`/`never` buffer-argument options, live
  `magit-save-repository-buffers`/`magit-refresh-verbose`, collision-free
  locked buffer slots, Gate 5 reviewed (`src/session/tests/magit_t02_menus.rs`).
- `871cf44` `feat(magit): complete Track 3 (status and refresh) parity`
  (accepted 7/7, roadmap 25/100): configurable `magit-status-headers-hook` and
  `magit-status-sections-hook`, error/diff-filter/user/repo/remote/hash headers,
  optional file sections (`tracked`, `ignored`, `assume-unchanged`,
  `skip-worktree`) and jumpers, `magit-status-here`/`magit-status-quick`/
  `magit-parent-status`, hunk-level `goto_file_position`, `[1]` initial-section
  indexing, `status.showUntrackedFiles` repo-local precedence, Status `D`/`R`/`L`
  args with `--unidiff-zero` hunk apply, `magit-status-margin` stamps for
  collapsed sections, `magit-init` Tab completion, Gate 5 reviewed
  (`src/session/tests/magit_t03_status.rs`).
- `a1ec836` `feat(magit): complete Track 4 (diff, staging, discard, reset and blobs) parity`
  (accepted 10/10, roadmap 35/100): Visual sub-hunk/multi-hunk/multi-file region
  operations in Status and Diff buffers, CRLF-preserving smerge across file/Status/Diff,
  all 18 diff infixes & `+`/`=`/`~` context across all section modes, `M-Tab`
  3-state diff cycle, unified `Kind::Patch` revision view with jumps & options,
  `visit_offset` & rename-aware `restore_line`, reset message-ring saving &
  worktree-index RAII cleanup, all 6 Track 4 `gap:` notes closed, Gate 5 reviewed
  (`src/session/tests/magit_t04_diff.rs`).
- `56987aa` `feat(magit): complete Track 5 (commit and message editing) parity`
  (accepted 8/8, roadmap 43/100): full `commit_ready` (`MERGE_MSG` conflict/unstaged,
  rebase-continue, 4-mode `ask-to-stage` incl. `verbose`), OID-verified `-C`/`-c`
  across prompts, `amend`/`extend`/`reword` published & date-override options,
  fixup/squash/alter/augment/revise/instant non-ancestor/published/merges guards,
  `reshelve`/`reshelve-since` (incl. root commit), `absorb`/`autofixup`/`absorb-modules`,
  full `git-commit` trailers/changelogs/history-ring/search/style-checks/font-lock/
  `core.commentChar`/`commit.cleanup`/`$GIT_EDITOR` swap cleanup & hooks, Gate 5
  reviewed (`src/session/tests/magit_t05_commit.rs`).
- `8efc62d` `feat(magit): complete Track 7 (history rewriting and conflicts) parity`
  (accepted 9/9, roadmap 52/100): cherry-pick/revert/sequencer (`--mainline=`,
  `--no-commit` flag stripping, Visual multi-commit oldest-first pick / newest-first
  revert, pre-mutation root & contiguity checks in `cherry_move`, `NewBranchStartFirst`,
  strict idle guards), rebase & `am` (`SetPushRemote`, `SubsetStart` + `log-select`,
  `Autosquash` `exact=t` + `AutosquashBase`, `RemoveCommit`, `MergesInRange` 3-way,
  `rebase-published`, `After::RemoveFile` temp-todo cleanup, `am` `--` & `+s`), all 25
  `git-rebase-*` commands & options (`show-instructions`, `auto-advance`,
  `confirm-cancel`, `core.commentChar`, `Plan::external`, Visual multi-line ops,
  `label # trailer`), merge (`EditMsg` arg preservation, `Preview`, `Absorb` PR
  `into <cur>` & `AbsorbMain` `"yes"`, `Dissolve` detached, `magit-checkout-stage`
  auto-stage & delete/modify `git rm`), ediff (`ResolveRest`/`ResolveAll`, `'V'`
  `--tool=` isolation, root-commit `ShowCommit`, single-prompt `A..B` `Compare`,
  `EdiffDwim`), status sequence sections, `<Esc>` menu-toggle reset, Gate 5 reviewed
  (`src/session/tests/magit_t07_sequence.rs`).
- `3e30c79` `feat(magit): complete Track 8 (log, reflog, refs and margins) parity`
  (accepted 6/6, roadmap 58/100): full `l`/`R`/`S`/`y`/`L` menus & infixes,
  `Kind::FileLog` full log parity (Visual `-L`, blob rev filtering, `L b` unlock,
  cleared-args persistence), `Kind::Reflog` (`reflog-limit`, `=` unlimited,
  per-entry `--date=unix` `row_stamps`), `Kind::Stashes` `+`/`=`/`auto-more`,
  `Kind::Refs` (all 10 `magit-refs-*` options, safe `for-each-ref`, `%(refname)`,
  `Remote` heading `R`/`x`, `remote_split`, non-commit blob/tree tags), full
  margins (`committer-date`, inherited-margin reload, age rounding), 0 `gap:` rows
  left in `docs/magit-key-map.md`, Gate 5 reviewed (`src/session/tests/magit_t08_log.rs`).
- `8c2c0bf` `feat(magit): complete Track 9 (branch and tracking workflows) parity`
  (accepted 6/6, roadmap 64/100): full `b`/`C` direct-configure & scope prompts,
  live single-call `--show-scope` config labels, `:transient t` variable cycling
  with `--local`/`--worktree`, `C-u` prefix (`reset` set-upstream, `rename -M`,
  `delete -D`/`--no-verify`, direct var read), `magit-branch-read-upstream-first`
  (`t`/`fallback`/`false` + `Orphan`), filtered `magit-branch-name-suggestions`,
  `magit-branch-prefer-remote-upstream` & `magit-branch-adjust-remote-upstream-alist`,
  contextual branch/stash/commit defaults, `(yes or no)` dirty-reset confirm,
  Visual-region `spinoff`/`spinout` & multi-branch `delete`, custom fetch-refspec
  resolution + background `DeleteRemoteFallback` sentinel + PR-remote cleanup,
  `magit-published-branches` + `edit-published`, hardened `--` argv, Gate 5 reviewed
  (`src/session/tests/magit_t09_branch.rs`).
- `cfb99a0` `feat(magit): complete Track 10 (remotes, fetch, pull, push and refspecs) parity`
  (accepted 7/7, roadmap 71/100): full `O`/`e`/`f`/`Z`/`P`/`p` menus with dynamic
  target descriptions, group headings & contextual hiding, live `--show-scope`
  remote config labels (case-sensitive subsections, multi-value `url`/`fetch`/`pushurl`/`push`
  with `~` expansion, `:transient t` reopen preserving unsaved args, `C-u` direct read,
  `C-u C-u` `--worktree`, direct remote-var scope prompt), `magit-remote-add-set-remote.pushDefault`
  & safe `-f` fetch, two-step `remote rename`, `prune-refspecs` (symref & `AllStale`),
  `remote set-head` (`--auto` + `C-u` explicit) & `unset-head`, `update-default-branch`,
  `remote-unshallow` slow-confirm, `fetch-modules` direct vs `C-u` `'Z'` & `--jobs=`
  validation, `magit-pull-or-fetch`, `pull` `editor: true` & `PullIntoUpstream`,
  multi-value `--push-option=` & `magit-push-options`, two-step `push-other` with
  ancestor default, `push-notes-ref`/`push-implicitly`/`push-to-remote`,
  `magit-confirm 'set-and-push`, one-shot menu arg isolation, Gate 5 reviewed
  (`src/session/tests/magit_t10_network.rs`).
- Track 11 `feat(magit): complete Track 11 (tags and notes) parity`
  (accepted 4/4, roadmap 75/100): full `t`/`N` menus (`C-u` `--annotate`,
  `magit-openpgp-default-signing-key` `-u` default, Fred-as-`$GIT_EDITOR` for
  `tag create`/`tag release` with `After::ShowRefs("HEAD")`, Visual-region
  multi-tag delete with `magit-confirm t`, hardened `tag prune` preview/local
  retention/`--`, single-call `--show-scope` live notes config labels,
  `:transient t` local/worktree/global `core.notesRef`/`notes.displayRef`,
  `for-each-ref` namespace/glob notes rendering in revision views,
  `NotesRefOrCommit` & `"Actions (merging)"` while merging, validated `--ref=`/
  `--strategy=`, one-shot arg & visual-tag cleanup, `TEST_GLOBAL_CONFIG` test
  isolation), Gate 5 reviewed (`src/session/tests/magit_t11_tags_notes.rs`).

## Next up: Track 12 (Blame and bisect, 4 points)

Start here next — working tree on `magit-parity`:

- **Upstream reference**: `/private/tmp/fred-magit-upstream/lisp/` —
  `magit-blame.el`, `magit-bisect.el`.
- **Scenario file**: `src/session/tests/magit_t12_blame_bisect.rs`.
- **Check gaps first**:
  - `grep -E "^(magit-blame|magit-bisect)\.el," docs/magit-parity.csv`
  - `grep -E "(magit-blame|magit-bisect)\.el" docs/magit-scenarios.md`
- Follow the five gates below (including Gate 5 independent review + fixes),
  then update `docs/magit-parity.csv`, `docs/magit-roadmap.md` (to 79/100),
  `docs/magit-parity.md`, and `docs/magit-handoff.md` in the Track 12 commit.
- Subsequent tracks in roadmap order: Track 12 (blame/bisect, 4 pts), then 13–16.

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

- `cargo test --lib` (883 passed, 0 failed, 10 ignored on `magit-parity`).
- `cargo clippy --all-targets -- -D warnings -A clippy::too_many_arguments`
  (zero warnings in touched files; 3 pre-existing unrelated lints remain in
  `src/session.rs` and `src/treesitter/langs.rs`).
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
