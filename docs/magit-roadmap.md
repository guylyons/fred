# Magit full-parity roadmap

Target: the complete user-visible behavior of upstream Magit at
e9ed99c5e3cdd3fab31204f2809ce9d01d672c89, adapted to Fred with `Space m`.
Nothing below is excluded from the port.

## Percentage and accounting

**Verified roadmap completion: 75 / 100 points = 75%. Remaining: 25%.**
This deliberately measures accepted deliverables, not elapsed effort, lines of
code, or how many familiar Git verbs run. Existing partial functionality is
listed below but earns no full-family credit. This is a conservative completion
measure, not a delivery-time estimate. Weights are planning allocations; change
them only with an explicit explanation and preserve the prior score.

The baseline's five one-point deliverables are: pinned source checkout (done),
explicit command/customization inventory (done), generated commands and companion
mode inventory (done; runtime snapshot and extractor), complete menu/key/section mapping (done;
docs/magit-ui-map.md, docs/magit-key-map.md, tests/magit-golden), and an acceptance scenario matrix
linked to every ledger entry (done; docs/magit-scenarios.md).

For every other row, its points are awarded together only when all five gates
pass: full upstream source/option mapping; navigable menus and contextual keys;
all behaviors implemented; real-Git/UI/error/recovery scenarios verified; and
independent review with material findings fixed. A partial row stays at zero.
This prevents arbitrary fractional credit for untested branches. Discovery of
additional behavior reopens its row and lowers the score until it is covered.

| Order | Track | Points | Accepted | Existing partial work / remaining acceptance |
| --- | --- | ---: | ---: | --- |
| 1 | Source and acceptance baseline | 5 | 5 | Pin, inventories, menu/key/section maps (guarded) and the coverage-generated scenario matrix |
| 2 | Transient menus and section framework | 7 | 7 | Accepted: per-suffix `C-x l` levels & persistence, `C-h` suffix help, `M-p`/`M-n` & `C-x p`/`n` argument history, `C-t`/`\` text-mode toggle, hunk-level folding & 3-state `C-Tab`/`S-Tab` cycles, `magit-section-show-headings`, collapsible `BisectLog` items, buffer lock & `magit-prefix/direct-use-buffer-arguments`, Gate 5 reviewed |
| 3 | Status and refresh | 7 | 7 | Accepted: configurable headers/sections hooks, error/diff-filter/user/repo/remote/hash headers, optional file sections & jumpers, `status-here`/`status-quick`/`parent-status`, hunk-level goto-file-position, `status.showUntrackedFiles`, status `D`/`R`/`L` args + `-U0` hunk apply, `init` dir completion, Gate 5 reviewed |
| 4 | Diff, staging, discard, reset and blobs | 10 | 10 | Accepted: Visual sub-hunk/multi-hunk/multi-file region stage/unstage/discard/reverse (in Status and Diff buffers), CRLF-preserving smerge in file/Status/Diff, all 18 diff infixes & `+`/`=`/`~` context across all section modes, `M-Tab` 3-state diff cycle, unified `Kind::Patch` revision view with jumps & options, `visit_offset` & rename-aware `restore_line`, reset message-ring saving & worktree-index RAII safety, Gate 5 reviewed |
| 5 | Commit and message editing | 8 | 8 | Accepted: commit-ready guards (`MERGE_MSG` conflict/unstaged, rebase-continue, `ask-to-stage` 4 modes incl. `verbose`), `-C`/`-c` OID-verified reuse/reedit preserving author/date across prompts, `amend`/`extend`/`reword` published-branch & date-override options, fixup/squash/alter/augment/revise/instant non-ancestor/published/merges guards, `reshelve`/`reshelve-since` (incl. root commit), `absorb`/`autofixup`/`absorb-modules`, full `git-commit` trailers/changelogs/history-ring/search/style-checks/font-lock/`core.commentChar`/`commit.cleanup`/`$GIT_EDITOR` hooks & swap cleanup, Gate 5 reviewed |
| 6 | Stash and snapshots | 6 | 6 | Accepted: plumbing creation/snapshots, merge guard, read-stash prompts, 3way/reject fallback, Visual multi-drop, AUTOSTASH, stashes margin, diff-arg stash show, Gate 5 reviewed |
| 7 | History rewriting and conflicts | 9 | 9 | Accepted: cherry-pick/revert/sequencer (`--mainline=` positive-int, `--no-commit` stripping `--edit`/`--no-edit`/`--ff`, Visual oldest-first pick & newest-first revert, contiguous & pre-mutation root-commit checks in `cherry_move`, `NewBranchStartFirst`, strict idle guards, unmerged continue check), rebase & `am` (`SetPushRemote`, `SubsetStart` ancestor check + `log-select`, `Autosquash` `exact=t` + `AutosquashBase`, `RemoveCommit` `log-select`, `MergesInRange` 3-way `[c]/[s]/[a]`, `rebase-published` confirm, temp-todo `After::RemoveFile` cleanup, `am` `--` pathspec & `+s`), all 25 `git-rebase-*` commands & options (`git-rebase-show-instructions`, `git-rebase-auto-advance`, `git-rebase-confirm-cancel`, `core.commentChar`, Visual multi-line actions/kill/move, label `# trailer` preservation, `C-c C-c`/`C-c C-k`, external `$GIT_SEQUENCE_EDITOR`), merge (`EditMsg` arg preservation, `Preview` up-to-date, `Absorb` PR `into <cur>` & `AbsorbMain` `"yes"`, `Dissolve` detached editor, `magit-checkout-stage` auto-stage & `DU`/`UD` `git rm`), ediff (`ResolveRest`/`ResolveAll`, `'V'` `--tool=` isolation, root-commit empty-tree `ShowCommit`, single-prompt `A..B` `Compare`, `EdiffDwim` conflict hunks/ranges/stashes, `EdiffStage`), status sequence sections, Gate 5 reviewed |
| 8 | Log, reflog, refs and revision inspection | 6 | 6 | Accepted: full `l`/`R`/`S`/`y`/`L` menus & infixes (incl. `=g` lane-limit, `-g` `trailer:` shortlog, `magit-log:--*-order`, mutual exclusions, `<Esc>` cancel), `Kind::FileLog` full log parity (Visual `-L start,end:file`, blob rev excluding `{index}`/`{worktree}`, `magit-log-buffer-file-locked` + `L b` unlock, `Option<Vec<String>>` cleared-args persistence), `Kind::Reflog` (`magit-reflog-limit`, `Option<Option<usize>>` `+`/`=`/half-limit, `--date=unix` per-entry `row_stamps`), `Kind::Stashes` `+`/`=` & `magit-log-auto-more`, `Kind::Refs` (all 10 `magit-refs-*` options, `for-each-ref` safe arg placement, `%(refname)` collision safety, push-target & `[gone]` columns, `Remote <name>` `R`/`x` targeting, `remote_split` `VisitRef::Create`, non-commit blob/tree tag handling), margins (`magit-log-margin`, `magit-log-margin-show-committer-date`, `magit-reflog-margin`, `magit-refs-margin`/`for-tags`, `magit-cherry-margin`, `magit-log-select-margin`, carry-up age rounding, inherited-margin stamp reload), closed final `gap:` key rows in `docs/magit-key-map.md`, Gate 5 reviewed |
| 9 | Branch and tracking workflows | 6 | 6 | Accepted: full `b`/`C` menus (direct-configure hiding `d u r p` on detached HEAD and hiding `B` when off, live single-call `--show-scope` config labels, `:transient t` variable cycling with `--local`/`--worktree`, `C-u` direct read & scope prompt, `u` toggle-unset, fixed `menu_help('b')`, `effective_menu_arguments` for `-m`/`-r`), `magit-branch-read-upstream-first` (`t`/`fallback`/`false` two-step validation + remote-branch name default + `Orphan`), filtered `magit-branch-name-suggestions`, `magit-branch-prefer-remote-upstream` (exact-ref vs Emacs-regexp + `spinoff`/`spinout`/`b l`/`or-checkout`), `magit-branch-adjust-remote-upstream-alist` (local OR remote upstreams + Emacs regexps), contextual branch/stash/commit defaults, `C-u` prefix (`reset` set-upstream, `rename` `-M`, `delete` `-D`/`--no-verify`), `(yes or no)` dirty-reset confirm, Visual-region `spinoff`/`spinout` (`FROM` + upstream-ancestor guard) & multi-branch `delete`, remote delete unmerged check + custom fetch-refspec resolution + background `DeleteRemoteFallback` sentinel + PR-remote cleanup, `magit-published-branches` via `merge-base --is-ancestor` + `edit-published` on `magit-edit-line-commit`, hardened `--` argv, Gate 5 reviewed |
| 10 | Remotes, fetch, pull, push and refspecs | 7 | 7 | Accepted: full `O`/`e`/`f`/`Z`/`P`/`p` menus with dynamic target descriptions, group headings & contextual hiding (detached HEAD, no current remote, `magit-pull-or-fetch`, `magit-remote-direct-configure`), live single-call `--show-scope` remote config labels (`<remote>` substitution, case-sensitive subsections, multi-value `url`/`fetch`/`pushurl`/`push` with `~` expansion, `:transient t` reopen preserving unsaved menu args, `C-u` direct read incl. `--no-tags`/`--tags`, `C-u C-u` `--worktree` scope, direct remote-var scope prompt), two-step `remote rename`, `remote add` `magit-remote-add-set-remote.pushDefault` (`ask`/`ask-if-unset`/string/`false`) & `-f` empty-remote safety, `remote prune`/`prune-refspecs` (symref preservation, `^{}` filter, partial & all-stale `[d]/[r]/[a]`), `remote set-head` (`--auto` + `C-u` explicit) & `unset-head`, `update-default-branch` (`fetch --prune -- <r>`), `remote-unshallow` slow-confirm `(yes or no)` & remote prompt, `fetch-modules` direct vs `C-u` `'Z'` & `--jobs=` positive-int validation, unnamed URL upstreams & deleted local upstream verification, `pull` `editor: true` & `PullIntoUpstream` (`fetch` + `update-ref`), multi-value `--push-option=` & `magit-push-options`, `push-other` two-step with ancestor-commit default, `push-notes-ref`/`push-implicitly`/`push-to-remote` passing `'p'` args, `magit-confirm 'set-and-push`, one-shot argument isolation across menus and direct `:Magit` calls, Gate 5 reviewed |
| 11 | Tags and notes | 4 | 4 | Accepted: full `t`/`N` menus with contextual hiding & live single-call `--show-scope` notes config labels, `C-u` `--annotate` & `magit-openpgp-default-signing-key` `-u` default, Fred-as-`$GIT_EDITOR` for `tag create`/`tag release` (first release auto-edits, derived `-m` when annotating, `After::ShowRefs("HEAD")`), Visual-region multi-tag delete with `magit-confirm t`, hardened `tag prune` (ls-remote preview, local-failure retention, `--`), notes `:transient t` local/worktree/global config (`core.notesRef`/`notes.displayRef` rendered in revision views via `for-each-ref` namespace/glob expansion), `NotesRefOrCommit` & `"Actions (merging)"` group while merging, validated `--ref=` & `--strategy=`, one-shot arg & visual-tag cleanup, Gate 5 reviewed |
| 12 | Blame and bisect | 4 | 0 | All modes, navigation, options, bisect sessions and automation |
| 13 | Worktrees, submodules and subtrees | 4 | 0 | All workflows, linked-worktree contexts and nested repository operations |
| 14 | Repository/file dispatch and maintenance | 3 | 0 | Clone/init, repository lists, ignore, sparse checkout, file actions and maintenance |
| 15 | Patches, mail and bundles | 3 | 0 | Format/apply/export, mail-related editor equivalents, bundles and interruption handling |
| 16 | Configuration, process UI and integrations | 5 | 0 | 237 options plus hooks; process/history diagnostics, companion modes, WIP, autorevert and Fred equivalents |
| | Total | 100 | 75 | |

