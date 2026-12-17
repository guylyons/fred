//! Magit acceptance scenarios, roadmap track 7 (docs/magit-roadmap.md):
//! magit-sequence.el, git-rebase.el, magit-merge.el, and magit-ediff.el.
#![allow(unused_imports)]
use super::*;

struct T07OptionsGuard;
impl Drop for T07OptionsGuard {
    fn drop(&mut self) {
        crate::magit::options::set_for_test("");
    }
}

fn t07_git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn t07_git_allow_fail(dir: &Path, args: &[&str]) -> std::process::Output {
    std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git")
}

fn t07_setup(file: &str, content: &str) -> (T, crate::magit::repo::Repo) {
    crate::magit::options::set_for_test("");
    let t = T::open(Some(file), Some(content));
    magit_repo(&t);
    let repo = crate::magit::repo::Repo::discover(t.dir.path()).unwrap();
    repo.read(&["config", "user.name", "Fred"]).unwrap();
    repo.read(&["config", "user.email", "fred@example.test"])
        .unwrap();
    repo.stage_file(Path::new(file)).unwrap();
    repo.read(&["commit", "-qm", "base commit"]).unwrap();
    (t, repo)
}

fn t07_run_pending_git(t: &mut T, expect_ok: bool) {
    let inv =
        t.s.pending_git
            .take()
            .expect("expected pending_git invocation");
    let mut cmd = inv.repo.command();
    for (k, v) in &inv.env {
        cmd.env(k, v);
    }
    cmd.args(&inv.args);
    let out = if let Some(input) = &inv.input {
        use std::io::Write;
        let mut child = cmd
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("spawn git");
        child.stdin.take().unwrap().write_all(input).unwrap();
        child.wait_with_output().unwrap()
    } else {
        cmd.output().unwrap()
    };
    let res = if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    };
    if expect_ok {
        assert!(res.is_ok(), "pending_git {:?} failed: {res:?}", inv.args);
    }
    t.s.finish_git(inv, res);
    magit_settle(t);
}

fn t07_ask(t: &mut T, cmd: &str, answers: &[&str]) {
    t.keys(cmd);
    magit_settle(t);
    for ans in answers {
        t.keys(&format!("{ans}<Enter>"));
        magit_settle(t);
    }
}