## Execution queue

December 18 Track 11 (Tags and notes) accepted: **75 / 100 points (75%)**.
Completed `magit-tag.el` and `magit-notes.el` parity across all five gates:
- Tags (`magit-tag.el`): `'t'` (`magit-tag`) menu with `-f`/`-a`/`-s`/`-u`/`-e` (matching upstream `-u` right after `-s`, `C-u` adding `--annotate`, `-u` defaulting to `magit-openpgp-default-signing-key` with whitespace/control validation, `menu_help('t')` fixed, `effective_menu_arguments('t')` & `reset_menu_oneshot('t')`); `magit-tag-create` (`Next::GitEditor`) and `magit-tag-release` (`Next::Invoke { editor: true, after: Some(After::ShowRefs("HEAD")) }`, first release auto-adds `--edit`, non-first derives `-m` only when annotating, fixed `version_list` single separator, `releases()` trim, empty `"Release version "` guard, `fmt_prompt`, `validated_tag_args`); `magit-tag-delete` (`Op::DeleteMany` Visual-region multi-tag delete in `Kind::Refs` and `Kind::Tags` with `magit-confirm t` and contextual tag-at-point default); hardened `magit-tag-prune` (`ls-remote --`, `\trefs/tags/`, no whitespace/`:`, tag preview, `local_deleted`/`local_failed` retention, singular/plural messages, `push --`).
- Notes (`magit-notes.el`): `'N'` (`magit-notes`) menu with `-r` before `-s`, `editor_repo()` discovery for `--ref=` default/hints/normalization, `menu_help('N')`, single-call `notes_menu_state()` via `git config --list --show-scope -z` (zero failing `--worktree` spawns, sanitized/truncated live config labels, hiding `a` normally and hiding `-n/-r/-s/T/r/m/p` + relabeling `c` `"Commit merge"` under `"Actions (merging)"` while merging); `Op::NotesRefOrCommit` keeping `:Magit magit-core.notesRef` strictly on config even during a merge; `:transient t` reopen for `c`/`d`/`C`/`D` with `--local`/`--worktree` (`C-u C-u`)/`--global` and `--`, ignoring only exit code 5 on `--unset-all`, reporting `"Unset ..."`; `active_notes_refs()` expanding exact refs, `refs/notes/` namespace prefixes, and globs via `for-each-ref` and rendering all active notes (`Notes:` and `Notes (<short>):`) in revision views; `Op::Merge` accepting raw refs/OIDs and validating strategy whitelist; `View::start_point_at` falling back to `Kind::Patch(id)` / `Kind::Diff(Target::Commit(id), _)`; thread-local `TEST_GLOBAL_CONFIG` keeping `--global` tests isolated from `~/.gitconfig`.
- Independent Gate 5 review caught 3 Critical, 5 Important, 2 Security, 6 Minor, and 6 Test-Quality findings (C1 `magit_visual_tags` leaks on cancel/menu-switch/busy-guard, C2 `magit_reopen_menu` & `'N'` one-shot arg leaks on cancel/error/stale-ask/`Outcome::Git`, C3 `magit-notes-merge-commit` coverage recording & direct `:Magit` test, I1 `"Actions (merging)"` group for `c Commit merge`, I2 single-call `notes_menu_state`, I3 `for-each-ref` namespace-prefix expansion in `active_notes_refs`, I4 `editor_repo()` for `'N'` `--ref=`, I5 clearing `magit_config_labels`, S1–S2, M1–M2, M4); all fixed and regression-tested across 3 tests in `src/session/tests/magit_t11_tags_notes.rs`.
- Verification: 886 library tests passed (0 failed, 10 ignored), all 24 `magit-tag.el`/`magit-notes.el` rows in `docs/magit-scenarios.md` `exercised` (0 `none`, 0 `default only`) and marked `done` in `docs/magit-parity.csv`, all 5 guard tests (`ui_map_is_current`, `key_map_is_current`, `menu_names_are_current`, `menu_levels_are_current`, `renders_match_upstream`) green, zero Clippy warnings in touched files.
- Next: Track 12 (Blame and bisect: `magit-blame.el`, `magit-bisect.el`).

December 18 Track 10 (Remotes, fetch, pull, push and refspecs) accepted: **71 / 100 points (71%)**.
Completed `magit-remote.el`, `magit-fetch.el`, `magit-pull.el`, and `magit-push.el` parity across all five gates:
- Remotes & remote configuration (`magit-remote.el`): full `'O'` (`magit-remote`) and `'e'` (`magit-remote-configure`) menus with `magit-remote-direct-configure`, live single-call `--show-scope` config labels preserving case-sensitive subsection names (`remote.<Name>.*`), `<remote>` scope substitution, `:transient t` reopen preserving unsaved infix toggles, multi-value comma-separated `url`/`pushurl`/`fetch` with `~` expansion, `C-u` direct read (`ReadVar` accepting `--no-tags`/`--tags`), `C-u C-u` `--worktree` scope across all 6 remote variables, direct `:Magit magit-remote.<remote>.*` scope prompting when multiple non-primary remotes exist, `magit-remote-add` with `magit-remote-add-set-remote.pushDefault` (`ask-if-unset`/`ask`/string/`false`), `~` expansion, and safe `-f` `git fetch -- <name>` (no failure on empty remotes), two-step `magit-remote-rename` and `magit-remote-remove` with `--local --` push-variable cleanup, `magit-remote-prune` and `magit-remote-prune-refspecs` (preserving `refs/remotes/<r>/HEAD` via `%(symref)`, filtering `^{}`, handling partial confirm and `AllStale` `[d]/[r]/[a]`), `magit-remote-set-head` (`--auto` and `C-u` two-step explicit branch via `%(refname)\t%(symref)`) & `magit-remote-unset-head`, `magit-update-default-branch` (`fetch --prune -- <remote>` + conditional `master` default + hidden when 0 remotes), and `magit-remote-unshallow` (`(yes or no)` slow-confirm, `--get-all`, `UnshallowRemote` prompt when no current remote).
- Fetch & modules (`magit-fetch.el`): `'f'` dynamic descriptions for `p` (`magit-prefer-push-default` / detached HEAD `remote.pushDefault`) and `u` (hidden when no current remote, supports unnamed URL upstreams), all 4 `'f'` infixes (`-p`/`-t`/`-F`/`-u`), `C-u` reconfigure on `p`, `fetch-other`/`fetch-all`/`fetch-branch`/`fetch-refspec`/`fetch-all-prune`/`fetch-all-no-prune`, and `magit-fetch-modules` running directly on `f m` (with no-remotes guard and default `'Z'` args) while `C-u m` / `:Magit! magit-fetch-modules` opens `'Z'` with `-v` and positive-integer `--jobs=` validation.
- Pull (`magit-pull.el`): `'P'` dynamic group headings (`Pull into <branch> from` / `Pull from`, `Pull arguments` vs `Arguments` under `magit-pull-or-fetch`, `Pull into <up1> from`), dynamic descriptions for `p`/`u`/`U` (including unnamed URL `{merge} of {r}`, custom fetch refspecs via `upstream_of`, non-existent vs invalid), detached HEAD hiding `p`/`u`/`r`/`U`, `magit-pull-or-fetch` cleanly gating `f`/`F`/`o`/`s`/`m`, `r` (`branch.<branch>.rebase`) `:transient t` reopen, `editor: true` on all pull invocations, `C-u` reconfigure on `p`/`u`, deleted local upstream verification in `upstream_for`, `PullElsewhere` remote-branch filtering, and `magit-pull-into-upstream` (`fetch` + `After::Git(["update-ref", ...])`).
- Push (`magit-push.el`): `'p'` dynamic descriptions (`Push <branch> to`, `{r}/{b}, creating it`, `{r} as {merge}`), detached HEAD hiding `p`/`u`/`e`, all 8 `'p'` infixes including multi-value comma-separated `--push-option=` (ignoring comma-only input) and custom `magit-push-options`, `magit-push-current-to-pushremote`/`-to-upstream` with `C-u` reconfigure and validated `magit-confirm 'set-and-push`, `magit-push-current` rejecting bare local branches, two-step `magit-push-other` validating step-1 source with `checked` and defaulting target for local branches and `HEAD`-ancestor commits, `push-refspecs`/`push-matching`/`push-tag`/`push-tags`, `push-notes-ref` (`core.notesRef` default + single-remote skip + `'p'` args), and `push-implicitly`/`push-to-remote` honoring `'p'` args; `reset_menu_oneshot` prevents unsaved one-shot menu toggles from leaking into later direct `:Magit` calls or cross-menu suffixes.
- Independent Gate 5 review caught 3 Critical, 5 Important, 9 Minor, and 6 Test-Quality findings (C1 `C-u O` rejecting `--no-tags`/`--tags`, C2 one-shot menu argument leak across direct `:Magit` & cross-menu suffixes, C3 bogus config annotations on `'P'` `p`/`u`, I1 empty-remote `set-head --auto` failure on `remote add -f`, I2 `C-u C-u` `--worktree` unreachable for prompting remote vars, I3 `magit_remote_scope`/`magit_branch_scope` leaks on cancel/stale-ask/`Unshallow`, I4 `upstream_for` deleted local upstream & unnamed URL / custom refspec descriptions, I5 `PushOther` step-1 `checked` & ancestor-commit default, M1–M9); all fixed and regression-tested across 5 tests in `src/session/tests/magit_t10_network.rs`.
- Verification: 883 library tests passed (0 failed, 10 ignored), all 68 `magit-remote.el`/`magit-fetch.el`/`magit-pull.el`/`magit-push.el` rows in `docs/magit-scenarios.md` `exercised`/`configured` (0 `none`, 0 `default only`) and marked `done` in `docs/magit-parity.csv`, all 5 guard tests (`ui_map_is_current`, `key_map_is_current`, `menu_names_are_current`, `menu_levels_are_current`, `renders_match_upstream`) green, zero Clippy warnings in touched files.
- Next: Track 11 (Tags and notes: `magit-tag.el`, `magit-notes.el`).

December 18 Track 9 (Branch and tracking workflows) accepted: **64 / 100 points (64%)**.
Completed `magit-branch.el` parity across all five gates:
- Menus, scope & configure (`magit-branch`, `magit-branch-configure`, `magit-branch-direct-configure`): menu `'b'` hides `Configure branch` (`d u r p`) on detached HEAD and hides `B` when `magit-branch-direct-configure = false`; `b C`, detached-HEAD `:Magit magit-branch-configure`, `f`/`P`/`p` `C` on detached HEAD, and `C-u` / `:Magit!` prompt for a branch scope; single-call `git config --list --show-scope -z` renders live `<branch>` labels and `[...|global:...|fallback:...|default:...]` values with UTF-8 safe description truncation; cycling infixes (`r`/`p`/`R`/`P`/`am`/`ar`/`u`) stay open (`:transient t`) without double-refresh races, read/write `--local` (never broken by `--global`), support `C-u` validated direct read (`ReadVar`) and `C-u C-u` `--worktree` (gated on `extensions.worktreeConfig`), and `u` toggles unset immediately when upstream is set; fixed `menu_help('b')` (`X reset x delete`) and wired `effective_menu_arguments` for saved `-m`/`-r` defaults.
- Creation, checkout & tracking: two-step `magit-branch-read-upstream-first` (`t` validates start point immediately and defaults to stripped remote branch name; `fallback` validates non-rev answer 1 as branch name and preserves contextual start default; `false` asks name first with filtered `magit-branch-name-suggestions`), applied across `Create`, `CreateCheckout`, and `Orphan`; `magit-checkout` (`b b`) excludes current branch, includes `refs/tags`, and defaults to branch/commit at point or `@{-1}`; `magit-branch-checkout` (`b l`) checks out existing local branch on `<remote>/<branch>`, calls `adjust_upstream` and sets `pushRemote` in both remote and new-branch paths, and uses `--ignore-submodules` for dirty checks; `magit-branch-or-checkout` supports `stash@{N}` (rejecting empty `stash@{}`) and `adjust_upstream`; `magit-branch-prefer-remote-upstream` distinguishes valid branch names (exact match) from Emacs regexps and runs in `spinoff`/`spinout`/`b l`/`or-checkout`; `magit-branch-adjust-remote-upstream-alist` accepts local OR remote upstreams and Emacs regexps; `magit-checkout-remote-ref` auto-picks sole remote and lists full `ls-remote` refs (including `refs/pull/*`).
- Spinoff, reset, rename, delete, shelve & published: Visual-region `Vjbs`/`VjbS` (`FROM` commit) with upstream-ancestor guard (`merge-base --is-ancestor from tracked`), untracked-branch protection, unrelated-history safety, and dirty-spinout notification; `magit-branch-reset` (`b X`) fixed `(yes or no)` dirty-worktree confirmation (`ResetConfirmed` added to `slow`) and `C-u` `set-upstream` + `adjust_upstream`; `magit-branch-rename` two-step validation (`check-ref-format --branch`), `C-u` `-M` force, and `magit-branch-rename-push-target`; `magit-branch-delete` contextual default, `heads/`/`remotes/` ambiguity guard, `C-u` force (`DeleteCurrentForce`, `-D`, `--no-verify`), remote unmerged check, most-specific custom `remote.<r>.fetch` refspec resolution, background `After::DeleteRemoteFallback` sentinel, `magit-branch-maybe-delete-pr-remote`, and Visual-region multi-branch delete (excluding current branch, confirming merged local, `'noabort` local-tracking delete on remote `n`); contextual `shelve`/`unshelve` defaults; `magit-published-branches` checked via `merge-base --is-ancestor` + `edit-published` on `magit-edit-line-commit` (without duplicate `rebase-published` prompt or non-ancestor false positives).
- Independent Gate 5 review caught 7 Critical, 3 Security, 10 Important, 11 Minor, and 4 Test-Quality findings (C1 UTF-8 branch description truncation panic, C2 `Outcome::Done` double-refresh / duplicate `wip_commit` / `:transient t` reopen race, C3 `DeleteRemoteFallback` custom-refspec mismatch & synchronous UI `ls-remote`, C4 `magit_prefix`/`magit_reopen_menu`/`magit_visual_*`/`magit_branch_scope` state leaks, C5 `EditPublished` double-confirm / `magit-no-confirm` bypass / non-ancestor prompt, C6 `spinoff` default-config `prefer-remote-upstream` & upstream-ancestor guard, C7 `git config --` for `RemoteTagopt`, S1–S3 `--` argv hardening across `push`/`fetch`/`remote`/`config`/`for-each-ref`, I1–I10, M1–M11); all fixed and regression-tested across 4 tests in `src/session/tests/magit_t09_branch.rs`.
- Verification: 878 library tests passed (0 failed, 10 ignored), all 33 `magit-branch.el` rows in `docs/magit-scenarios.md` `exercised`/`configured` (0 `none`, 0 `default only`) and marked `done` in `docs/magit-parity.csv`, all 5 guard tests (`ui_map_is_current`, `key_map_is_current`, `menu_names_are_current`, `menu_levels_are_current`, `renders_match_upstream`) green, zero Clippy warnings in touched files.
- Next: Track 10 (Remotes, fetch, pull, push and refspecs: `magit-remote.el`, `magit-fetch.el`, `magit-pull.el`, `magit-push.el`).

December 17 Track 8 (Log, reflog, refs and revision inspection) accepted: **58 / 100 points (58%)**.
Completed `magit-log.el`, `magit-reflog.el`, `magit-refs.el`, and `magit-margin.el` parity across all five gates:
- Log, file log & shortlog (`magit-log.el`): full `'l'`/`'R'`/`'S'` menus and infixes (`--graph-lane-limit=` positive-int validation, mutual exclusions `=M`/`=m`, `/s`/`/d`, `-r`/`-g`, `--*-order` cycle recording, `magit-shortlog` `-g` `trailer:<header>` & bare `-w`), unlocked log/file-log/reflog/refs buffer reuse, `Kind::FileLog` full log parity (`+`/`=`/half-limit/`L g`/`C-c C-r`/`branches_at` via parsed `View::log_refs`, `Option<Vec<String>>` preserving explicitly cleared empty args, stripping stale `-- ` / `-L` from `'l'`, Visual-mode `Space m L` `-L start,end:file` guarded against Select mode and destructive Visual `Space`, `{index}`/`{worktree}` blob rev filtering, `magit-log-buffer-file-locked` honoring `L b` unlock and keeping `Action::Log` unlocked), `magit-log-merged` near-root & root commit support, `-n0`/`-n-1` unlimited handling, `magit-log-remove-graph-args` trailing-`=` normalization, `magit-log-show-signatures-limit` (`false`/numeric), `magit-log-revision-headers-format`, `magit-log-show-refname-after-summary`, `magit-log-auto-more` across Log/FileLog/Reflog/Stashes, `magit-log-select-show-usage` (`false`/`"echo-area"`/`"header-line"`/`"both"`), `magit-cherry` visitable `Head:`/`Upstream:` headers & `magit-cherry-margin`, and `magit-delete-shelved-branch`.
- Reflog (`magit-reflog.el`): `Kind::Reflog` wired through `refresh_view` (initializing `magit-reflog-margin`), `Option<Option<usize>>` `reflog_limit` seeded from `magit-reflog-limit` so `=` sets true unlimited (`Some(None)`, omitting `-n` and `"Type + to show more history"`, preserved across half-limit) while `+` restores default, `--date=unix` per-entry `row_stamps` with `splitn(6, '\x1f')`, and `+`/`=` bound in `magit-reflog-mode` & `magit-stashes-mode` (closing the final `gap:` rows in `docs/magit-key-map.md` -> 0 `gap:` rows repo-wide).
- Refs (`magit-refs.el`): all 10 `magit-refs-*` options (`show-commit-count`, `pad-commit-counts`, `show-remote-prefix`, `show-branch-descriptions`, `margin`, `margin-for-tags`, `primary-column-width`, `focus-column-width`, `filter-alist`, `visit-ref-behavior`), push-target ahead/behind and `[gone]` upstream indicators, safe `for-each-ref` option placement before `-- <prefix>` with strict `--merged`/`--no-merged`/`--contains`/`--sort` validation, `%(refname)` local-branch resolution immune to branch/tag name collisions, exact `View::remote_headings` tracking so `R`/`x` on `Remote <name>` headings defaults to that remote, `Repo::remote_split` in `VisitRef::Create` for slash-containing remote names, and non-commit blob/tree tag handling (no `…` indicator, `TAB` no-op).
- Margins (`magit-margin.el`): `magit-log-margin`, `magit-log-margin-show-committer-date`, `magit-reflog-margin`, `magit-refs-margin`, `magit-refs-margin-for-tags`, `magit-cherry-margin`, `magit-log-select-margin`, `margin::age` carry-up rounding & `unsigned_abs()` overflow safety, `install_magit` reloading stamps/shortstat when inheriting an open margin on buffer reuse, and hiding `'x'` shortstat outside Log/FileLog buffers.
- Independent Gate 5 review caught 5 Critical, 1 Security, 10 Important, 15 Minor, and 6 Test-Quality findings (C1 `reflog_limit` `=`, C2 Visual/Select `Space`, C3 `refresh_view` margin init in `FileLog`/`Reflog`, C4 `file_log_args` `Option<Vec<String>>`, C5 `{index}`/`{worktree}` blob rev, S1 `for-each-ref` arg order/allowlist, I1 `L b` unlock & `Action::Log` lock state, I2 inherited-margin stamp reload, I3 `remote_headings` `R`/`x` default, I4 branch/tag collision via `%(refname)`, I5 `FileLog` `-- `/` -L` stripping, I6 `branches_at` `origin/HEAD`/`refs/stash`, I7 `remote_split` in `VisitRef::Create`, I8 near-root `magit-log-merged`, I9 `-n <= 0` unlimited, I10 `Stashes` `auto-more`, plus M1–M15); all fixed and regression-tested across 4 tests in `src/session/tests/magit_t08_log.rs`.
- Verification: 874 library tests passed (0 failed, 10 ignored), all 120 ported `magit-log.el`/`magit-reflog.el`/`magit-refs.el`/`magit-margin.el` rows in `docs/magit-scenarios.md` `exercised`/`configured`/`key map` (0 `none`, 0 `default only`) and marked `done` in `docs/magit-parity.csv`, all 5 guard tests (`ui_map_is_current`, `key_map_is_current`, `menu_names_are_current`, `menu_levels_are_current`, `renders_match_upstream`) green, zero Clippy warnings in touched files.
- Next: Track 9 (Branch and tracking workflows: `magit-branch.el`).