#[test]
fn magit_t07_cherry_pick_revert_and_sequencer() {
    let _opts = T07OptionsGuard;
    let (mut t, repo) = t07_setup("f.txt", "base\n");
    let root_sha = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();

    // Create a topic branch with 2 commits, plus a merge commit on a side branch.
    t07_git(t.dir.path(), &["checkout", "-qb", "topic"]);
    fs::write(t.dir.path().join("t1.txt"), "t1\n").unwrap();
    repo.stage_file(Path::new("t1.txt")).unwrap();
    repo.read(&["commit", "-qm", "topic one"]).unwrap();
    let t1 = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    fs::write(t.dir.path().join("t2.txt"), "t2\n").unwrap();
    repo.stage_file(Path::new("t2.txt")).unwrap();
    repo.read(&["commit", "-qm", "topic two"]).unwrap();
    let t2 = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();

    // Create a branch with a merge commit to test `-m` (`magit-cherry-pick:--mainline`).
    t07_git(t.dir.path(), &["checkout", "-qb", "merged-br", &root_sha]);
    fs::write(t.dir.path().join("m1.txt"), "m1\n").unwrap();
    repo.stage_file(Path::new("m1.txt")).unwrap();
    repo.read(&["commit", "-qm", "merge side"]).unwrap();
    t07_git(t.dir.path(), &["checkout", "-q", "main"]);
    fs::write(t.dir.path().join("main1.txt"), "main1\n").unwrap();
    repo.stage_file(Path::new("main1.txt")).unwrap();
    repo.read(&["commit", "-qm", "main one"]).unwrap();
    t07_git(t.dir.path(), &["checkout", "-qb", "merge-holder"]);
    t07_git(
        t.dir.path(),
        &[
            "merge",
            "--no-ff",
            "-qm",
            "merge side into holder",
            "merged-br",
        ],
    );
    let merge_sha = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    t07_git(t.dir.path(), &["checkout", "-q", "main"]);

    // 1. Direct `:Magit magit-cherry-copy` uses default `--ff` without opening menu `'x'` first!
    t07_ask(&mut t, ":Magit magit-cherry-copy<Enter>", &[&t1]);
    let inv = t.s.pending_git.take().expect("cherry-pick invocation");
    assert!(
        inv.args.iter().any(|a| a == "--ff"),
        "direct magit-cherry-copy must inherit default --ff: {:?}",
        inv.args
    );
    t.s.pending_git = Some(inv);
    t07_run_pending_git(&mut t, true);
    assert!(t.dir.path().join("t1.txt").exists());

    // 2. Menu `'x'` infixes (`=s`, `-F`, `-x`, `-e`, `-m` validation & honoring `-m1`, `-S`, `+s`)!
    t.keys(" ms");
    magit_settle(&mut t);
    t.keys("A"); // open magit-cherry-pick ('x')
    assert_eq!(t.s.ed.magit_menu, Some('x'));
    // Invalid `-m` (0 or non-digit) rejected cleanly!
    t.keys("-m0<Enter>");
    assert!(t.msg().contains("positive integer"), "msg={}", t.msg());
    t.keys("-mabc<Enter>");
    assert!(t.msg().contains("positive integer"), "msg={}", t.msg());
    // Set `-m1`, verify `-F` (`--ff`) and `-x` are mutually exclusive, and toggle `-e`, `=s`, `+s`!
    t.keys("-m1<Enter>-F-F-x-e=s+s");
    let x_args = crate::magit::menu_arguments(&t.s.ed, 'x');
    assert!(x_args.contains(&"--mainline=1".to_owned()), "{x_args:?}");
    assert!(x_args.contains(&"-x".to_owned()), "{x_args:?}");
    assert!(
        !x_args.contains(&"--ff".to_owned()),
        "-x must clear --ff: {x_args:?}"
    );
    assert!(x_args.contains(&"--edit".to_owned()), "{x_args:?}");
    assert!(x_args.contains(&"--signoff".to_owned()), "{x_args:?}");
    // Unset -e, =s (cycle through remaining choices), +s; keep -m1 and -x!
    t.keys("-e+s=s=s=s=s=s");
    // Press `A` (`magit-cherry-copy`) on merge commit -> MUST honor `-m1` directly WITHOUT re-prompting!
    t07_ask(&mut t, "A", &[&merge_sha]);
    let inv =
        t.s.pending_git
            .take()
            .expect("-m1 must bypass Mainline prompt and invoke cherry-pick directly");
    assert!(
        inv.args.iter().any(|a| a == "--mainline=1"),
        "{:?}",
        inv.args
    );
    assert!(inv.args.iter().any(|a| a == "-x"), "{:?}", inv.args);
    t.s.pending_git = Some(inv);
    t07_run_pending_git(&mut t, true);
    assert!(t.dir.path().join("m1.txt").exists());

    // 3. `magit-cherry-apply` (`A a` / `:Magit magit-cherry-apply`) applies without committing!
    t07_ask(&mut t, ":Magit magit-cherry-apply<Enter>", &[&t2]);
    t07_run_pending_git(&mut t, true);
    assert!(t.dir.path().join("t2.txt").exists());
    t07_git(t.dir.path(), &["reset", "--hard", "HEAD"]);

    // 4. `magit-revert` menu `'v'` (`_` = revert-and-commit, `v` = revert-no-commit + all infixes)!
    //    `v v` (`magit-revert-no-commit`) MUST strip default `--edit` so Git succeeds!
    t.keys("_"); // in Magit Status, `_` opens revert menu ('v')
    assert_eq!(t.s.ed.magit_menu, Some('v'));
    t.keys("-e-e-E-E=s=s=s=s=s=s"); // exercise -e, -E, =s
    let head_sha = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    t07_ask(&mut t, "v", &[&head_sha]);
    let inv = t.s.pending_git.take().expect("revert-no-commit invocation");
    assert!(
        inv.args.iter().any(|a| a == "--no-commit") && !inv.args.iter().any(|a| a == "--edit"),
        "v v must strip --edit when passing --no-commit: {:?}",
        inv.args
    );
    t.s.pending_git = Some(inv);
    t07_run_pending_git(&mut t, true);
    assert!(!t.dir.path().join("m1.txt").exists());
    t07_git(t.dir.path(), &["reset", "--hard", "HEAD"]);

    // `magit-revert-and-commit` via menu `'v'` `_` with `-E` (`--no-edit`), plus direct `:Magit magit-revert-and-commit`!
    t07_ask(&mut t, "_-E_", &[&head_sha]);
    t07_run_pending_git(&mut t, true);
    assert!(
        t07_git(t.dir.path(), &["log", "-1", "--format=%s"]).contains("Revert"),
        "revert-and-commit should create Revert commit"
    );
    let rev_sha = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    t07_ask(&mut t, ":Magit magit-revert-and-commit<Enter>", &[&rev_sha]);
    t07_run_pending_git(&mut t, true);
    assert!(t.dir.path().join("m1.txt").exists());

    // 5. `harvest` (`h`), `donate` (`d`), `spinout` (`n`), `spinoff` (`s`)!
    //    Harvest `t2` from `topic` onto `main`!
    t07_ask(&mut t, ":Magit magit-cherry-harvest<Enter>", &[&t2]);
    assert!(t.dir.path().join("t2.txt").exists(), "msg={}", t.msg());
    let harvested = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    // Donate `harvested` from `main` to `topic`!
    t07_ask(
        &mut t,
        ":Magit magit-cherry-donate<Enter>",
        &[&harvested, "topic"],
    );
    assert!(!t.dir.path().join("t2.txt").exists(), "msg={}", t.msg());
    // Spinout & Spinoff on a fresh commit!
    fs::write(t.dir.path().join("spin1.txt"), "s1\n").unwrap();
    repo.stage_file(Path::new("spin1.txt")).unwrap();
    repo.read(&["commit", "-qm", "spin one"]).unwrap();
    let s1 = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    // Default `magit-branch-read-upstream-first = true`: prompts starting point BEFORE branch name!
    t07_ask(
        &mut t,
        ":Magit magit-cherry-spinout<Enter>",
        &[&s1, &root_sha, "spun-out"],
    );
    assert_eq!(repo.current_branch().unwrap(), "main", "msg={}", t.msg());
    assert!(
        t07_git(t.dir.path(), &["branch", "--list", "spun-out"]).contains("spun-out"),
        "msg={}",
        t.msg()
    );
    // Spinoff with `magit-branch-read-upstream-first = false`: prompts name BEFORE starting point!
    crate::magit::options::set_for_test("magit-branch-read-upstream-first = false\n");
    fs::write(t.dir.path().join("spin2.txt"), "s2\n").unwrap();
    repo.stage_file(Path::new("spin2.txt")).unwrap();
    repo.read(&["commit", "-qm", "spin two"]).unwrap();
    let s2 = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    t07_ask(
        &mut t,
        ":Magit magit-cherry-spinoff<Enter>",
        &[&s2, "spun-off", &root_sha],
    );
    crate::magit::options::set_for_test("");
    assert_eq!(
        repo.current_branch().unwrap(),
        "spun-off",
        "msg={}",
        t.msg()
    );
    t07_git(t.dir.path(), &["checkout", "-q", "main"]);

    // 6. Sequencer conflict lifecycle: continue blocked on unmerged, strict idle commands do NOT
    //    silently abort/skip, skip & abort work cleanly!
    t07_git(
        t.dir.path(),
        &["checkout", "-qb", "conflict-src", &root_sha],
    );
    fs::write(t.dir.path().join("f.txt"), "conflict-a\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "conflict one"]).unwrap();
    let cf1 = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    fs::write(t.dir.path().join("f.txt"), "conflict-b\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "conflict two"]).unwrap();
    let cf2 = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    t07_git(t.dir.path(), &["checkout", "-q", "main"]);
    fs::write(t.dir.path().join("f.txt"), "main-conflict\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "main conflict"]).unwrap();
    let _ = t07_git_allow_fail(t.dir.path(), &["cherry-pick", &cf1, &cf2]);
    assert_eq!(repo.sequencer(), Some("cherry-pick"));
    // Strict `:Magit magit-cherry-apply` MUST NOT silently abort!
    t.keys(":Magit magit-cherry-apply<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("in progress"), "msg={}", t.msg());
    assert_eq!(repo.sequencer(), Some("cherry-pick"));
    // `magit-sequencer-continue` MUST refuse while unmerged conflicts exist!
    t.keys(":Magit magit-sequencer-continue<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("unresolved conflicts"), "msg={}", t.msg());
    // `magit-sequencer-skip` skips the first conflicting commit onto the second!
    t.keys(":Magit magit-sequencer-skip<Enter>");
    magit_settle(&mut t);
    t07_run_pending_git(&mut t, false);
    // Now `magit-sequencer-abort` prompts `(y or n)` and aborts cleanly!
    t07_ask(&mut t, ":Magit magit-sequencer-abort<Enter>", &["y"]);
    t07_run_pending_git(&mut t, true);
    assert_eq!(repo.sequencer(), None);
}

#[test]
fn magit_t07_rebase_and_am_workflows() {
    let _opts = T07OptionsGuard;
    let (mut t, repo) = t07_setup("f.txt", "base\n");
    let bare = tempfile::tempdir().unwrap();
    t07_git(bare.path(), &["init", "--bare", "-q"]);
    t07_git(
        t.dir.path(),
        &["remote", "add", "origin", bare.path().to_str().unwrap()],
    );
    t07_git(t.dir.path(), &["push", "-q", "origin", "main"]);

    fs::write(t.dir.path().join("r1.txt"), "r1\n").unwrap();
    repo.stage_file(Path::new("r1.txt")).unwrap();
    repo.read(&["commit", "-qm", "rebase one"]).unwrap();
    let r1 = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    fs::write(t.dir.path().join("r2.txt"), "r2\n").unwrap();
    repo.stage_file(Path::new("r2.txt")).unwrap();
    repo.read(&["commit", "-qm", "rebase two"]).unwrap();
    let r2 = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();

    // 1. Menu `'r'` (`magit-rebase`): set level 7 to exercise ALL infixes including `-f` and `=X`!
    t.keys(" mR"); // Space m R opens rebase menu ('r')
    assert_eq!(t.s.ed.magit_menu, Some('r'));
    t.keys("<C-x>l7<Enter>-k-r-r-r-u-d-t-a-A-i-h-f=X=X=X=X-xtrue<Enter>");
    let r_args = crate::magit::menu_arguments(&t.s.ed, 'r');
    assert!(r_args.contains(&"--keep-empty".to_owned()), "{r_args:?}");
    assert!(r_args.contains(&"--update-refs".to_owned()), "{r_args:?}");
    assert!(
        r_args.contains(&"--committer-date-is-author-date".to_owned()),
        "{r_args:?}"
    );
    assert!(r_args.contains(&"--ignore-date".to_owned()), "{r_args:?}");
    assert!(r_args.contains(&"--autosquash".to_owned()), "{r_args:?}");
    assert!(r_args.contains(&"--interactive".to_owned()), "{r_args:?}");
    assert!(r_args.contains(&"--no-verify".to_owned()), "{r_args:?}");
    assert!(r_args.contains(&"--force-rebase".to_owned()), "{r_args:?}");
    assert!(r_args.contains(&"--exec=true".to_owned()), "{r_args:?}");
    // Clear toggled rebase args so subsequent direct rebases run non-interactively.
    t.keys("-k-u-d-t-a-A-i-h-f-x<Enter><Esc>");

    // 2. `magit-rebase-onto-pushremote` configures pushRemote when unset!
    t07_ask(
        &mut t,
        ":Magit magit-rebase-onto-pushremote<Enter>",
        &["origin"],
    );
    t07_run_pending_git(&mut t, true);
    assert_eq!(
        t07_git(t.dir.path(), &["config", "--get", "branch.main.pushRemote"]).trim(),
        "origin"
    );

    // 3. `magit-rebase-onto-upstream` configures upstream when unset!
    t07_ask(
        &mut t,
        ":Magit magit-rebase-onto-upstream<Enter>",
        &["origin/main"],
    );
    t07_run_pending_git(&mut t, true);
    assert_eq!(
        t07_git(t.dir.path(), &["rev-parse", "--abbrev-ref", "@{upstream}"]).trim(),
        "origin/main"
    );

    // 4. `magit-rebase-branch` (`e`), `magit-rebase-subset` (`s` -> log-select!),
    //    `magit-rebase-autosquash` (`f` both with & without upstream),
    //    `magit-rebase-edit-commit` (`m`), `magit-rebase-reword-commit` (`w`),
    //    `magit-rebase-remove-commit` (`k`, ALWAYS opens log-select!).
    t07_ask(
        &mut t,
        ":Magit magit-rebase-branch<Enter>",
        &["origin/main"],
    );
    t07_run_pending_git(&mut t, true);

    t07_ask(
        &mut t,
        ":Magit magit-rebase-subset<Enter>",
        &["origin/main"],
    );
    assert!(
        t.s.ed.magit.as_ref().is_some_and(|v| v.select.is_some()),
        "magit-rebase-subset must open log-select for start commit"
    );
    t.keys(".");
    magit_settle(&mut t);
    t07_run_pending_git(&mut t, true);

    // Autosquash WITH upstream!
    t.keys(":Magit magit-rebase-autosquash<Enter>");
    magit_settle(&mut t);
    t07_run_pending_git(&mut t, true);
    // Autosquash WITHOUT upstream opens log-select instead of erroring!
    t07_git(t.dir.path(), &["branch", "--unset-upstream"]);
    t.keys(":Magit magit-rebase-autosquash<Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.ed.magit.as_ref().is_some_and(|v| v.select.is_some()),
        "autosquash without upstream must open log-select"
    );
    t.keys("q");

    // Edit, reword, and remove commit (RemoveCommit ALWAYS opens log-select even on commit row)!
    let head_now = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    let _ = &r2;
    t.keys(" mll");
    magit_settle(&mut t);
    let r2_row =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .position(|r| r.action == Some(crate::magit::RowAction::Commit(head_now.clone())))
            .expect("head commit row");
    t.s.ed.set_cursor(r2_row, 0);
    t.keys(":Magit magit-rebase-remove-commit<Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.ed.magit.as_ref().is_some_and(|v| v.select.is_some()),
        "magit-rebase-remove-commit must always open log-select for confirmation"
    );
    t.keys("q");

    // Edit & reword commit via log-select (aborting with q or inspecting pending_git).
    t.keys(":Magit magit-rebase-edit-commit<Enter>");
    magit_settle(&mut t);
    let inv = t.s.pending_git.take().expect("edit-commit replay");
    assert!(inv.args.iter().any(|a| a == "rebase"), "{:?}", inv.args);
    t.keys(":Magit magit-rebase-reword-commit<Enter>");
    magit_settle(&mut t);
    let inv = t.s.pending_git.take().expect("reword-commit replay");
    assert!(inv.args.iter().any(|a| a == "rebase"), "{:?}", inv.args);

    // 5. Idle `magit-rebase-skip` / `magit-rebase-edit` refuse with `"No rebase in progress"`!
    for cmd in [
        ":Magit magit-rebase-skip<Enter>",
        ":Magit magit-rebase-edit<Enter>",
    ] {
        t.keys(cmd);
        magit_settle(&mut t);
        assert!(
            t.msg().contains("No rebase in progress"),
            "cmd={cmd} msg={}",
            t.msg()
        );
    }

    // 6. Real rebase conflict: test Status sequence section, strict idle commands refused,
    //    `magit-rebase-continue` refused on unmerged, `magit-rebase-edit`, `magit-rebase-skip`,
    //    and `magit-rebase-abort`!
    t07_git(t.dir.path(), &["checkout", "-qb", "rb-base", "origin/main"]);
    fs::write(t.dir.path().join("f.txt"), "base-edit\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "base edit"]).unwrap();
    t07_git(t.dir.path(), &["checkout", "-q", "main"]);
    fs::write(t.dir.path().join("f.txt"), "main-edit\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "main edit"]).unwrap();
    let _ = t07_git_allow_fail(t.dir.path(), &["rebase", "rb-base"]);
    assert!(repo.rebase_in_progress());
    // Strict `:Magit magit-rebase-subset` MUST NOT silently skip!
    t.keys(":Magit magit-rebase-subset<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("rebase is in progress"), "msg={}", t.msg());
    // Continue refused on unresolved conflict!
    t.keys(":Magit magit-rebase-continue<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("unresolved conflicts"), "msg={}", t.msg());
    // `:Magit magit-rebase-edit` produces `rebase --edit-todo`!
    t.keys(":Magit magit-rebase-edit<Enter>");
    magit_settle(&mut t);
    let inv = t.s.pending_git.take().expect("rebase --edit-todo");
    assert!(
        inv.args.iter().any(|a| a == "--edit-todo"),
        "{:?}",
        inv.args
    );
    // `:Magit magit-rebase-skip` produces `rebase --skip`!
    t.keys(":Magit magit-rebase-skip<Enter>");
    magit_settle(&mut t);
    let inv = t.s.pending_git.take().expect("rebase --skip");
    assert!(inv.args.iter().any(|a| a == "--skip"), "{:?}", inv.args);
    // `:Magit magit-rebase-abort` aborts cleanly!
    t07_ask(&mut t, ":Magit magit-rebase-abort<Enter>", &["y"]);
    t07_run_pending_git(&mut t, true);
    assert!(!repo.rebase_in_progress());

    // 7. `magit-am` (`'w'` menu): ALL infixes (`-3`, `-R`, `-p` validation & empty, `-c`, `-k`, `-b`, `-d`, `-t`)
    //    AND `am-apply-patches`, `am-apply-maildir`, `am-continue`, `am-skip`, `am-abort`!
    let _ = r1;
    let patch_dir = tempfile::tempdir().unwrap();
    let patch_file = patch_dir.path().join("0001-p.patch");
    let patch_bytes = t07_git(t.dir.path(), &["format-patch", "-1", "HEAD", "--stdout"]);
    fs::write(&patch_file, &patch_bytes).unwrap();
    t.keys(" ms");
    magit_settle(&mut t);
    t.keys("w"); // open magit-am ('w')
    assert_eq!(t.s.ed.magit_menu, Some('w'));
    t.keys("-p0<Enter>");
    assert!(t.msg().contains("positive integer"), "msg={}", t.msg());
    // `-p` allows empty (`:allow-empty t`), toggling again removes it, then `-p1<Enter>` sets `-p1`.
    t.keys("-p<Enter>");
    assert!(
        crate::magit::menu_arguments(&t.s.ed, 'w').contains(&"-p".to_owned()),
        "empty -p should set bare -p"
    );
    t.keys("-p-p1<Enter>-3-3-R-c-k-b-d-t");
    let w_args = crate::magit::menu_arguments(&t.s.ed, 'w');
    assert!(w_args.contains(&"-p1".to_owned()), "{w_args:?}");
    assert!(w_args.contains(&"--3way".to_owned()), "{w_args:?}");
    assert!(w_args.contains(&"--reject".to_owned()), "{w_args:?}");
    assert!(w_args.contains(&"--scissors".to_owned()), "{w_args:?}");
    assert!(w_args.contains(&"--keep".to_owned()), "{w_args:?}");
    assert!(
        w_args.contains(&"--keep-non-patch".to_owned()),
        "{w_args:?}"
    );
    assert!(
        w_args.contains(&"--committer-date-is-author-date".to_owned()),
        "{w_args:?}"
    );
    assert!(w_args.contains(&"--ignore-date".to_owned()), "{w_args:?}");
    t.keys("<Esc>");
    // Reset back 1 commit, then apply patch with `:Magit magit-am-apply-patches`!
    t07_git(t.dir.path(), &["reset", "--hard", "HEAD~1"]);
    t07_ask(
        &mut t,
        ":Magit magit-am-apply-patches<Enter>",
        &[patch_file.to_str().unwrap()],
    );
    t07_run_pending_git(&mut t, true);
    // Exercise `magit-am-apply-maildir`!
    t07_ask(
        &mut t,
        ":Magit magit-am-apply-maildir<Enter>",
        &[patch_dir.path().to_str().unwrap()],
    );
    let inv = t.s.pending_git.take().expect("am maildir invocation");
    assert!(inv.args.iter().any(|a| a == "am"), "{:?}", inv.args);
    // Trigger an `am` conflict (re-applying already-applied patch cleanly conflicts) ->
    // verify strict `magit-am-apply-patches` does NOT continue, test `am-continue`, `am-skip`, `am-abort`!
    let _ = t07_git_allow_fail(t.dir.path(), &["am", patch_file.to_str().unwrap()]);
    assert!(
        repo.am_in_progress(),
        "re-applying patch must enter am_in_progress"
    );
    t.keys(":Magit magit-am-apply-patches<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("Already applying"), "msg={}", t.msg());
    t.keys(":Magit magit-am-continue<Enter>");
    magit_settle(&mut t);
    let inv = t.s.pending_git.take().expect("am --continue");
    assert!(inv.args.iter().any(|a| a == "--continue"));
    t.keys(":Magit magit-am-skip<Enter>");
    magit_settle(&mut t);
    let inv = t.s.pending_git.take().expect("am --skip");
    assert!(inv.args.iter().any(|a| a == "--skip"));
    t.keys(":Magit magit-am-abort<Enter>");
    magit_settle(&mut t);
    t07_run_pending_git(&mut t, true);
    assert!(!repo.am_in_progress());
}

#[test]
fn magit_t07_git_rebase_mode_and_options() {
    let _opts = T07OptionsGuard;
    let (mut t, repo) = t07_setup("f.txt", "v1\n");
    for (file, msg) in [("a.txt", "first"), ("b.txt", "second"), ("c.txt", "third")] {
        fs::write(t.dir.path().join(file), msg).unwrap();
        repo.stage_file(Path::new(file)).unwrap();
        repo.read(&["commit", "-qm", msg]).unwrap();
    }

    // 1. `git-rebase-show-instructions = false` strips `# Rebase` / `# Commands:` block!
    crate::magit::options::set_for_test("git-rebase-show-instructions = false\n");
    t.keys(" mRi");
    magit_settle(&mut t);
    let row =
        t.s.ed
            .buf
            .text()
            .lines()
            .position(|l| l.ends_with(" first"))
            .unwrap();
    t.keys(&format!(":{}<Enter>.", row + 1));
    magit_settle(&mut t);
    assert!(t.s.ed.rebase_todo.is_some());
    assert!(
        !t.s.ed.buf.text().contains("# Commands:"),
        "git-rebase-show-instructions=false must strip instructions:\n{}",
        t.s.ed.buf.text()
    );
    t.keys("ZQ");

    // 2. `git-rebase-show-instructions = true` rewrites `# Commands:` with Fred keys, AND
    //    `git-rebase-auto-advance = false` keeps cursor on edited/inserted lines!
    crate::magit::options::set_for_test(
        "git-rebase-show-instructions = true\ngit-rebase-auto-advance = false\n",
    );
    t.keys(" mRi");
    magit_settle(&mut t);
    let row =
        t.s.ed
            .buf
            .text()
            .lines()
            .position(|l| l.ends_with(" first"))
            .unwrap();
    t.keys(&format!(":{}<Enter>.", row + 1));
    magit_settle(&mut t);
    assert!(t.s.ed.buf.text().contains("ZZ / C-c C-c = finish"));

    // Exercise ALL 26 `:Magit git-rebase-*` commands!
    t.keys(":Magit git-rebase-mode-menu<Enter>");
    assert!(t.msg().contains("C-c C-c finish"), "msg={}", t.msg());
    for (cmd, want) in [
        (":Magit git-rebase-reword<Enter>", "reword "),
        (":Magit git-rebase-edit<Enter>", "edit "),
        (":Magit git-rebase-squash<Enter>", "squash "),
        (":Magit git-rebase-squish<Enter>", "fixup -c "),
        (":Magit git-rebase-fixup<Enter>", "fixup "),
        (":Magit git-rebase-alter<Enter>", "fixup -C "),
        (":Magit git-rebase-drop<Enter>", "drop "),
        (":Magit git-rebase-pick<Enter>", "pick "),
    ] {
        t.keys("gg");
        t.keys(cmd);
        assert_eq!(t.s.ed.cur.line, 0, "auto-advance=false must stay on line 0");
        assert!(
            t.s.ed.buf.line(0).starts_with(want),
            "cmd={cmd} line0={:?}",
            t.s.ed.buf.line(0)
        );
    }

    // `git-rebase-kill-line` comments & uncomments; `set_action` uncomments a commented commit line!
    t.keys("gg:Magit git-rebase-kill-line<Enter>");
    assert!(t.s.ed.buf.line(0).starts_with("# pick "));
    t.keys(":Magit git-rebase-reword<Enter>");
    assert!(
        t.s.ed.buf.line(0).starts_with("reword "),
        "set_action must uncomment commented commit line: {:?}",
        t.s.ed.buf.line(0)
    );
    t.keys(":Magit git-rebase-pick<Enter>");

    // `git-rebase-move-line-down` / `-up` and `git-rebase-backward-line`!
    let orig0 = t.s.ed.buf.line(0);
    let orig1 = t.s.ed.buf.line(1);
    t.keys("gg:Magit git-rebase-move-line-down<Enter>");
    assert_eq!(t.s.ed.buf.line(0), orig1);
    assert_eq!(t.s.ed.buf.line(1), orig0);
    assert_eq!(t.s.ed.cur.line, 1);
    t.keys(":Magit git-rebase-move-line-up<Enter>");
    assert_eq!(t.s.ed.buf.line(0), orig0);
    t.keys("j:Magit git-rebase-backward-line<Enter>");
    assert_eq!(t.s.ed.cur.line, 0);

    // Visual-mode multi-line `drop` and `move-line-down`!
    t.keys("ggVjd");
    assert!(t.s.ed.buf.line(0).starts_with("drop ") && t.s.ed.buf.line(1).starts_with("drop "));
    t.keys(":Magit git-rebase-undo<Enter>");
    assert!(t.s.ed.buf.line(0).starts_with("pick ") && t.s.ed.buf.line(1).starts_with("pick "));

    // `git-rebase-insert` validates revision & formats `%h %s` (rejects invalid rev)!
    t.keys("gg:Magit git-rebase-insert<Enter>no-such-rev-xyz<Enter>");
    assert!(t.msg().contains("Unknown revision"), "msg={}", t.msg());
    t.keys("gg:Magit git-rebase-insert<Enter>HEAD<Enter>");
    assert!(
        t.s.ed.buf.line(1).starts_with("pick ") && t.s.ed.buf.line(1).ends_with(" third"),
        "insert must format %h %s: {:?}",
        t.s.ed.buf.line(1)
    );

    // `git-rebase-exec`, `label` (rejects whitespace!), `reset`, `update-ref`, `merge`,
    // in-place edit & empty-input delete, AND `git-rebase-merge-toggle-editmsg` (abbreviated `m -C`)!
    t.keys("gg:Magit git-rebase-exec<Enter>echo hi<Enter>");
    assert_eq!(t.s.ed.buf.line(1), "exec echo hi");
    // In-place edit on line 1 (`exec echo hi` -> `exec echo bye`, then empty deletes it!)
    t.s.ed.set_cursor(1, 0);
    t.keys(":Magit git-rebase-exec<Enter><C-u>echo bye<Enter>");
    assert_eq!(t.s.ed.buf.line(1), "exec echo bye");
    t.s.ed.set_cursor(1, 0);
    t.keys(":Magit git-rebase-exec<Enter><C-u><Enter>");
    assert_ne!(t.s.ed.buf.line(1), "exec echo bye");

    t.keys("gg:Magit git-rebase-label<Enter>bad space<Enter>");
    assert!(t.msg().contains("whitespace"), "msg={}", t.msg());
    t.keys("gg:Magit git-rebase-label<Enter>my-lbl<Enter>");
    assert_eq!(t.s.ed.buf.line(1), "label my-lbl");
    t.keys("gg:Magit git-rebase-reset<Enter>my-lbl<Enter>");
    assert_eq!(t.s.ed.buf.line(1), "reset my-lbl");
    t.keys("gg:Magit git-rebase-update-ref<Enter>refs/heads/side<Enter>");
    assert_eq!(t.s.ed.buf.line(1), "update-ref refs/heads/side");
    t.keys("gg:Magit git-rebase-merge<Enter>-C HEAD my-lbl<Enter>");
    assert_eq!(t.s.ed.buf.line(1), "merge -C HEAD my-lbl");
    t.s.ed.set_cursor(1, 0);
    t.keys(":Magit git-rebase-merge-toggle-editmsg<Enter>");
    assert_eq!(t.s.ed.buf.line(1), "merge -c HEAD my-lbl");
    t.keys(":Magit git-rebase-merge-toggle-editmsg<Enter>");
    assert_eq!(t.s.ed.buf.line(1), "merge -C HEAD my-lbl");
    // Abbreviated `m -C` also toggles!
    let (edit, _) =
        t.s.ed
            .buf
            .splice_edit(1, 1, &["m -C abc123 lbl".into()])
            .unwrap();
    t.s.ed.buf.apply(edit);
    t.s.ed.set_cursor(1, 0);
    t.keys("Mt");
    assert_eq!(t.s.ed.buf.line(1), "merge -c abc123 lbl");

    // `git-rebase-break` & `git-rebase-noop` with `auto-advance = false` stay on line 0!
    t.keys("gg:Magit git-rebase-break<Enter>");
    assert_eq!(t.s.ed.buf.line(0), "break");
    assert_eq!(t.s.ed.cur.line, 0);
    t.keys(":Magit git-rebase-noop<Enter>");
    assert_eq!(t.s.ed.buf.line(0), "noop");
    assert_eq!(t.s.ed.cur.line, 0);

    // `git-rebase-show-commit`, `-show-or-scroll-up`, `-show-or-scroll-down`!
    let pick_row =
        t.s.ed
            .buf
            .text()
            .lines()
            .position(|l| l.starts_with("pick "))
            .unwrap();
    for cmd in [
        ":Magit git-rebase-show-commit<Enter>",
        ":Magit git-rebase-show-or-scroll-up<Enter>",
        ":Magit git-rebase-show-or-scroll-down<Enter>",
    ] {
        t.s.ed.set_cursor(pick_row, 0);
        t.keys(cmd);
        magit_settle(&mut t);
        assert!(t.s.ed.magit.is_some(), "cmd={cmd} must show commit diff");
        t.keys("q");
        magit_settle(&mut t);
    }

    // 3. `git-rebase-confirm-cancel = true` + `magit-slow-confirm = ["abort-rebase"]` requires `"yes"`!
    crate::magit::options::set_for_test(
        "git-rebase-confirm-cancel = true\nmagit-slow-confirm = [\"abort-rebase\"]\n",
    );
    t.keys("<C-c><C-k>");
    assert!(
        matches!(&t.s.ed.mode, Mode::Command(cl) if cl.prompt.contains("(yes or no)")),
        "slow-confirm abort-rebase must require (yes or no): {:?}",
        t.s.ed.mode
    );
    t.keys("y<Enter>");
    assert!(
        t.s.ed.rebase_todo.is_some(),
        "bare y must NOT confirm slow-confirm abort-rebase"
    );
    // `git-rebase-confirm-cancel = false` cancels modified todo immediately without prompting!
    crate::magit::options::set_for_test("git-rebase-confirm-cancel = false\n");
    t.keys("<C-c><C-k>");
    assert!(t.s.ed.rebase_todo.is_none());

    // 4. External `/git-rebase-todo` (`attach_git_rebase_mode`): `C-c C-k` exits with code 1, `C-c C-c` with code 0!
    let ext_dir = t.dir.path().join(".git/rebase-merge");
    fs::create_dir_all(&ext_dir).unwrap();
    let ext_todo = ext_dir.join("git-rebase-todo");
    let head_short = t07_git(t.dir.path(), &["rev-parse", "--short", "HEAD"])
        .trim()
        .to_owned();
    fs::write(&ext_todo, format!("pick {head_short} third\n# Commands:\n")).unwrap();
    let (mut ext, _) =
        Session::open(Some(ext_todo.clone()), &Config::default(), &t.s.swap_dir).unwrap();
    assert!(
        ext.ed.rebase_todo.as_ref().is_some_and(|p| p.external),
        "opening git-rebase-todo must auto-attach external git-rebase-mode"
    );
    ext.magit_action(crate::magit::Action::RebaseCancel);
    assert!(ext.quit && ext.exit_code == 1);
    ext.cleanup();
    let (mut ext2, _) =
        Session::open(Some(ext_todo.clone()), &Config::default(), &t.s.swap_dir).unwrap();
    ext2.magit_action(crate::magit::Action::RebaseFinish);
    assert!(ext2.quit && ext2.exit_code == 0);
    ext2.cleanup();
    let _ = fs::remove_dir_all(&ext_dir);
}

#[test]
fn magit_t07_merge_and_ediff() {
    let _opts = T07OptionsGuard;
    let (mut t, repo) = t07_setup("f.txt", "base\n");

    // Branch `feat` (clean merge) and `feat-conf` (conflict merge) and `feat-abs` (absorb) and `feat-dis` (dissolve).
    for (br, file, body) in [
        ("feat", "feat.txt", "feat\n"),
        ("feat-nc", "nc.txt", "nc\n"),
        ("feat-sq", "sq.txt", "sq\n"),
        ("feat-abs", "abs.txt", "abs\n"),
        ("feat-dis", "dis.txt", "dis\n"),
    ] {
        t07_git(t.dir.path(), &["checkout", "-qb", br, "main"]);
        fs::write(t.dir.path().join(file), body).unwrap();
        repo.stage_file(Path::new(file)).unwrap();
        repo.read(&["commit", "-qm", br]).unwrap();
    }
    t07_git(t.dir.path(), &["checkout", "-q", "main"]);

    // 1. Menu `'M'` (`magit-merge`): set level 5 to exercise ALL infixes including `-b` and `-w`!
    t.keys(" mm"); // Space m m opens magit-merge ('M')
    assert_eq!(t.s.ed.magit_menu, Some('M'));
    t.keys("<C-x>l5<Enter>-f");
    assert!(crate::magit::menu_arguments(&t.s.ed, 'M').contains(&"--ff-only".to_owned()));
    t.keys("-n-s-s-s-s-s-s-Xours<Enter>-b-w-A-A-A-A-A-S<Enter>+s");
    let m_args = crate::magit::menu_arguments(&t.s.ed, 'M');
    assert!(m_args.contains(&"--no-ff".to_owned()), "{m_args:?}");
    assert!(
        m_args.contains(&"--strategy-option=ours".to_owned()),
        "{m_args:?}"
    );
    assert!(
        m_args.contains(&"-Xignore-space-change".to_owned()),
        "{m_args:?}"
    );
    assert!(
        m_args.contains(&"-Xignore-all-space".to_owned()),
        "{m_args:?}"
    );
    assert!(m_args.contains(&"--gpg-sign=".to_owned()), "{m_args:?}");
    assert!(m_args.contains(&"--signoff".to_owned()), "{m_args:?}");
    t.keys("<Esc>");

    // 2. `magit-merge-preview` (`p`): shows diff for `feat`, and `"Already up to date"` for `main`!
    t07_ask(&mut t, ":Magit magit-merge-preview<Enter>", &["feat"]);
    assert!(t.s.ed.buf.text().contains("+feat"), "{}", t.s.ed.buf.text());
    t.keys("q");
    t07_ask(&mut t, ":Magit magit-merge-preview<Enter>", &["main"]);
    assert!(t.msg().contains("Already up to date"), "msg={}", t.msg());

    // 3. `magit-merge-editmsg` preserves `+s` (`--signoff`) into `ed.commit_args`!
    crate::magit::options::set_for_test("magit-commit-show-diff = false\n");
    t07_ask(&mut t, " mm+se", &["feat"]);
    assert!(t.s.ed.commit_repo.is_some());
    assert!(
        t.s.ed.commit_args.iter().any(|a| a == "--signoff"),
        "merge-editmsg must preserve +s (--signoff): {:?}",
        t.s.ed.commit_args
    );
    t.keys("<C-c><C-c>");
    t07_run_pending_git(&mut t, true);
    assert!(t07_git(t.dir.path(), &["log", "-1", "--format=%B"]).contains("Signed-off-by:"));

    // 4. `magit-merge-nocommit` (`n`) and `magit-merge-squash` (`s`, rejecting invalid rev)!
    t07_ask(&mut t, ":Magit magit-merge-nocommit<Enter>", &["feat-nc"]);
    t07_run_pending_git(&mut t, true);
    assert!(repo.merge_in_progress());
    t07_git(t.dir.path(), &["merge", "--abort"]);

    t07_ask(
        &mut t,
        ":Magit magit-merge-squash<Enter>",
        &["no-such-branch-xyz"],
    );
    assert!(t.msg().contains("unknown revision"), "msg={}", t.msg());
    t07_ask(&mut t, ":Magit magit-merge-squash<Enter>", &["feat-sq"]);
    t07_run_pending_git(&mut t, true);
    assert!(t.dir.path().join("sq.txt").exists());
    t07_git(t.dir.path(), &["reset", "--hard", "HEAD"]);

    // 5. `magit-merge-absorb` (including `branch.feat-abs.pullRequest` `[#42]` AND `AbsorbMain` typed `"yes"`!)
    t07_git(
        t.dir.path(),
        &["config", "branch.feat-abs.pullRequest", "42"],
    );
    t07_ask(&mut t, ":Magit magit-merge-absorb<Enter>", &["feat-abs"]);
    assert!(
        t07_git(t.dir.path(), &["log", "-1", "--format=%s"]).contains("[#42]"),
        "pullRequest config must tag merge subject with [#42]"
    );
    assert!(!t07_git(t.dir.path(), &["branch", "--list", "feat-abs"]).contains("feat-abs"));

    // `AbsorbMain`: absorbing `main` into `feat-dis` requires typed `"yes"` (rejects `"y"`)!
    t07_git(t.dir.path(), &["checkout", "-q", "feat-dis"]);
    t07_ask(&mut t, ":Magit magit-merge-absorb<Enter>", &["main"]);
    assert!(
        matches!(&t.s.ed.mode, Mode::Command(cl) if cl.prompt.contains("(yes or no)")),
        "AbsorbMain must show (yes or no), got {:?}",
        t.s.ed.mode
    );
    t.keys("y<Enter>");
    magit_settle(&mut t);
    assert!(
        t07_git(t.dir.path(), &["branch", "--list", "main"]).contains("main"),
        "bare y must NOT absorb main"
    );

    // `magit-merge-dissolve` dissolves `feat-dis` into `main`!
    t07_ask(&mut t, ":Magit magit-merge-dissolve<Enter>", &["main"]);
    assert_eq!(repo.current_branch().unwrap(), "main");
    assert!(!t07_git(t.dir.path(), &["branch", "--list", "feat-dis"]).contains("feat-dis"));

    // 6. Merge conflict: `M m` blocked by `commit_ready()`, `:Magit magit-merge-absorb` refused,
    //    `:Magit magit-checkout-stage`, `:Magit magit-merge-abort` works (and refuses when idle)!
    t.keys(":Magit magit-merge-abort<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("No merge in progress"), "msg={}", t.msg());

    t07_git(t.dir.path(), &["checkout", "-qb", "conf-br"]);
    fs::write(t.dir.path().join("f.txt"), "theirs\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "theirs"]).unwrap();
    t07_git(t.dir.path(), &["checkout", "-q", "main"]);
    fs::write(t.dir.path().join("f.txt"), "ours\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "ours"]).unwrap();
    let _ = t07_git_allow_fail(t.dir.path(), &["merge", "conf-br"]);
    assert!(repo.merge_in_progress());
    // In-progress `M m` routes through `commit_ready()` -> refuses unresolved conflicts!
    t.keys(" mmm");
    magit_settle(&mut t);
    assert!(t.msg().contains("Unresolved conflicts"), "msg={}", t.msg());
    // Strict `:Magit magit-merge-plain` and `:Magit magit-merge-absorb` refuse to silently commit/abort!
    t.keys(":Magit magit-merge-plain<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("merge is in progress"), "msg={}", t.msg());
    t.keys(":Magit magit-merge-absorb<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("merge is in progress"), "msg={}", t.msg());
    // `:Magit magit-checkout-stage` on conflicted `f.txt` (`o` = `--ours`)!
    t.keys(" ms");
    magit_settle(&mut t);
    let conf_row =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .position(|r| {
                matches!(
                    &r.action,
                    Some(crate::magit::RowAction::File(p, crate::magit::Section::Conflicts))
                        if p == Path::new("f.txt")
                )
            })
            .expect("conflict row");
    t.s.ed.set_cursor(conf_row, 0);
    t.keys(":Magit magit-checkout-stage<Enter>o<Enter>");
    magit_settle(&mut t);
    let inv = t.s.pending_git.take().expect("checkout --ours");
    assert!(inv.args.iter().any(|a| a == "--ours"), "{:?}", inv.args);

    // 7. `magit-ediff` (menu `'U'` + `'V'`): ALL 11 commands, DWIM on conflicts/staged/unstaged/untracked/commit/stash,
    //    AND `'V'` `--tool=` NEVER leaks into `difftool`!
    t.keys(":Magit magit-ediff<Enter>");
    assert_eq!(t.s.ed.magit_menu, Some('U'));
    t.keys("<Esc>");
    // On conflicted file: `magit-ediff-dwim`, `magit-ediff-resolve-rest`, `magit-ediff-resolve-all`!
    t.s.ed.set_cursor(conf_row, 0);
    t07_ask(&mut t, "e", &[""]);
    let inv = t.s.pending_git.take().expect("dwim mergetool");
    assert!(inv.args.iter().any(|a| a == "mergetool"), "{:?}", inv.args);
    t07_ask(&mut t, ":Magit magit-ediff-resolve-rest<Enter>", &[""]);
    let inv = t.s.pending_git.take().expect("resolve-rest mergetool");
    assert!(
        inv.args.iter().any(|a| a == "mergetool")
            && !inv.args.iter().any(|a| a == "mergetool.hideResolved=false"),
        "{:?}",
        inv.args
    );
    t07_ask(&mut t, ":Magit magit-ediff-resolve-all<Enter>", &[""]);
    let inv = t.s.pending_git.take().expect("resolve-all mergetool");
    assert!(
        inv.args.iter().any(|a| a == "mergetool.hideResolved=false"),
        "resolve-all must pass hideResolved=false: {:?}",
        inv.args
    );

    // Abort merge with `:Magit magit-merge-abort`!
    t07_ask(&mut t, ":Magit magit-merge-abort<Enter>", &["y"]);
    t07_run_pending_git(&mut t, true);
    assert!(!repo.merge_in_progress());

    // Now no conflicts: `magit-ediff-resolve-rest` errors immediately before prompting!
    t.keys(":Magit magit-ediff-resolve-rest<Enter>");
    magit_settle(&mut t);
    assert!(
        t.msg().contains("no unresolved conflicts"),
        "msg={}",
        t.msg()
    );

    // Set `'V'` `--tool=vimdiff` for the session (`C-x s`) and verify it does NOT leak into `difftool` commands!
    t.keys(":Magit magit-git-mergetool<Enter>-tvimdiff<Enter><C-x>s<Esc>");

    // Create staged, unstaged, untracked, and stash entries!
    fs::write(t.dir.path().join("f.txt"), "for-stash\n").unwrap();
    t07_git(t.dir.path(), &["stash", "push", "-qm", "my stash"]);
    fs::write(t.dir.path().join("f.txt"), "staged-val\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    fs::write(t.dir.path().join("f.txt"), "unstaged-val\n").unwrap();
    fs::write(t.dir.path().join("untracked.txt"), "new\n").unwrap();

    // `magit-ediff-show-unstaged`, `-show-staged`, `-show-working-tree`, `-show-commit`, `-compare`, `-show-stash`, `-stage`!
    for (cmd, input, want_has) in [
        (
            ":Magit magit-ediff-show-unstaged<Enter>",
            "f.txt<Enter>",
            ":(literal)f.txt",
        ),
        (
            ":Magit magit-ediff-show-staged<Enter>",
            "f.txt<Enter>",
            "--cached",
        ),
        (
            ":Magit magit-ediff-show-working-tree<Enter>",
            "f.txt<Enter>",
            "HEAD",
        ),
        (
            ":Magit magit-ediff-show-commit<Enter>",
            "HEAD<Enter>",
            "HEAD^",
        ),
        (
            ":Magit magit-ediff-compare<Enter>",
            "HEAD~1..HEAD<Enter>",
            "HEAD~1..HEAD",
        ),
        (
            ":Magit magit-ediff-show-stash<Enter>",
            "stash@{0}<Enter>",
            "stash@{0}^",
        ),
    ] {
        t.keys(cmd);
        magit_settle(&mut t);
        t.keys(input);
        magit_settle(&mut t);
        let inv =
            t.s.pending_git
                .take()
                .unwrap_or_else(|| panic!("{cmd} produced no pending_git; msg={}", t.msg()));
        assert!(
            inv.args.iter().any(|a| a == "difftool"),
            "{cmd}: {:?}",
            inv.args
        );
        assert!(
            !inv.args
                .iter()
                .any(|a| a.to_string_lossy().starts_with("--tool=")),
            "mergetool --tool= must NOT leak into {cmd}: {:?}",
            inv.args
        );
        assert!(
            inv.args.iter().any(|a| a == want_has),
            "{cmd}: {:?}",
            inv.args
        );
    }

    // `magit-ediff-stage` on tracked file vs untracked file!
    t.keys(" ms");
    magit_settle(&mut t);
    let unst_row =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .position(|r| {
                matches!(
                    &r.action,
                    Some(crate::magit::RowAction::File(p, crate::magit::Section::Unstaged))
                        if p == Path::new("f.txt")
                )
            })
            .expect("unstaged f.txt");
    t.s.ed.set_cursor(unst_row, 0);
    t.keys(":Magit magit-ediff-stage<Enter>");
    magit_settle(&mut t);
    let inv = t.s.pending_git.take().expect("ediff-stage add --patch");
    assert!(inv.args.iter().any(|a| a == "--patch"), "{:?}", inv.args);
    // On untracked file: expand Untracked files section (collapsed by default), then
    // verify `e` (`magit-ediff-dwim`) opens menu `'U'` instead of difftool, and `E s` refuses untracked!
    t.keys("gn<Tab>");
    let unt_row =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .position(|r| {
                matches!(
                    &r.action,
                    Some(crate::magit::RowAction::File(p, crate::magit::Section::Untracked))
                        if p == Path::new("untracked.txt")
                )
            })
            .expect("untracked row");
    t.s.ed.set_cursor(unt_row, 0);
    t.keys("e");
    assert_eq!(
        t.s.ed.magit_menu,
        Some('U'),
        "e on untracked should open menu U"
    );
    t.keys("<Esc>:Magit magit-ediff-stage<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("not a tracked file"), "msg={}", t.msg());

    // `e` (`magit-ediff-dwim`) on stash row defaults to exact stash selector!
    t.keys("gz<Tab>");
    let stash_row =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .position(|r| matches!(&r.action, Some(crate::magit::RowAction::Stash(_))))
            .expect("stash row");
    t.s.ed.set_cursor(stash_row, 0);
    t07_ask(&mut t, "e", &[""]);
    let inv = t.s.pending_git.take().expect("dwim stash difftool");
    assert!(inv.args.iter().any(|a| a == "stash@{0}"), "{:?}", inv.args);
}

#[test]
fn magit_t07_review_regressions() {
    let _opts = T07OptionsGuard;
    let (mut t, repo) = t07_setup("f.txt", "base\n");
    let root_sha = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();

    // Bare remote for upstream/published tests (C1, C6, S1.3).
    let bare = tempfile::tempdir().unwrap();
    t07_git(bare.path(), &["init", "--bare", "-q"]);
    t07_git(
        t.dir.path(),
        &["remote", "add", "origin", bare.path().to_str().unwrap()],
    );
    t07_git(t.dir.path(), &["push", "-q", "-u", "origin", "main"]);
    let upstream_sha = root_sha.clone();

    // C1: `magit-rebase-autosquash` with real `fixup!` commit squashes local commits
    // WITHOUT rewriting `origin/main` (exact = t)!
    fs::write(t.dir.path().join("local.txt"), "one\n").unwrap();
    repo.stage_file(Path::new("local.txt")).unwrap();
    repo.read(&["commit", "-qm", "local work"]).unwrap();
    let local_sha = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    fs::write(t.dir.path().join("local.txt"), "two\n").unwrap();
    repo.stage_file(Path::new("local.txt")).unwrap();
    repo.read(&["commit", "-q", "--fixup", &local_sha]).unwrap();
    t.keys(":Magit magit-rebase-autosquash<Enter>");
    magit_settle(&mut t);
    t07_run_pending_git(&mut t, true);
    assert_eq!(
        t07_git(t.dir.path(), &["rev-parse", "HEAD~1"]).trim(),
        upstream_sha,
        "autosquash must NOT rewrite upstream merge-base commit"
    );
    assert_eq!(
        t07_git(
            t.dir.path(),
            &["rev-list", "--count", &format!("{upstream_sha}..HEAD")]
        )
        .trim(),
        "1",
        "fixup! commit must be squashed into local work"
    );

    // S1.3: `SetPushRemote` rejects unknown remote without writing `.git/config`.
    t07_ask(
        &mut t,
        ":Magit magit-rebase-onto-pushremote<Enter>",
        &["nonexistent-remote"],
    );
    assert!(t.msg().contains("Unknown remote"), "msg={}", t.msg());
    assert!(
        String::from_utf8_lossy(
            &t07_git_allow_fail(t.dir.path(), &["config", "--get", "branch.main.pushRemote"])
                .stdout
        )
        .trim()
        .is_empty(),
        "unknown remote must not be written to git config"
    );

    // C2 & C3: `cherry_move` refuses root commit BEFORE mutating repo, AND refuses
    // non-contiguous multi-commit list without dropping skipped intermediate commits!
    fs::write(t.dir.path().join("c1.txt"), "c1\n").unwrap();
    repo.stage_file(Path::new("c1.txt")).unwrap();
    repo.read(&["commit", "-qm", "c1"]).unwrap();
    let c1 = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    fs::write(t.dir.path().join("c2.txt"), "c2\n").unwrap();
    repo.stage_file(Path::new("c2.txt")).unwrap();
    repo.read(&["commit", "-qm", "c2"]).unwrap();
    let c2 = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    fs::write(t.dir.path().join("c3.txt"), "c3\n").unwrap();
    repo.stage_file(Path::new("c3.txt")).unwrap();
    repo.read(&["commit", "-qm", "c3"]).unwrap();
    let c3 = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    let head_before = c3.clone();
    // Root commit refused cleanly without creating `root-br` or moving HEAD!
    t07_ask(
        &mut t,
        ":Magit magit-cherry-spinout<Enter>",
        &[&root_sha, &root_sha, "root-br"],
    );
    assert!(t.msg().contains("root commit"), "msg={}", t.msg());
    assert_eq!(repo.current_branch().unwrap(), "main");
    assert_eq!(
        t07_git(t.dir.path(), &["rev-parse", "HEAD"]).trim(),
        head_before
    );
    assert!(
        t07_git(t.dir.path(), &["branch", "--list", "root-br"])
            .trim()
            .is_empty(),
        "root-br must NOT be created when refusing root commit"
    );
    // Non-contiguous `"c1 c3"` refused cleanly without creating `nc-br` or losing `c2`!
    let nc_list = format!("{c1} {c3}");
    t07_ask(
        &mut t,
        ":Magit magit-cherry-spinout<Enter>",
        &[&nc_list, &root_sha, "nc-br"],
    );
    assert!(t.msg().contains("non-contiguous"), "msg={}", t.msg());
    assert!(t.dir.path().join("c2.txt").exists());
    assert!(
        t07_git(t.dir.path(), &["branch", "--list", "nc-br"])
            .trim()
            .is_empty()
    );
    let _ = &c2;

    // C4: Visual-mode multi-commit selection in Log (`VjA` cherry-picks oldest-first directly;
    //     `Vj_` reverts newest-first directly)!
    t07_git(
        t.dir.path(),
        &["checkout", "-qb", "vis-target", &upstream_sha],
    );
    t.keys(" mlo");
    magit_settle(&mut t);
    t.keys("main<Enter>");
    magit_settle(&mut t);
    let c3_row =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .position(|r| r.action == Some(crate::magit::RowAction::Commit(c3.clone())))
            .expect("c3 row");
    t.s.ed.set_cursor(c3_row, 0);
    // Select c3 and c2 in Visual mode, press `A` -> menu `'x'`, then `A` -> direct cherry-pick oldest-first (`c2` then `c3`)!
    t.keys("VjAA");
    magit_settle(&mut t);
    let inv =
        t.s.pending_git
            .take()
            .expect("visual cherry-pick must act directly without prompt");
    let c2_pos = inv
        .args
        .iter()
        .position(|a| a == c2.as_str())
        .expect("c2 in args");
    let c3_pos = inv
        .args
        .iter()
        .position(|a| a == c3.as_str())
        .expect("c3 in args");
    assert!(
        c2_pos < c3_pos,
        "visual cherry-pick must be oldest-first: {:?}",
        inv.args
    );
    t.s.pending_git = Some(inv);
    t07_run_pending_git(&mut t, true);
    assert!(t.dir.path().join("c2.txt").exists() && t.dir.path().join("c3.txt").exists());

    // Now Visual-select the 2 tip commits on `vis-target` and revert with `Vj_-E_` -> newest-first directly!
    t.keys(" mll");
    magit_settle(&mut t);
    let tip_new = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    let tip_prev = t07_git(t.dir.path(), &["rev-parse", "HEAD~1"])
        .trim()
        .to_owned();
    let tip_row =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .position(|r| r.action == Some(crate::magit::RowAction::Commit(tip_new.clone())))
            .expect("tip_new row");
    t.s.ed.set_cursor(tip_row, 0);
    t.keys("Vj_-E_");
    magit_settle(&mut t);
    let inv =
        t.s.pending_git
            .take()
            .expect("visual revert must act directly without prompt");
    let new_pos = inv
        .args
        .iter()
        .position(|a| a == tip_new.as_str())
        .expect("tip_new");
    let prev_pos = inv
        .args
        .iter()
        .position(|a| a == tip_prev.as_str())
        .expect("tip_prev");
    assert!(
        new_pos < prev_pos,
        "visual revert must stay newest-first: {:?}",
        inv.args
    );
    t.s.pending_git = Some(inv);
    t07_run_pending_git(&mut t, true);
    assert!(!t.dir.path().join("c2.txt").exists() && !t.dir.path().join("c3.txt").exists());

    // I7: `Op::Revert` with `-e` toggled off (and no `-E`) still runs `editor: true`!
    t.keys("_-e_");
    magit_settle(&mut t);
    t.keys("HEAD<Enter>");
    magit_settle(&mut t);
    let inv = t.s.pending_git.take().expect("revert without -e/-E");
    assert!(
        inv.editor,
        "git revert without --no-edit must run with editor=true"
    );

    // I6: `Mainline("00")` rejected!
    assert!(
        repo.sequence_step(
            crate::magit::sequence::Op::Mainline(
                Box::new(crate::magit::sequence::Op::Pick),
                "HEAD".into(),
            ),
            &["00".into()],
            &[],
        )
        .is_err()
    );

    // C6: `rebase-published` (NOT `amend-published`) controls `magit-rebase-reword-commit`
    //     and `magit-rebase-remove-commit`!
    t07_git(t.dir.path(), &["checkout", "-q", "main"]);
    t07_git(t.dir.path(), &["push", "-q", "origin", "main"]);
    crate::magit::options::set_for_test(
        "magit-published-branches = [\"origin/main\"]\nmagit-no-confirm = [\"amend-published\"]\n",
    );
    let step = repo
        .rebase_step(
            crate::magit::rebase::Op::RewordCommit,
            std::slice::from_ref(&c3),
            &[],
        )
        .unwrap();
    assert!(
        matches!(
            step,
            crate::magit::branch::Next::Ask(
                crate::magit::Question::Rebase(crate::magit::rebase::Op::Published(..)),
                ..
            )
        ),
        "amend-published must NOT suppress rebase-published on RewordCommit: {step:?}"
    );
    crate::magit::options::set_for_test(
        "magit-published-branches = [\"origin/main\"]\nmagit-no-confirm = [\"rebase-published\"]\n",
    );
    let step = repo
        .rebase_step(
            crate::magit::rebase::Op::RemoveCommit,
            std::slice::from_ref(&c3),
            &[],
        )
        .unwrap();
    assert!(
        matches!(step, crate::magit::branch::Next::Replay(_)),
        "rebase-published MUST suppress confirmation on RemoveCommit: {step:?}"
    );
    if let crate::magit::branch::Next::Replay(plan) = step {
        let _ = fs::remove_file(&plan.todo);
    }
    crate::magit::options::set_for_test("");

    // C7: Cancelling a menu with `<Esc>` discards unsaved toggles so direct `:Magit` calls
    //     never inherit aborted options!
    t.keys(" mR-i<Esc>");
    assert!(
        !crate::magit::effective_menu_arguments(&t.s.ed, 'r')
            .iter()
            .any(|a| a == "--interactive"),
        "<Esc> must discard unsaved -i toggle"
    );

    // S2: `Plan::replay` attaches `After::RemoveFile` and `finish_git` deletes `.git/fred-rebase-todo-*`!
    crate::magit::options::set_for_test("magit-no-confirm = [\"rebase-published\"]\n");
    t.keys(" ms");
    magit_settle(&mut t);
    t.keys(" mRi");
    magit_settle(&mut t);
    let c2_line =
        t.s.ed
            .buf
            .text()
            .lines()
            .position(|l| l.ends_with(" c2"))
            .unwrap();
    t.s.ed.set_cursor(c2_line, 0);
    t.keys(".");
    magit_settle(&mut t);
    let todo_path =
        t.s.ed
            .rebase_todo
            .as_ref()
            .unwrap_or_else(|| panic!("expected rebase_todo; msg={}", t.msg()))
            .todo
            .clone();
    assert!(todo_path.exists());
    t.keys("ZZ");
    magit_settle(&mut t);
    t07_run_pending_git(&mut t, true);
    assert!(
        !todo_path.exists(),
        "fred-rebase-todo temp file must be deleted after replay finishes"
    );

    // I8: `SubsetStart` rejects non-ancestor commit!
    t07_git(
        t.dir.path(),
        &["checkout", "-qb", "side-unrel", &upstream_sha],
    );
    fs::write(t.dir.path().join("side.txt"), "s\n").unwrap();
    repo.stage_file(Path::new("side.txt")).unwrap();
    repo.read(&["commit", "-qm", "side commit"]).unwrap();
    let side_sha = t07_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    t07_git(t.dir.path(), &["checkout", "-q", "main"]);
    let err = repo
        .rebase_step(
            crate::magit::rebase::Op::SubsetStart(upstream_sha.clone()),
            std::slice::from_ref(&side_sha),
            &[],
        )
        .unwrap_err();
    assert!(err.contains("ancestor of HEAD"), "err={err}");

    // I1, I2, I3, M1, M2 + custom `core.commentChar = ;` in `git-rebase-mode`!
    repo.read(&["config", "core.commentChar", ";"]).unwrap();
    t.keys(" mRi");
    magit_settle(&mut t);
    let c1_line =
        t.s.ed
            .buf
            .text()
            .lines()
            .position(|l| l.ends_with(" c1"))
            .unwrap();
    t.s.ed.set_cursor(c1_line, 0);
    t.keys(".");
    magit_settle(&mut t);
    // Insert a `# Branch feat` style comment (`; Branch feat`) and `label foo ; subj`,
    // verify C-k does NOT uncomment `; Branch feat`, and `l` edits `label foo ; subj` cleanly!
    t.keys("gglfoo<Enter>");
    t.keys("gg\\o; Branch feat<Enter>label bar ; kept subject<Esc>\\");
    t.s.ed.set_cursor(1, 0);
    t.keys("<C-k>");
    assert_eq!(
        t.s.ed.buf.line(1),
        "; Branch feat",
        "C-k must NEVER uncomment arbitrary `; Branch` comments"
    );
    t.s.ed.set_cursor(2, 0);
    t.keys("l<Enter>");
    assert_eq!(
        t.s.ed.buf.line(2),
        "label bar ; kept subject",
        "l on label with comment trailer must preserve trailer without whitespace error"
    );
    // M1: `git-rebase-insert` (`y`) rejects a range `HEAD~1..HEAD`!
    t.keys("yHEAD~1..HEAD<Enter>");
    assert!(t.msg().contains("Unknown revision"), "msg={}", t.msg());
    // I3: `line_commit` rejects `merge dead` (no -C/-c), and `line_commit_with_cc` parses commented pick!
    assert_eq!(crate::magit::rebase::line_commit("merge dead"), None);
    assert_eq!(
        crate::magit::rebase::line_commit_with_cc("; pick abc1234 msg", Some(';')),
        Some("abc1234")
    );
    // Visual-mode `move-line-down` / `move-line-up`!
    t.s.ed.set_cursor(0, 0);
    let orig0 = t.s.ed.buf.line(0);
    t.keys("V<M-j>");
    assert_eq!(t.s.ed.buf.line(1), orig0);
    t.keys("<M-k><Esc>");
    assert_eq!(t.s.ed.buf.line(0), orig0);
    t.keys("ZQy<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("Rebase cancelled"), "msg={}", t.msg());
    let _ = repo.read(&["config", "--unset", "core.commentChar"]);

    // I10: `magit-merge-absorb` PR message includes `into <current>` on non-main branch!
    t07_git(t.dir.path(), &["checkout", "-qb", "release", &upstream_sha]);
    t07_git(t.dir.path(), &["checkout", "-qb", "pr-topic", "release"]);
    fs::write(t.dir.path().join("pr.txt"), "pr\n").unwrap();
    repo.stage_file(Path::new("pr.txt")).unwrap();
    repo.read(&["commit", "-qm", "pr change"]).unwrap();
    repo.read(&["config", "branch.pr-topic.pullRequest", "42"])
        .unwrap();
    t07_git(t.dir.path(), &["checkout", "-q", "release"]);
    fs::write(t.dir.path().join("rel.txt"), "rel\n").unwrap();
    repo.stage_file(Path::new("rel.txt")).unwrap();
    repo.read(&["commit", "-qm", "release commit"]).unwrap();
    t07_ask(&mut t, ":Magit magit-merge-absorb<Enter>", &["pr-topic"]);
    let msg = t07_git(t.dir.path(), &["log", "-1", "--format=%s"]);
    assert!(
        msg.contains("Merge branch 'pr-topic' into release [#42]"),
        "non-main PR absorb message must include 'into release': {msg}"
    );

    // C5: `magit-checkout-stage` stages the resolved file (`unmerged_files()` empty!)
    //     AND uses `git rm` on delete/modify conflicts (`DU`)!
    t07_git(t.dir.path(), &["checkout", "-q", "main"]);
    t07_git(t.dir.path(), &["checkout", "-qb", "cs-theirs"]);
    fs::write(t.dir.path().join("f.txt"), "theirs-cs\n").unwrap();
    fs::write(t.dir.path().join("c1.txt"), "modified-by-theirs\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.stage_file(Path::new("c1.txt")).unwrap();
    repo.read(&["commit", "-qm", "cs theirs"]).unwrap();
    t07_git(t.dir.path(), &["checkout", "-q", "main"]);
    fs::write(t.dir.path().join("f.txt"), "ours-cs\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    t07_git(t.dir.path(), &["rm", "-q", "c1.txt"]);
    repo.read(&["commit", "-qm", "cs ours"]).unwrap();
    let _ = t07_git_allow_fail(t.dir.path(), &["merge", "cs-theirs"]);
    assert!(repo.unmerged_files().contains(&"f.txt".to_owned()));
    assert!(repo.unmerged_files().contains(&"c1.txt".to_owned()));
    // Resolve `f.txt` with `--ours` -> runs `checkout --ours` AND `After::Git(["add", "-u", ...])`!
    t.keys(" ms");
    magit_settle(&mut t);
    let f_row =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .position(|r| {
                matches!(
                    &r.action,
                    Some(crate::magit::RowAction::File(p, crate::magit::Section::Conflicts))
                        if p == Path::new("f.txt")
                )
            })
            .expect("f.txt conflict row");
    t.s.ed.set_cursor(f_row, 0);
    t07_ask(&mut t, ":Magit magit-checkout-stage<Enter>", &["o"]);
    t07_run_pending_git(&mut t, true); // runs `checkout --ours` -> queues `add -u`!
    t07_run_pending_git(&mut t, true); // runs `add -u`!
    assert!(
        !repo.unmerged_files().contains(&"f.txt".to_owned()),
        "magit-checkout-stage --ours must stage f.txt"
    );
    // Resolve delete/modify (`DU`) `c1.txt` with `--ours` -> runs `git rm`!
    let c1_row =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .position(|r| {
                matches!(
                    &r.action,
                    Some(crate::magit::RowAction::File(p, crate::magit::Section::Conflicts))
                        if p == Path::new("c1.txt")
                )
            })
            .expect("c1.txt DU conflict row");
    t.s.ed.set_cursor(c1_row, 0);
    t07_ask(&mut t, ":Magit magit-checkout-stage<Enter>", &["o"]);
    t07_run_pending_git(&mut t, true);
    assert!(
        !repo.unmerged_files().contains(&"c1.txt".to_owned()),
        "magit-checkout-stage --ours on DU conflict must remove & resolve c1.txt"
    );
    t07_git(t.dir.path(), &["merge", "--abort"]);

    // I11: `ShowCommit` rejects invalid rev AND handles root commit; `Compare` validates;
    //      `'V'` `--tool=vimdiff` IS passed to `mergetool`!
    t07_ask(
        &mut t,
        ":Magit magit-ediff-show-commit<Enter>",
        &["no-such-rev-xyz"],
    );
    assert!(t.msg().contains("unknown revision"), "msg={}", t.msg());
    t07_ask(
        &mut t,
        ":Magit magit-ediff-show-commit<Enter>",
        &[&root_sha],
    );
    let inv = t.s.pending_git.take().expect("root commit difftool");
    assert!(
        inv.args
            .iter()
            .any(|a| a == "4b825dc642cb6eb9a060e54bf8d69288fbee4904"),
        "root commit difftool should diff against empty tree: {:?}",
        inv.args
    );
    let _ = t07_git_allow_fail(t.dir.path(), &["merge", "cs-theirs"]);
    t.keys(":Magit magit-git-mergetool<Enter>-tvimdiff<Enter><C-x>s<Esc>");
    t07_ask(&mut t, ":Magit magit-ediff-resolve-rest<Enter>", &["f.txt"]);
    let inv = t.s.pending_git.take().expect("mergetool with saved --tool");
    assert!(
        inv.args.iter().any(|a| a == "--tool=vimdiff"),
        "saved -t must be passed to mergetool: {:?}",
        inv.args
    );
    t07_git(t.dir.path(), &["merge", "--abort"]);

    // I13: Status sequence sections (`sequencer/todo` fallback on `--no-commit`)!
    let _ = t07_git_allow_fail(
        t.dir.path(),
        &["cherry-pick", "--no-commit", &side_sha, &c3],
    );
    t.keys(" ms");
    magit_settle(&mut t);
    let _ = t07_git_allow_fail(t.dir.path(), &["cherry-pick", "--abort"]);
    t07_git(t.dir.path(), &["reset", "--hard", "HEAD"]);
}