December 17 Track 7 (History rewriting and conflicts) accepted: **52 / 100 points (52%)**.
Completed `magit-sequence.el`, `git-rebase.el`, `magit-merge.el`, and `magit-ediff.el` parity across all five gates:
- Cherry-pick, revert & sequencer (`magit-sequence.el`): `--mainline=` honored directly from menu `'x'`/`'v'` with strict positive-integer validation (`>= 1`), `v v` (`Op::RevertNoCommit`) and `A a` (`Op::Apply`) stripping `--edit`/`--no-edit`/`--ff` before `--no-commit`, `Op::Revert` running with `editor: true` whenever `--no-edit` is absent, Visual-mode multi-commit selection in Magit Log (`VjA` oldest-first cherry-pick, `Vj_` newest-first revert, `Vja` apply — acting directly without re-prompting), `cherry_move` preflight checks verifying reachability/containment for all commits, contiguity before mutation, root-commit refusal before branch creation, and stripping `--mainline=`/`--no-commit`, `NewBranchStartFirst` (`magit-branch-read-upstream-first`), strict idle `:Magit` commands (`StrictPick`/`StrictApply`/`StrictSpinoff`/`StrictRevert`/`StrictElsewhere`/`StrictSubset`/`StrictAmPatches`) refusing to silently abort/skip/continue active sequences, `ls-files --unmerged` check before continue, and status sequence sections (`MERGE_HEAD` octopus `heads.. --not HEAD`, `rebase-merge` `core.commentChar` + `fixup -c/-C` & `merge -c/-C` label preservation, `rebase-apply` `name-rev` heading & `rewritten` filtering, `am` patch OID resolution, and `sequencer/todo` `--no-commit` fallback).
- Rebase, `am` & `git-rebase-mode` (`magit-sequence.el`, `git-rebase.el`): `Op::SetPushRemote` (validating configured remotes with `--`), `Op::SubsetStart` (`log-select` + ancestor verification + `--root`), `Op::Autosquash` (`exact = t` rebasing `merge-base..HEAD` without rewriting upstream) & `Op::AutosquashBase` (`log-select` fallback including selected target), `Op::RemoveCommit` always confirming via `log-select`, `MergesInRange` 3-way `[c]ontinue/[s]elect other/[a]bort`, explicit `rebase-published` confirmation key, `After::RemoveFile` cleanup for `.git/fred-rebase-todo-*` temp files, `am` `--` pathspec on both `AmPatches`/`AmMaildir` and `+s` signoff key, all 25 `:Magit git-rebase-*` commands registered and wired (`TodoOp`, `Plan::external` `$GIT_SEQUENCE_EDITOR` attachment + recentf/save-place exclusion, `git-rebase-show-instructions`, `git-rebase-auto-advance` across single-line & Visual ops, `git-rebase-confirm-cancel` `"abort-rebase"`, `core.commentChar`, `C-k` restricted to valid rebase action lines, `label` `# trailer` preservation, `line_commit_with_cc` for commented picks & rejecting `merge <hex-label>`, `git-rebase-show-or-scroll-up`/`-down` scrolling open commit windows, validated single-commit `git-rebase-insert` clamped to `todo_end`, `b`/`break`/`noop` & commented `merge -c/-C` toggle, and `<C-c>` priority over `smerge::key`).
- Merge & Ediff (`magit-merge.el`, `magit-ediff.el`): `Next::Draft(Vec<u8>, Vec<String>)` preserving `--gpg-sign*`/`--signoff` into `magit-merge-editmsg`, strict `:Magit magit-merge-plain`/`magit-merge-absorb`, `Preview` `"Already up to date"`, `Absorb` PR `[#<pr>]` message with `into <current>` on non-main branches & `AbsorbMain` typed `"yes"`, `Dissolve` detached editor, `magit-checkout-stage` placed behind the busy-job guard with file prompt fallback, `[o]urs/[t]heirs/[c]onflict`, `DU`/`UD`/`UA`/`AU` `git rm` handling, and automatic `After::Git(["add", "-u", ...])` staging; `ediff` split into `ResolveRest`/`ResolveAll` (`mergetool.hideResolved=false`), `'V'` `--tool=` isolated to `mergetool`, `ShowCommit` rev validation & dynamic empty-tree root-commit diff, two-step `Compare` running immediately on `A..B`, `--end-of-options` + literal pathspecs allowing leading-`-` filenames, and `EdiffDwim` covering conflict hunks, diff ranges, stashes, commits, and untracked fallback; `effective_menu_arguments()` + `<Esc>` cancel resetting unsaved one-shot menu toggles.
- Independent Gate 5 review caught 7 Critical, 2 Security, 13 Important, 4 Minor, and 10 Test-Quality findings (`Autosquash` `exact = t`, `cherry_move` non-contiguous & pre-mutation root checks, Visual Log commit selection & revert ordering, `magit-checkout-stage` auto-stage / delete-modify / busy guard, `rebase-published` key for `RewordCommit`/`RemoveCommit`, `<Esc>` menu-toggle reset, `--end-of-options`/`--`/remote validation, `After::RemoveFile` temp-todo cleanup, `C-k` comment safety, `label # trailer`, `line_commit_with_cc` & `merge <label>`, external `RebaseFinish` error recovery, `cherry_move` `--mainline=` filter, `Mainline("00")`, `Revert` editor default, `SubsetStart` ancestor check, `RebaseScrollCommit` window scrolling, non-main PR absorb message, `ShowCommit`/`Compare`/`EdiffDwim` fixes, `w` `+s`, `status.rs` `fixup -c/-C` & `rebase-apply` `name-rev`, `git-rebase-insert` range rejection & `todo_end` clamp); all fixed and regression-tested across 5 tests in `src/session/tests/magit_t07_sequence.rs`.
- Verification: 870 library tests passed (0 failed, 10 ignored), all 114 ported `magit-sequence.el`/`git-rebase.el`/`magit-merge.el`/`magit-ediff.el` rows in `docs/magit-scenarios.md` `exercised`/`configured`/`key map` (0 `none`, 0 `default only`) and marked `done` in `docs/magit-parity.csv` (`transient:magit-rebase:--preserve-merges` marked `n/a` — removed in Git 2.33+), all 5 guard tests (`ui_map_is_current`, `key_map_is_current`, `menu_names_are_current`, `menu_levels_are_current`, `renders_match_upstream`) green, zero Clippy warnings in touched files.
- Next: Track 8 (Log, reflog, refs and revision inspection: `magit-log.el`, `magit-reflog.el`, `magit-refs.el`, `magit-margin.el`).

December 10 Track 5 (Commit and message editing) accepted: **43 / 100 points (43%)**.
Completed `magit-commit.el` and `git-commit.el` parity across all five gates:
- Commit workflows (`magit-commit.el`): full `commit_ready` pre-checks (`MERGE_MSG` unresolved-conflict refusal and `MergeUnstaged` prompt before staged check, `rebase-merge` `RebaseContinue`, 4-mode `magit-commit-ask-to-stage` including `"verbose"` unstaged diff split), `-C`/`-c` (`--reuse-message=`/`--reedit-message=`) defaulting to commit-at-point/`ORIG_HEAD`, verified via `--end-of-options` OID resolution and preserved across `DraftAll`/`DraftMergeUnstaged` (with author/date preservation on `-c`), `commit.template`/`MERGE_MSG`/`SQUASH_MSG` seeding (and re-seeding 0-byte amend/reword drafts for the same HEAD), `magit-commit-show-diff` side split (`magit-commit-diff-inhibit-same-window`, unborn-HEAD `--all` fallback, preserved on failed validation), `magit-commit-extend`/`amend`/`reword` with `magit-published-branches` (`amend-published` confirm, preserving `--all` across `ExtendPublished`), `magit-commit-extend-override-date` & `magit-commit-reword-override-date`, fixup/squash/alter/augment/revise/instant-fixup/instant-squash (`magit-commit-squash-confirm`, non-ancestor `[c]/[s]/[a]`, published/merges guards), `reshelve`/`reshelve-since` (including root commit & `refs/heads/` ref update), `absorb`/`autofixup`/`absorb-modules` (safe executable-bit `git_exec_exists` pre-check before `log-select`, `rebase-published` confirm, literal pathspec & verified OID), `magit-commit-add-log` reusing open drafts and clearing `pending_add_log` on failure/abort, and `magit-diff-while-committing` (repo-scoped draft lookup, root/amend/`rebase-merge` toggles, no-alternative notification).
- Message editing (`git-commit.el`): all 10 self/other trailers (including menu `'&'` `C-i`/Tab for `Suggested-by`), blank-summary preservation on empty & trailer-only drafts, strict `"Name <email>"` validation, independent `ident()` name/email env/config resolution, GNU & plain changelog insertion (preferring inline diff), message ring (`git-commit-use-local-message-ring`, auto-save on finish/abort/edit-replace, blank line before comments, wrapping forward/backward search), `magit-pop-revision-stack` (`--end-of-options`, stack preserved on error, `core.commentChar`-aware), `git-commit-finish-query-functions` / `git-commit-style-convention-checks` / `git-commit-summary-max-length` / `NOTES_EDITMSG` bypass, single-pass `git-commit-mode` font-lock highlighting (summary precedence, `[keyword]`, overlong tail, line 2, custom `git-commit-trailers`, `core.commentChar`, inline diff), `commit.cleanup` (`verbatim`/`whitespace`/`scissors`/`strip`) & `core.commentChar=auto`, `global-git-commit-mode` (linked worktree discovery, `commit_external` tracking, clean swap removal on `C-c C-k` `exit_code = 1`, `git-commit-post-finish-hook` vs `magit-post-commit-hook` gating, non-destructive `:Magit git-commit-mode` abort/finish on normal files), and 6 newly registered `:Magit git-commit-*` commands.
- Independent Gate 5 review caught 8 Critical, 3 Security, 12 Important, 10 Minor, and 5 Test-Quality findings (`app.rs` swap cleanup on `exit_code = 1`, `-C`/`-c` preservation & OID validation, `ExtendPublished` `--all` loss, `CommitAbort` diff-buffer & normal-file safety, canonical `magit_drafts` keys, `pending_add_log` leaks, `MERGE_MSG` check ordering, `commit_diff_win` premature close & unborn HEAD, `git_exec_exists` CWD/exec-bit checks, `absorb_modules` OID/pathspec hardening, `pop_revision_stack` `--end-of-options`/peek, `core.commentChar` in render/strip/stack, hook gating on `-C`/`r f`/external editor, `AskToStage::Verbose`, tool pre-checks, `replace_message_body` blank line & wrap search, re-amend 0-byte re-seeding, linked worktree detection, independent `ident()`, 2nd trailer & `commit.cleanup=verbatim`, root `reshelve_since`); all fixed and regression-tested across 4 tests in `src/session/tests/magit_t05_commit.rs`.
- Verification: 865 library tests passed (0 failed, 10 ignored), all 65 ported `magit-commit.el`/`git-commit.el` rows in `docs/magit-scenarios.md` `exercised`/`configured` (0 `none`, 0 `default only`) and marked `done` in `docs/magit-parity.csv`, all 5 guard tests (`ui_map_is_current`, `key_map_is_current`, `menu_names_are_current`, `menu_levels_are_current`, `renders_match_upstream`) green, zero Clippy warnings in touched files.
- Next: Track 7 (History rewriting and conflicts: `magit-sequence.el`, `git-rebase.el`, `magit-merge.el`, `magit-ediff.el`).

December 9 Track 4 (Diff, staging, discard, reset and blobs) accepted: **35 / 100 points (35%)**.
Completed `magit-apply.el`, `magit-diff.el`, `magit-reset.el`, and `magit-files.el` parity across all five gates:
- Apply & region operations: Visual-mode sub-hunk (`hunk_region_patch`), multi-hunk (`apply_hunks`), and multi-file staging/unstaging/discarding/reversing in both Status and Diff (`d u`/`d s`) buffers, partial reverse of newly added files (`--- /dev/null`), `diff.suppressBlankEmpty` blank-line preservation, staged discard with `--reject` preserving unstaged edits, `magit-reverse-atomically`, `magit-unstage-committed`, `magit-delete-by-moving-to-trash`, `magit-post-stage-hook`/`magit-post-unstage-hook` (fired only on actual stage/unstage/intent operations), `a` on Status files/hunks, `s`/`u` on `status@module`, and CRLF-preserving `C-c ^` smerge resolution across file buffers, expanded `UU` Status conflicts, and Diff buffers.
- Diff & revision inspection: all 18 `d`/`D` infixes (`-M`/`-C` percentage validation, `-U` integer validation, `-m` `--color-moved`, `=w` `--color-moved-ws=no`, multi-file comma/space `-- ` filters, `D`/`R` preserving buffer args regardless of `magit-prefix-use-buffer-arguments`), `+`/`=`/`~` context adjustment across all Magit section modes honoring `git config diff.context` and `Target::Paths`, `M-Tab` 3-state diff cycle (and 2-state collapse on hunkless mode-only diffs), unified `Kind::Patch` for `d c` with all revision headers/related-refs/fill/notes/dedicated-buffer/follow-filter options, `magit-revision-jump` (`h`/`m`/`n`/`s`/`d`/`gd` including `{old => new}` brace renames and deleted files), `magit-diff-while-committing` toggling amend (including root commits via empty tree), `magit-diff-buffer-file` auto-saving dirty buffers & `{index}` blobs, `magit-diff-paint-whitespace` (`status` vs `uncommitted`), `magit-diff-highlight-indentation`, `magit-diff-hide-trailing-cr-characters`, and unified `visit_offset`/`magit-diff-visit-prefer-worktree`/`magit-diff-visit-previous-blob`.
- Reset & files/blobs: `magit-reset-*` saving `HEAD`'s message to the commit-message ring when resetting to `HEAD~` (including annotated tags via `^{commit}`), `X i HEAD` firing `magit-post-unstage-hook`, `Op::Worktree` atomic temp-index RAII cleanup, rename-aware `blob::restore_line`, `magit-update-index` safe 3-arg `--cacheinfo` + `--path=` clearing `buf.modified`, `magit-bury-buffer` closing blob buffers, `FileOp::Checkout` rejecting pseudo-revs, and Status `R`/`X` defaulting to file at point.
- Closed all 6 Track 4 `gap:` notes in `docs/magit-key-map.md` (and removed 2 stale Track 2 notes); registered 16 missing `:Magit` command names.
- Independent Gate 5 review caught 7 Critical, 14 Important, 9 Minor, 1 Security, and 8 Test-Quality findings (hook gating on refresh/intent, trailing empty line in `diff_patch_at`/`verified_hunk_region_patch`, Visual/Normal `s`/`u`/`x` in `d u`/`d s`, `<Tab>` conflict expansion & `raw_text` smerge, `visit_offset` 0-length insertion, file-filter scoped section ops, UTF-8-safe newline counts & empty-slice smerge guard, porcelain v2 `y == b'.'` staged discard, CRLF preservation, `--follow` rename `restore_line`, `O::StageIgnored` vs `O::DeleteDir` prompts, live `repo.status()` on `S`/`U`, brace-rename `stat_or_diff`, root-commit amend diff, dirty/index `DiffBufferFile`, `Target::Paths` options, hunkless `M-Tab`, safe `UpdateIndex` `--cacheinfo`, Status `file_action` default, literal `EdiffStage` pathspec); all fixed and regression-tested across 7 tests in `src/session/tests/magit_t04_diff.rs`.
- Verification: 861 library tests passed (0 failed, 10 ignored), all 128 ported `magit-apply.el`/`magit-diff.el`/`magit-reset.el`/`magit-files.el` rows in `docs/magit-scenarios.md` `exercised`/`configured` (0 `none`, 0 `default only`) and marked `done` in `docs/magit-parity.csv`, all 5 guard tests (`ui_map_is_current`, `key_map_is_current`, `menu_names_are_current`, `menu_levels_are_current`, `renders_match_upstream`) green, zero Clippy warnings in touched files.
- Next: Track 5 (Commit and message editing: `magit-commit.el`, `git-commit.el`).

December 9 Track 3 (Status and refresh) accepted: **25 / 100 points (25%)**.
Completed `magit-status.el` parity across all five gates:
- Configurable `magit-status-headers-hook` (error `GitError!` opening process buffer on `<Enter>`, `Filter!` showing `-- <file>` / `--ignore-submodules` / `diff.ignoreSubmodules`, `Head:`/`Merge:`/`Rebase:`/`Push:` with `magit-status-show-hashes-in-headers`, `Tags:`, `User:`, `Repo:` with canonicalized `~/` home abbreviation, `Remote:` honoring `magit.primaryRemote`/upstream/origin while skipping `.`).
- Configurable `magit-status-sections-hook` with on-demand optional file sections (`Tracked files`, `Ignored files` with `x` discard support, `Assume unchanged files`, `Skip-worktree files`), distinct `Section::Recent`, `-- <file>` filtering, `magit-status-file-list-limit`, `magit-section-show-child-count`, and full `magit-status-jump` (`j` / `Space m j` + individual `magit-jump-to-*` commands).
- `magit-status-here` (saving repo buffers and forcing hunk-level `goto_file_position` with upstream unstaged/staged `+` > context > past-last-hunk > file priority bounded to the file's section), `magit-status-quick` (bound on dispatch `J`, showing existing status without refreshing while preserving `dirty`), `magit-parent-status` (reusing open parent status buffer), `magit-status-initial-section` (`[1]` jumping past headers to the 1st section, `false` staying on row 0, honoring `magit-section-initial-visibility-alist`), and `magit-init` Tab/BackTab directory completion (`~`, relative/absolute, symlinks) opening via `View::new_status`.
- Status buffer arguments (`magit-status-use-buffer-arguments` `always`/`selected`/`current`/`never`), `D`/`R`/`L` diff and log argument refresh inside Status (including `--unidiff-zero` for `-U0` hunk apply and passing `status_log_args` to all status log sections), `magit-status-margin` stamps loaded for collapsed log/stash sections on open, and repo-local `git config --local status.showUntrackedFiles` precedence over `magit-status-show-untracked-files`.
- Independent Gate 5 review caught 5 Critical, 7 Important, and 6 Minor findings (Status `L`/`R` & `status_log_args`, `-U0`/`-w` hunk staging, `goto_file_position` folded-hunk overshoot & priority, `InitDir` constructor, `diff.ignoreSubmodules`, `Section::Recent` collision, optional section `<Tab>`/`x` guards, `[1]` initial-section indexing, repo-scoped `last_git_error`, menu seeding vs Status `D`/`R`, `status.showUntrackedFiles` falsy booleans, `Remote: .`, `StatusQuick` dirty state, `ParentStatus` reuse, `InitDir` `~<Tab>`/symlinks, `Repo:` canonical home, multi-file `-- ` filters); all 18 fixed and regression-tested across 5 tests in `src/session/tests/magit_t03_status.rs`.
- Verification: 854 library tests passed (0 failed, 10 ignored), all 21 ported `magit-status.el` rows in `docs/magit-scenarios.md` `exercised`/`configured` (0 `none`, 0 `default only`) and marked `done` in `docs/magit-parity.csv`, all 5 guard tests (`ui_map_is_current`, `key_map_is_current`, `menu_names_are_current`, `menu_levels_are_current`, `renders_match_upstream`) green, zero Clippy warnings in touched files.
- Next: Track 4 (Diff, staging, discard, reset and blobs: `magit-diff.el`, `magit-apply.el`, `magit-reset.el`, `magit-files.el`).

December 8 Track 2 (Transient menus and section framework) accepted: **18 / 100 points (18%)**.
Completed `magit-section.el`, `magit-mode.el`, and transient framework parity across all five gates:
- Transient prefix & per-suffix levels (`C-x l` prefix 1–7, suffix 0–7 including 0=disable and one-shot `<key> <level>`, persisted to `transient-levels`, preserving unsaved menu edits), suffix help (`C-h <key>` showing upstream command/option name and level, `C-h C-h` menu help, `C-h Esc` cancel), and menu argument history (`M-p`/`M-n` and `C-x p`/`C-x n` stepping with `wants_alt` and empty-arg history support).
- `evil-collection-magit-toggle-text-mode` (`C-t` and `\` across all 24 section modes, bypassing Magit keys including Visual `x`, while keeping `magit-repolist-mode`/`magit-submodule-list-mode` excluded).
- Section folding & visibility: hunk-level folding in Status (`closed_hunks`) and Diff/Patch/StashPatch (`diff_closed_hunks` + `diff::wash_with_hunks` + `diff::file_sections` covering `--cc`/`--combined`/`copy to`/`rename to`/quoted headers), 3-state `magit-section-cycle` (`C-Tab`) and `magit-section-cycle-global` (`S-Tab`), `magit-section-show-headings` (`Fold::ShowHeadings`), 4-level folding (`1`–`4` local, `M-1`–`M-4` global), cursor relocation to `@@`/file headings on fold, `magit-section-visibility-indicators` across status/diffs/hunks/bisect/refs, and collapsible `BisectLog` items (`Extra::bisect_log`, `RowAction::BisectItem`).
- Mode options & buffer locking: full `always`/`selected`/`current`/`never` support for `magit-prefix-use-buffer-arguments` and `magit-direct-use-buffer-arguments` (stripping file limits and `--cached`, preferring unlocked/most-recent matching buffer, wired into direct commit/stash/diff visits), live `magit-save-repository-buffers` and `magit-refresh-verbose` reading, `magit-refresh-status-buffer`, pre/post refresh hooks, and `install_magit` locked-buffer slots preserving `-- <file>` filters with collision-free synthetic paths.
- Independent Gate 5 review caught 2 Critical, 3 Important, and 3 Minor findings (fresh-menu seeding clobbering `ReadOption`/`C-x l`, locked-buffer file-filter slot collision, `-- <file>`/`--cached` leak, direct-args coverage for commits/diffs, Diff/Status folding edge cases, `Refs`/empty `BisectItem` indicators, `M-p`/`M-n` & history edge cases, vacuous test checks); all fixed and regression-tested across 6 tests in `src/session/tests/magit_t02_menus.rs`.
- Verification: 848 library tests passed (0 failed, 10 ignored), all 56 ported `magit-section.el`/`magit-mode.el` rows in `docs/magit-scenarios.md` `exercised`/`configured`/`key map` (0 `none`, 0 `default only`) and marked `done` in `docs/magit-parity.csv`, all 5 guard tests (`ui_map_is_current`, `key_map_is_current`, `menu_names_are_current`, `menu_levels_are_current`, `renders_match_upstream`) green, zero Clippy warnings in touched files.
- Next: Track 3 (Status and refresh, `magit-status.el`).

December 8 Track 6 (Stash and snapshots) accepted: **11 / 100 points (11%)**.
Completed `magit-stash.el` parity across all five gates:
- Plumbing `save_stash` for every stash and snapshot variant (`z`/`i`/`w`/`x`/`Z`/`I`/`W`), CAS `update-ref`, `--binary` staged reverse apply, and `magit-stash-both` merge-in-progress y/n guard.
- Read-stash prompts (`Apply`/`Pop`/`Drop`/`Branch`/`BranchHere`/`FormatPatch`/`Show`) working from any buffer with OID stale-selection guards, single-drop `Deleted refs/stash@{N} (was SHORT)` (no yes/no prompt), Visual-region multi-stash drop (`drop-stashes` confirm, reverse order), `magit-stash-clear` section ref & slow-confirm, and `magit-stash-branch-here` `adjust_upstream`.
- Full `magit-stash--apply-1` fallback (`--index` -> plain apply -> interactive `[s]` stage + `--3way` / `[r]` `--reject` / `[c]` cancel, respecting `magit-no-confirm` `stash-apply-3way`, with literal pathspecs and ignored-file conflict checks).
- `magit-stash-list` (`Stashes` child-count option, `AUTOSTASH` in status and stashes list, `magit-stashes-margin` loaded on open, `Enter` on `Stashes` heading), `magit-stash-show` (`Stash@{N} subject`, diff args with `--stat` stripped, `+`/`=`/`~` context, `D` refresh/file-filter, single unlocked buffer reuse, hunk `a`/`-` and `S-Enter` blob visit across `Unstaged`/`Staged`/`Untracked files`).
- Independent Gate 5 review caught 10 Critical/Important + 2 follow-up edge cases (literal pathspecs, `diff_visit` raw-line indexing, `diff::wash`/`hunk_patch` stash section boundaries, hunk vs stash keys, `StashPush` save-buffers, `AUTOSTASH` handling, buffer reuse, `auto_revert_buffers`/refresh ordering); all fixed and regression-tested in `src/session/tests/magit_t06_stash.rs`.
- Verification: 842 library tests passed (0 failed, 10 ignored), all 26 ported `magit-stash.el` rows in `docs/magit-scenarios.md` `exercised`/`configured` and marked `done` in `docs/magit-parity.csv`, `ui_map_is_current`/`key_map_is_current`/`menu_names_are_current`/`menu_levels_are_current`/`renders_match_upstream` green, zero Clippy warnings in touched files.
- Next: Track 2 (Transient menus and section framework).

November 9 GUI-polish batch: implemented semantic row/mark hints, native bands,
badges/chips/hunk boxes, transient styling/animation and pad-only folding.
See [execution results](superpowers/plans/2026-11-08-magit-gui-polish.md).
767 library tests and 135 Swift checks pass, including the follow-up leader-menu
slide-up animation; release app built and installed. The leader overlay is a
separate frame layer, leaving buffer text stationary and TUI rendering unchanged.
No new full-family acceptance: **5/100 remains unchanged**. This side task's
remaining queue is independent review; commit-row ref chips remain deferred.
The implementation commit excludes pre-existing chat/native-menu changes;
its isolated staged snapshot passes 763 library tests (10 ignored), the Swift
build, and all 135 Swift checks.
Then resume track 2 below. GUI integration padding assertions and the unrelated
chat Clippy warning are recorded in the execution results, not counted as passing.

The baseline is accepted (5/5). Next: per-track acceptance in roadmap order,
starting with track 2 (menus and sections) and track 3 (status). For each
track, close its "gap:" notes (docs/magit-key-map.md), its "none" and
"default only" rows in docs/magit-scenarios.md (options are now testable per
test with options::set_for_test), then an independent review. Keep
incomplete command behavior and safety/recovery gaps open; command-name
coverage alone does not close a family.

At every implementation commit, update the command ledger and this queue. Report
the same score even when useful partial functionality lands but no acceptance
row closes. Never describe a batch passing tests as overall full parity.

Evidence: [source ledger](magit-parity.csv), [scope and continuation notes](magit-port-notes.md).

October 4 checkpoint: worktree-only stash and three snapshot commands now have
source plumbing, menus and regression coverage. Full suite: 385 passed / 18
ignored; format/diff checks, Clippy and release build passed. Independent review
found two Important defects; both were reproduced and fixed. The stash row
remains partial, so the accepted score remains 2%. Next: generated-command and
companion inventory, full menu/section map, and acceptance scenario matrix.

October 4 source/binding checkpoint: a clean Emacs process loaded the pinned
checkout and captured 773 commands, 237 options, 51 transient prefixes, 565 menu
entries, 53 keymaps and 25 modes. Provenance and representative generated/menu
entries were checked; the generated-command/companion-mode inventory point is
accepted. Score: 3%. Context-created dynamic layouts and version/platform
branches remain a declared inventory limit and require source review in the UI
mapping gate. This credit covers discovery, not implemented functionality.

The user's exact leader contract is [recorded here](magit-user-bindings.md).
b/c/r now route to branch/commit/revert menus, R is a nonconflicting rebase
entry, and B is reserved for unported blame. Stash-view k again moves up; x/d
request a confirmed drop. Next: complete the Fred UI mapping and acceptance
scenario matrix, prioritizing B/L/d/i and menu semantics for network/log entries.

October 4 continuation: resumed after the integration stop. File history and a
partial log prefix are now in progress: Space m L, log l/h, follow-renames,
filtered refresh and commit inspection/return. This is a cross-track UI mapping
prerequisite, not acceptance of the log family or either open baseline gate.
Score remains 3%. Next finish source-linked UI mapping and acceptance scenarios;
continue missing B/d/i and full log/network menu semantics. The file-log gaps
include region tracing, revision/blob context and inherited arguments/settings.

October 4 network checkpoint: committed the file-log slice (625f834) after
fixing two failing tests. Space m p/P/f are now source-style push/pull/fetch
menus with upstream argument switches and configured/elsewhere/other/refspec/
tag suffixes ([scenarios](magit-network-acceptance.md)). Row 10 remains partial
(remote editing, refspec configuration, completion, prefix-arg variants, hidden
levels, dynamic descriptions), so the accepted score stays 3%. Ledger: 80
partial / 693 missing commands. Next: d diff menu, i init, B blame, then the
UI map and acceptance-matrix baseline gates.

October 4 diff checkpoint (worktree /Users/guy/github/fred-magit): Space m d
is a source-style diff menu with ten arguments, d/r/p/u/s/w/c/t suffixes,
seeded defaults and buffer-argument seeding ([scenarios](magit-diff-acceptance.md)).
Pull -r and diff choices now share one cycling Choice option; prompts are a
generic Ask chain. Row 4 stays partial, so the score remains 3%. Ledger: 94
partial / 679 missing commands. Next: i init, B blame, then baseline gates.

October 4 init checkpoint: Space m i follows magit-status.el:252-277 (directory
prompt, nested/reinitialize confirmation, status afterwards), tested by
magit_init_creates_repository_and_confirms_nesting. Score remains 3%; ledger
95 partial / 678 missing. Next: B blame, reviewed together with init.

October 4 blame checkpoint: Space m B ports blame-addition/echo with Fred
gutter adaptations of the three default styles ([scenarios](magit-blame-acceptance.md)).
Every user-binding key now opens its source menu or workflow. Row 12 stays
partial (blob buffers, bisect), so the score remains 3%. Next: revision/blob
buffers (unblocks removal/reverse/recursive blame and the open file-log gap),
then the full UI map and acceptance-matrix baseline gates.

October 4 blob checkpoint: revision/blob buffers, blob navigation, find-file,
file dispatch (Space m F) and removal/reverse/recursive blame
([scenarios](magit-files-acceptance.md)). Ledger 120 partial / 653 missing;
score remains 3%. Next: file actions in the file dispatch, then status
sections and the remaining families in ledger order.

October 4 status checkpoint: status headers, stash and log sections and the
user's evil-collection jumpers ([scenarios](magit-status-acceptance.md)); file
action safety re-review fixes. Ledger 134 partial / 639 missing commands, 5
options partial (defaults) / 232 missing. Score remains 3%.

October 4 branch checkpoint: Space m b uses upstream keys b/l/c/s/n/S/m/x/k
([scenarios](magit-branch-acceptance.md)); status review fixes applied.
Ledger 139 partial / 634 missing commands. Score remains 3%.

October 4 merge checkpoint: Space m M ports magit-merge
([scenarios](magit-merge-acceptance.md)); tag review fixes. Ledger 156
partial / 617 missing commands. Score remains 3%.

October 4 reset checkpoint: Space m X ports magit-reset
([scenarios](magit-reset-acceptance.md)); merge review fixes. Ledger 163
partial / 610 missing commands. Score remains 3%.

October 4 remote checkpoint: Space m M ports magit-remote; Space m m is merge
as in magit-dispatch ([scenarios](magit-remote-acceptance.md)); reset review
fixes. Ledger 170 partial / 603 missing commands. Score remains 3%.

October 4 rebase checkpoint: Space m R ports magit-rebase with interactive
todo editing ([scenarios](magit-rebase-acceptance.md)); Git can now use Fred as
its editor in the terminal (GitInvocation.editor); cherry-pick review fixes.
Ledger 199 partial / 574 missing commands. Score remains 3%. Next: transient
popup rendering (user request), then stash variants and the commit menu.

October 4 transient checkpoint (user request): Magit menus now render as a
transient popup above the status line — argument groups first with switches
highlighted when on and choice values inline, then action groups in columns
(ui::render::transient_lines; test magit_menus_render_as_transient_popups).
Row 2 remains open: dynamic descriptions, inapt/hidden suffixes and levels,
set/save of arguments, help, and free-form option values.

October 4 log checkpoint: Space m l ports magit-log's argument groups and
suffixes (o other, u related, L/b/a/R, B/T matching, m merged without
git-when-merged) with --graph/--decorate rendering, = and + commit limits in
log buffers ([scenarios](magit-log-acceptance.md)). Menus now read free-form
option values (transient-option): pressing a set option unsets it. `l l` from
a plain file buffer no longer filters to that file (upstream); Space m L does.
Bisect (Space m G) and worktree/stash review fixes landed in 2ee8bdd.
Ledger 277 partial / 496 missing commands. Score remains 3%.

October 4 shortlog/cherry checkpoint: Space m l s (shortlog menu), Space m Y
(cherry), C-c C-n in logs; log review fixes (--reverse drops --graph, patch
text is never parsed as a commit, typed option values survive in a log
buffer's menu, + without a limit sets 256 and 0 means none). Ledger 288
partial / 485 missing commands. Score remains 3%.

October 4 submodule checkpoint: Space m o ports magit-submodule (add,
register, populate, update, sync, unpopulate, remove with dirty-module
safety, list and visit) ([scenarios](magit-submodule-acceptance.md)). Ledger
305 partial / 468 missing commands. Score remains 3%.

October 4 subtree checkpoint: Space m O ports magit-subtree (import add/add
commit/merge/pull, export push/split) with its options; prefixes must lie
inside the repository ([scenarios](magit-subtree-acceptance.md)). Ledger 322
partial / 451 missing commands. Score remains 3%.

October 4 patch checkpoint: Space m W ports magit-patch (create with its
mail/patch/diff arguments, apply, save, request-pull) and magit-am (apply
patches/maildir; continue, skip, abort while applying)
([scenarios](magit-patch-acceptance.md)). Submodule review fixes (33938d6).
Ledger 360 partial / 413 missing commands. Score remains 3%.

October 4 bundle/clone checkpoint: Space m & ports magit-bundle (tracked
bundles keep upstream's tag format, so Emacs and Fred share them) and Space m
C ports magit-clone (dispatch C; the duplicate commit binding moved to c
only). ([scenarios](magit-bundle-clone-acceptance.md)). Ledger 391 partial /
382 missing commands. Score remains 3%.

October 4 refs checkpoint: Space m y ports magit-show-refs (branch
description, local branches with upstream tracking, remotes with their urls,
tags with messages, focus column and commit counts, for-each-ref filters)
([scenarios](magit-refs-acceptance.md)); patch review fixes (bbd1264). Ledger
403 partial / 370 missing commands. Score remains 3%.

October 4 ignore checkpoint: Space m I ports magit-gitignore (toplevel,
subdirectory, private, global rules; skip-worktree and assume-unchanged) and
Space m > ports magit-sparse-checkout ([scenarios](magit-ignore-acceptance.md)).
Ledger 419 partial / 354 missing commands. Score remains 3%.

October 4 commit-menu checkpoint: Space m c gains -v (seeded), -A, -D, -S,
-C reuse (commit at once) and -c reedit (draft from that message), d
reshelve, R reword past, x autofixup and X absorb modules. Ledger 430
partial / 343 missing commands. Score remains 3%.

October 4 diff-refresh checkpoint: Space m D ports magit-diff-refresh (shared
arguments, g, switch range type, flip revisions); the diff menus gain -D -U
-C -H -R =m =w; = + ~ change a diff buffer's context; bundle, clone, ignore
and refs review fixes (9f79b8a; clone now runs in the terminal). Ledger 446
partial / 327 missing commands. Score remains 3%.

October 4 diff-visit checkpoint: Enter on a line of a diff, commit or stash
buffer visits the blob at that revision (old side for removed lines) or the
worktree file at that line; C-j visits the worktree file. Diffs use fixed
a/ b/ prefixes so diff.noprefix cannot break this. Ledger 452 partial / 321
missing commands. Score remains 3%.

October 4 file-diff checkpoint: Space m F d ports magit-diff-buffer-file, C-c
C-d in a draft ports magit-diff-while-committing, and the diff menus gain the
-- file limit. Ledger 455 partial / 318 missing commands. Score remains 3%.

October 4 sequence-arguments checkpoint: rebase gains -f, -x, -S, +s;
cherry-pick and revert gain -m, -S, +s; a test now keeps every menu's keys
unique; ledger rows for switches already present are recorded. Ledger 474
partial / 299 missing commands. Score remains 3%.

October 4 configure checkpoint: Space m b gains o orphan, w/W worktrees, C
configure (branch and repository variables), h/H shelve; the remote menu
gains C configure (remote variables) and z unshallow. Variables cycle or
prompt and report their new value; the menu does not yet show live values.
Ledger 494 partial / 279 missing commands. Score remains 3%.

October 4 apply checkpoint: status buffers gain x discard, - reverse, S stage
all modified and U unstage all (evil-collection keys), each confirmed as
upstream's magit-confirm defaults. Ledger 498 partial / 275 missing
commands. Score remains 3%.

October 4 todo-buffer checkpoint: the rebase todo buffer gains upstream's
overriding keys (c w m S F A b z l t y M M, M t, Enter/SPC show commit); u
stays undo as evil-collection binds it; commit/diff review fixes (10eb821).
Ledger 512 partial / 261 missing commands. Score remains 3%.

October 4 section checkpoint: Magit buffers gain evil-collection's section
movement (C-j C-k, gj gk ] [ M-j M-k, gh) and folds (za zo zc zO zC z1-z4
zr); z is a prefix in Magit buffers since Fred's Vim has no z commands.
Ledger 526 partial / 247 missing commands. Score remains 3%.

October 4 commit-message checkpoint: drafts gain git-commit's trailer keys
(C-c C-s C-a C-m C-r C-t C-o C-p M-i, C-c C-i any trailer) via git
interpret-trailers, and message history (M-k/gk, M-j/gj). Fix: Ctrl/Alt
section movement keys never matched (Key::char is None with modifiers); C-j
in diff buffers visits the worktree file. Ledger 539 partial / 234 missing
commands. Score remains 3%.

October 4 discard-safety checkpoint: discard follows upstream's per-status
table and never deletes or overwrites work it did not show (review fixes);
todo buffer text-mode toggle; hunks are single sections for movement; levels
1-4 / M-1..M-4 replace the z fold keys, which evil-collection leaves off by
default (the user's config keeps defaults); ys/yb/yr and gR.

October 4 arguments checkpoint: fetch -u/C, pull -A/f/F/C, push -o/C, merge
-X -b -w -A -S +s, tag -u, bisect =o =n, and the stash push menu (z P).
Ledger 571 partial / 202 missing commands. Score remains 3%.

October 4 M-x checkpoint: `:Magit NAME` runs upstream commands by name (the
Fred equivalent of M-x for commands upstream leaves unbound): menus, common
suffixes, fetch-all-prune/no-prune, push-implicitly, refresh-all and section
levels. Ledger 575 partial / 198 missing commands. Score remains 3%.

October 4 run checkpoint: magit-run (!) and magit-git-command (| and Q) run
git subcommands in the terminal; o resets quickly (mixed); x on a conflicted
file checks out a side (magit-checkout-stage); remote set/unset-head by name;
M-w copies a blame chunk's hash. Ledger 585 partial / 188 missing commands.
Score remains 3%.

October 4 file-dispatch checkpoint: F t traces the definition at point (git
log -L), F M merged, F G status, F e edits the commit that added the line.
Ledger 591 partial / 182 missing commands. Score remains 3%.

October 4 status/process checkpoint: Space m j status jump (fu fp pu pp),
:Magit magit-parent-status, and a process buffer (` / Space m $) listing the
repository's terminal Git commands with their errors. Ledger 598 partial /
175 missing commands. Score remains 3%.

October 4 wip checkpoint: magit-wip commit (index and worktree refs through a
temporary index), wip logs (l i, l w, current) and purge; magit-wip-mode's
automatic saving is not ported. Ledger 604 partial / 169 missing commands.
Score remains 3%.

October 4 magit-mode-map checkpoint: Magit buffers take upstream's single
keys as evil-collection's defaults leave or move them (b c d f l m r t z ...,
p push, O reset, ' submodule, " subtree, _ revert, X untrack, h/? dispatch,
L log refresh; - and a on a commit revert-no-commit and cherry-apply), in
addition to the Space m contract. Ledger 608 partial / 165 missing commands.
Score remains 3%.

October 4 apply/smerge checkpoint: a and - apply and reverse hunks from diff,
commit and stash buffers; C-c ^ u/b/l/a/RET keep a side of the conflict at
point in a file buffer. Ledger 614 partial / 159 missing commands. Score
remains 3%.

October 4 ediff checkpoint: magit-ediff is adapted to Git's own tools (Fred
has no Ediff): E opens the menu and e is dwim; comparisons run git difftool
and conflicts git mergetool in the terminal with the user's configured tools;
magit-ediff-stage has no equivalent. Also gd, diff file-filter toggle and
diff-unmerged. Ledger 654 partial / 119 missing commands. Score remains 3%.

October 4 small-commands checkpoint: dired stage/unstage/log, push notes
ref (p n), delete shelved branch, commit-buffer jumps, blame visit-file,
half commit limit and version by name; review fixes for hunk apply
(raw output, confirmation, renames) and smerge's C-c. Ledger 669 partial /
104 missing commands. Score remains 3%.

October 4 branch/network checkpoint: branch -m/-r reach every checkout
(lifting the dirty check for --merge), B updates the default branch from
the branch and remote menus, and :Magit gains branch-or-checkout,
checkout-remote-ref (terminal fetch, then FETCH_HEAD via a chained Git
command), pull-into-upstream and push-to-remote. Ledger 676 partial / 97
missing commands. Score remains 3%.

October 4 apply/commit-message checkpoint: u reverses committed changes in
the index (magit-unstage-committed), C adds a changelog stub to the commit
draft, the absorb and autofixup transients carry their arguments (c x opens
autofixup's, as C-u x does upstream), F s/u read files when no file is
visited, drafts save messages with C-c M-s and insert GNU/plain changelogs
built from Git's hunk-header function context, and ChangeLog files get
dated entries. Ledger 693 partial / 80 missing commands. Score remains 3%.

October 4 margin/log-select checkpoint: log, reflog, stash, cherry, refs
and status buffers get magit-margin's right-aligned author and age (L, l,
d, x; per-buffer defaults), diffs gain hunk fontification (on) and word
refinement (t), commit fixup/squash/absorb and rebase i/m/w/k pick their
commit in magit-log-select-mode when none is at point, and logs gain
=g, C-c C-r references, move-to-revision, history (C-c C-b/C-f) and M-Tab
diff cycling. Ledger 714 partial / 59 missing commands. Score remains 3%.

October 4 run/tools checkpoint: Space m ! gains shell commands and the
gitk/git gui/mergetool --gui launchers; the mergetool menu gains its six
variables; f m opens magit-fetch-modules' transient; abort-dwim, wip-mode
(after save and after Git commands), per-file wip commits, auto-revert of
unmodified buffers, git-commit-mode for message files Git opens in Fred,
debug/record/profiling toggles feeding the process buffer, & shell
commands, dired am, update-index, and dash-for-space in branch names.
Ledger 757 partial / 16 missing commands. Score remains 3%.

October 4 history-tools checkpoint: magit-pop-revision-stack (C-c C-w;
ys/yb push), magit-reshelve-since (log-select, plumbing rewrite),
C-c C-t / C-c C-e from hunks, process-kill for background Git, and the
menu-bar menus mapped to transients. Ledger 765 partial / 8 missing
commands (repolist, which needs magit-repository-directories, and two
Emacs-only commands). Score remains 3%.

October 4 customization checkpoint: `[magit]` TOML settings wire confirmation,
counts, margins, hunk styling, squash selection, autorevert/WIP and diagnostic
defaults ([scenarios and limits](magit-options-acceptance.md)). Independent review
corrected action misclassification and margin overflow. Ledger: 765 partial / 8
missing commands; 25 partial / 212 missing options. No acceptance gate closes;
score remains 3%. Next: repository list, remaining customization behavior and
baseline mapping/scenario gates.

October 5 repository-list checkpoint: magit-list-repositories lists the
repositories under magit-repository-directories with upstream's default
columns (name, version, B<U, B>U, path), configurable columns, flags and
sort key; RET status, m/u marks, f fetch (marked or, confirmed, all) and
5 find-file. Ledger 771 partial / 2 missing commands (Emacs-only
git-commit-elisp-text-mode and magit-emacs-Q-command). Score remains 3%.

October 5 options checkpoint: 35 more options wired (commit style checks,
executables, wip namespace/merge, trash, rename push target, save-repository
buffers, hooks as shell commands, rebase todo options and more; see
magit-options-acceptance.md). Ledger 771 partial / 2 missing commands;
64 partial / 173 missing options. Score remains 3%.

October 5 options checkpoint 2: refs display options, status initial
position/file limits/refresh, commit ask-to-stage (drafts now refuse or ask
when nothing is staged, as upstream), extend/reword committer dates (via a
new GitInvocation env), and magit-published-branches (upstream default
origin/master). Ledger: 80 partial / 71 missing / 86 n/a options.
Score remains 3%.

October 5 revision/clone checkpoint: revision buffers follow
magit-revision-mode (ref labels and hash, headers format, Parent/Merged/
Contained/Follows/Precedes, unindented message, notes, diffstat, diff);
clone options (name-to-url, url formats, pushDefault, remote HEAD,
default directory; magit-clone runs the regular clone at once unless
magit-clone-always-transient); whitespace painting, visit options,
process hint and timestamps. Options: 98 partial / 51 missing / 88 n/a.
Score remains 3%.

October 5 status-sequence checkpoint: status buffers now show upstream's
in-progress sections — "Merging X:" with incoming commits, "Rebasing X onto
Y" (remaining todo, stop/join/work/gone, done, onto), "Applying patches",
"Cherry Picking"/"Reverting", and the bisect output, Bisect Rest (with
magit-bisect-show-graph) and Bisect Log sections. More options: remote-add
pushDefault, module gitdir trashing, patch save arguments, pull-or-fetch.
Options: 125 partial / 22 missing / 90 n/a. Score remains 3%.

October 5 stopping checkpoint (user request): every upstream command and
option now has a Fred mapping or an explicit n/a reason. Ledger: commands
771 partial / 0 missing / 2 n/a; options 144 partial / 0 missing / 93 n/a.
Last batch: ref-at-point (RET behaviors in refs buffers, start-point
defaults with magit-prefer-remote-upstream), hash words in revision
messages, indentation highlighting. Partial means implemented with the
limits recorded per row, not accepted. Score remains 3%: no roadmap row has
passed its five acceptance gates (source/option mapping, menus, behavior,
real-Git/UI/error scenarios, independent review). Next: the baseline UI map
and scenario matrix, then per-track acceptance reviews starting with
status/diff/commit.

October 8 checkpoint (user request): baseline UI map in progress.
docs/magit-ui-map.md is generated from the runtime snapshot (cargo test
write_ui_map -- --ignored) and guarded by ui_map_is_current: 523 of 565
upstream transient entries match Fred's key and command; 9 moved, 13
missing, 1 key differs, 18 in prefixes without a Fred menu, 1 disabled
upstream. Added upstream magit-dispatch layout (h/? in Magit buffers) and
evil-collection's menu keys (branch X/x, tag x, remote x, revert _), refs
r (was v), branch-configure B / a m / a r, pull U, rebase t and =X.
`:Magit NAME` now runs any command a menu offers (src/magit/names.rs,
guarded by menu_names_are_current) plus in-progress continue/abort
commands; 84 keymap-only commands are listed in the map. Open in this gate:
transient set/save (diff/log refresh s/w; track 2 argument persistence),
pull-or-fetch rows, pull r, remote d u, revision-jump and trailer menus,
rebase -p (Git < 2.33 only), and the section map. Score remains 3%. Next:
finish those rows, then the acceptance scenario matrix.

October 19 (merged main): menus take any key sequence an entry names
(including C-x keys), so branch-configure a m / a r work; C-x s / C-x C-s
set or save a menu's arguments in every menu (saved to
~/.local/state/fred/transient-values and used instead of the defaults),
and the diff/log refresh menus have s/w. New menus: git-commit-insert-trailer
(C-c C-i; a m r s t insert your identity at once) and magit-revision-jump
(the jump menu in commit buffers). Pull r, remote d u. UI map: 548 of 565
entries match; the 16 others carry a reason (ui_map_is_current fails on
an unexplained one). Remaining in the gate: the section map. Score remains
3%. Next: section map, then the acceptance scenario matrix.

October 19 key map: docs/magit-key-map.md compares Fred with the user's
evil-collection keys in every Magit mode and on each section kind (from a
batch Emacs, tools/magit-evil-keys.el); key_map_is_current fails on an
unexplained difference. 5000+ keys match, are a section remap or an
equivalent; 23 (key, command) pairs carry notes, nine marked "gap:"
(diff context outside diff buffers, log limit outside logs, a on status
changes, submodule stage/unstage, text-mode toggle). Fixed on the way:
[ ] and Z, stash d/p/A/x, Alt keys, P H K S U x 1-4 in every buffer,
C-c C-c / C-c M-g / C-x keys, S-Tab, RET vs S-RET in diffs, staging a
whole section from its heading, s/u/-/a prompting off changes, I
(intent to add), list buffers' keys. Menu and key maps done; section map
(buffer layout) remains in the baseline gate. Score remains 3%.

October 19 render oracle: tools/magit-fixtures.sh (deterministic repositories)
and tools/magit-render.el (upstream buffers as a terminal shows them) give
tests/magit-golden; renders_match_upstream fails when a buffer not listed in
RENDER_PENDING differs. Status now matches upstream for all six fixtures
(headers, "…" collapsed headings, %-11s file lines, unmerged paths in both
change sections, untracked hidden, merge/rebase sequences, ref labels on
commits, unborn header). Pending: log, refs, stashes, revision and diff
buffers. Score remains 3%.

October 19 render oracle, continued: log, refs (with TAB cherries),
stashes, revision and diff buffers now match upstream too — all 18
goldens, RENDER_PENDING empty. Diff, commit and stash buffers keep Git's
raw output beside upstream's layout (diff::wash: diffstat summary first,
"%-11s" file headings, mode/rename lines, hunks; deleted files folded,
TAB folds a file); applying, reversing, visiting, tracing and jumping
read the raw lines through the row map. One upstream bug is not copied
(stashes heading "(t)"). Still outside the oracle: reflog, cherry,
process, repository and submodule lists, file logs, shortlog, blame and
bisect buffers; hunk-level folding. Score remains 3%.

Render oracle extended to reflog, cherry, file log, repository list and
submodule list (24 goldens, all matching; tabulated lists' column header
is Fred's first row, standing in for Emacs's header line). Reflog rows
use magit-reflog-format-subject labels; push columns count only a
configured push remote; list tag columns appear once something is marked.
Still outside the oracle: process, blame, bisect and shortlog buffers.

Blame and bisect join the oracle (27 goldens, all matching). Blame's
headings style now draws each chunk's heading on its own row above the
chunk, as upstream does in a terminal (virtual rows counted by scrolling
and the mouse), instead of a 48-column gutter. Bisect sections follow
upstream: the full shell message, the rest as an aligned log without
refs/bisect labels, and the log grouped by "git bisect" command (items
folded; expanding them is a gap). Process and shortlog buffers remain
outside the oracle.

October 19: baseline accepted, score 5%. docs/magit-scenarios.md comes from a
coverage run (FRED_MAGIT_COVERAGE): each ported ledger entry with the tests
that dispatch its action or set/read its option. Dispatch-level only (a key,
menu or :Magit path), so library-level tests do not count. 159 commands are
exercised, 82 keys are covered by the key map, 560 entries have no scenario
yet and options were never configured by any test until options::set_for_test
(a per-test override carried into Git worker threads).

Track 2 (menus and sections), in progress: menu values now live for one
invocation unless set (C-x s) or saved (C-x C-s), as transient values do;
suffix levels follow upstream (src/magit/levels.rs from the UI map: level
5-7 suffixes hidden at the default 4, level 0 never shown; C-x l sets a
menu's level, saved in ~/.local/state/fred/transient-levels). Open in this
track: per-suffix levels (C-x l then a suffix), transient history (M-p/M-n
when reading values), suffix help (C-h), hunk-level folding, the
three-state section cycles, bisect log items, text-mode toggle.
