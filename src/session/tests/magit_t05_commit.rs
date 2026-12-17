//! Magit acceptance scenarios, roadmap track 5 (docs/magit-roadmap.md):
//! magit-commit.el and git-commit.el.
#![allow(unused_imports)]
use super::*;

struct OptionsGuard;
impl Drop for OptionsGuard {
    fn drop(&mut self) {
        crate::magit::options::set_for_test("");
    }
}

fn t05_git(dir: &Path, args: &[&str]) -> String {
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

fn t05_setup(file: &str, content: &str) -> (T, crate::magit::repo::Repo) {
    crate::magit::options::set_for_test("");
    let t = T::open(Some(file), Some(content));
    magit_repo(&t);
    let repo = crate::magit::repo::Repo::discover(t.dir.path()).unwrap();
    repo.read(&["config", "user.name", "Fred"]).unwrap();
    repo.read(&["config", "user.email", "fred@example.test"])
        .unwrap();
    repo.stage_file(Path::new(file)).unwrap();
    repo.read(&["commit", "-qm", "initial commit"]).unwrap();
    (t, repo)
}

fn t05_run_pending_git(t: &mut T) {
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
    assert!(res.is_ok(), "pending_git {:?} failed: {res:?}", inv.args);
    t.s.finish_git(inv, res);
    magit_settle(t);
}

fn t05_draw(ed: &Editor) -> ratatui::buffer::Buffer {
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 24)).unwrap();
    let mut view = crate::ui::View::default();
    let mut hl = crate::highlight::Highlighter::new("base16-ocean.dark", true).unwrap();
    let cfg = Config::default();
    term.draw(|f| {
        crate::ui::draw(
            f,
            ed,
            &mut view,
            &mut hl,
            &cfg,
            std::time::Duration::from_secs(1),
        )
    })
    .unwrap();
    term.backend().buffer().clone()
}

fn t05_wait_file(path: &Path) -> bool {
    for _ in 0..80 {
        if path.exists() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    path.exists()
}

#[test]
fn magit_t05_commit_create_amend_extend_reword_and_options() {
    let _opts = OptionsGuard;
    let (mut t, repo) = t05_setup("a.txt", "v1\n");

    let post_commit_marker = t.dir.path().join(".post-commit-fired");
    let post_finish_marker = t.dir.path().join(".post-finish-fired");

    // 1. `magit-commit-ask-to-stage = false` refuses commit when nothing is staged.
    crate::magit::options::set_for_test("magit-commit-ask-to-stage = false\n");
    fs::write(t.dir.path().join("a.txt"), "v2\n").unwrap();
    t.keys(" mcc");
    magit_settle(&mut t);
    assert!(t.msg().contains("Nothing staged"), "msg={}", t.msg());
    assert!(t.s.ed.commit_repo.is_none());

    // 2. `magit-commit-ask-to-stage = "stage"` auto-adds `--all`, AND `magit-commit-show-diff = true`
    //    opens a side split diff window keeping focus in the draft!
    crate::magit::options::set_for_test(&format!(
        "magit-commit-ask-to-stage = \"stage\"\n\
         magit-commit-show-diff = true\n\
         git-commit-post-finish-hook = [\"touch {}\"]\n\
         magit-post-commit-hook = [\"touch {}\"]\n",
        post_finish_marker.display(),
        post_commit_marker.display(),
    ));
    t.keys(" mcc");
    magit_settle(&mut t);
    assert!(t.s.ed.commit_repo.is_some());
    assert_eq!(
        t.s.windows.len(),
        2,
        "magit-commit-show-diff = true should open a side diff split"
    );
    // Test `--cleanup=scissors`: comments and scissors in the draft are stripped by Git!
    t.keys("iSecond commit\n\n# ignored comment\n# ------------------------ >8 ------------------------\ndiff --git a/a.txt b/a.txt\n+noise<Esc>");
    // Test infix sync INSIDE an open draft: set `-A` author and `-D` date and `-S` empty gpg-sign, then unset `-S`!
    t.keys(" mc-ABob <bob@example.test><Enter>-D2020-01-02 03:04:05 +0000<Enter>-S<Enter>");
    assert!(
        t.s.ed
            .commit_args
            .iter()
            .any(|a| a == "--author=Bob <bob@example.test>"),
        "commit_args={:?}",
        t.s.ed.commit_args
    );
    assert!(
        t.s.ed
            .commit_args
            .iter()
            .any(|a| a == "--date=2020-01-02 03:04:05 +0000"),
        "commit_args={:?}",
        t.s.ed.commit_args
    );
    assert!(
        t.s.ed.commit_args.iter().any(|a| a == "--gpg-sign="),
        "empty -S should enable --gpg-sign=: {:?}",
        t.s.ed.commit_args
    );
    // Toggle -S off and submit via `c` (also exercise -v toggle off/on and -R off)!
    t.keys("-S-v-vc");
    t05_run_pending_git(&mut t);
    assert_eq!(
        t.s.windows.len(),
        1,
        "finishing commit must close the side diff split"
    );
    let log_msg = t05_git(t.dir.path(), &["log", "-1", "--format=%B"]);
    assert_eq!(log_msg.trim(), "Second commit");
    assert!(!log_msg.contains("ignored comment") && !log_msg.contains("noise"));
    assert_eq!(
        t05_git(t.dir.path(), &["log", "-1", "--format=%an <%ae>"]).trim(),
        "Bob <bob@example.test>"
    );
    assert_eq!(
        t05_git(t.dir.path(), &["log", "-1", "--format=%ai"]).trim(),
        "2020-01-02 03:04:05 +0000",
        "-D must set the committed author date"
    );
    assert!(
        t05_wait_file(&post_finish_marker),
        "git-commit-post-finish-hook should fire after draft commit"
    );
    assert!(
        !post_commit_marker.exists(),
        "magit-post-commit-hook must NOT fire on draft commit"
    );

    // 3. `magit-commit-show-diff = false` does NOT open a split window; `-R` (`--reset-author`)
    //    on `ca` (amend) resets author back to Fred; `-c` preserves author & date!
    crate::magit::options::set_for_test("magit-commit-show-diff = false\n");
    let bob_commit = t05_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    t.keys(" mc-Ra");
    magit_settle(&mut t);
    assert!(t.s.ed.commit_repo.is_some());
    assert_eq!(
        t.s.windows.len(),
        1,
        "magit-commit-show-diff = false must not open a side diff split"
    );
    // Finish directly from Insert mode using `C-c C-c`!
    t.keys("ccReset author commit<C-c><C-c>");
    t05_run_pending_git(&mut t);
    assert_eq!(
        t05_git(t.dir.path(), &["log", "-1", "--format=%an"]).trim(),
        "Fred"
    );
    // Reedit `-c <bob_commit>` preserves Bob's message AND author (from Status)!
    t.keys(" ms");
    magit_settle(&mut t);
    t.keys(&format!("c-e-c{bob_commit}<Enter>c"));
    magit_settle(&mut t);
    assert!(
        t.s.ed.buf.text().contains("Second commit"),
        "msg={:?} buf={:?}",
        t.msg(),
        t.s.ed.buf.text()
    );
    t.keys("<C-c><C-c>");
    t05_run_pending_git(&mut t);
    assert_eq!(
        t05_git(t.dir.path(), &["log", "-1", "--format=%an <%ae>"]).trim(),
        "Bob <bob@example.test>"
    );
    assert_eq!(
        t05_git(t.dir.path(), &["log", "-1", "--format=%ai"]).trim(),
        "2020-01-02 03:04:05 +0000",
        "-D must set the committed author date"
    );

    // 4. `magit-commit-extend` (`c e`) with `magit-commit-extend-override-date = false`,
    //    `magit-commit-ask-to-stage = true`, AND `magit-post-commit-hook` firing!
    t05_git(
        t.dir.path(),
        &[
            "-c",
            "user.name=Fred",
            "commit",
            "--amend",
            "--allow-empty",
            "--no-edit",
            "--date=2019-05-05 05:05:05 +0000",
        ],
    );
    let fixed_date = "1557032705 +0000";
    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(t.dir.path())
        .env("GIT_COMMITTER_DATE", fixed_date)
        .args(["commit", "--amend", "--allow-empty", "--no-edit"])
        .status()
        .unwrap();
    assert!(status.success());
    let orig_cdate = t05_git(t.dir.path(), &["log", "-1", "--format=%ct"])
        .trim()
        .to_owned();
    let _ = fs::remove_file(&post_commit_marker);
    crate::magit::options::set_for_test(&format!(
        "magit-commit-extend-override-date = false\n\
         magit-commit-ask-to-stage = true\n\
         magit-post-commit-hook = [\"touch {}\"]\n",
        post_commit_marker.display(),
    ));
    fs::write(t.dir.path().join("a.txt"), "v3-extended\n").unwrap();
    // Unstaged only -> `c e` asks `Nothing staged. Commit all uncommitted changes?`, answer `y`!
    t.keys(" mce");
    magit_settle(&mut t);
    t.keys("y<Enter>");
    magit_settle(&mut t);
    t05_run_pending_git(&mut t);
    assert_eq!(
        t05_git(t.dir.path(), &["log", "-1", "--format=%ct"]).trim(),
        orig_cdate,
        "extend with override-date=false must preserve committer date"
    );
    assert!(
        t05_wait_file(&post_commit_marker),
        "magit-post-commit-hook must fire after magit-commit-extend"
    );

    // 5. `magit-commit-reword` (`c w`) with `magit-commit-reword-override-date = false` preserves date!
    crate::magit::options::set_for_test(
        "magit-commit-reword-override-date = false\nmagit-commit-show-diff = false\n",
    );
    t.keys(" mcw");
    magit_settle(&mut t);
    assert!(t.s.ed.commit_repo.is_some());
    t.keys("ccReworded keeping date<Esc><C-c><C-c>");
    t05_run_pending_git(&mut t);
    assert_eq!(
        t05_git(t.dir.path(), &["log", "-1", "--format=%s"]).trim(),
        "Reworded keeping date"
    );
    assert_eq!(
        t05_git(t.dir.path(), &["log", "-1", "--format=%ct"]).trim(),
        orig_cdate,
        "reword with override-date=false must preserve committer date"
    );

    // 6. `magit-published-branches` + `amend-published` guard on `extend`, `amend`, `reword`!
    t05_git(t.dir.path(), &["branch", "pub-main"]);
    crate::magit::options::set_for_test(
        "magit-published-branches = [\"pub-main\"]\nmagit-commit-show-diff = false\n",
    );
    // Reword on published HEAD asks first; answering `n` aborts, `y` opens draft!
    t.keys(" mcw");
    magit_settle(&mut t);
    assert!(
        matches!(&t.s.ed.mode, Mode::Command(cl) if cl.prompt.contains("already been published"))
    );
    t.keys("n<Enter>");
    assert!(t.s.ed.commit_repo.is_none());
    t.keys(" mcw");
    magit_settle(&mut t);
    t.keys("y<Enter>");
    magit_settle(&mut t);
    assert!(t.s.ed.commit_repo.is_some());
    t.keys("<C-c><C-k>"); // abort draft cleanly
    // Amend on published HEAD asks too!
    t.keys(" mca");
    magit_settle(&mut t);
    assert!(
        matches!(&t.s.ed.mode, Mode::Command(cl) if cl.prompt.contains("already been published"))
    );
    t.keys("n<Enter>");
    // Extend on published HEAD asks too (with staged change)!
    fs::write(t.dir.path().join("a.txt"), "v4\n").unwrap();
    repo.stage_file(Path::new("a.txt")).unwrap();
    t.keys(" mce");
    magit_settle(&mut t);
    assert!(
        matches!(&t.s.ed.mode, Mode::Command(cl) if cl.prompt.contains("already been published"))
    );
    t.keys("n<Enter>");
    // `magit-no-confirm = ["amend-published"]` skips the prompt!
    crate::magit::options::set_for_test(
        "magit-published-branches = [\"pub-main\"]\n\
         magit-no-confirm = [\"amend-published\"]\n\
         magit-commit-show-diff = false\n",
    );
    t.keys(" mca");
    magit_settle(&mut t);
    assert!(t.s.ed.commit_repo.is_some());
    t.keys("<C-c><C-k>");

    // 7. `commit.template` seeds a blank commit draft!
    let tpl = t.dir.path().join(".gitmessage");
    fs::write(&tpl, "Template summary:\n\n# template hint\n").unwrap();
    t05_git(
        t.dir.path(),
        &["config", "commit.template", tpl.to_str().unwrap()],
    );
    crate::magit::options::set_for_test("magit-commit-show-diff = false\n");
    t.keys(" mcc");
    magit_settle(&mut t);
    assert!(
        t.s.ed.buf.text().contains("Template summary:"),
        "commit.template should seed blank draft:\n{}",
        t.s.ed.buf.text()
    );
    t.keys("<C-c><C-k>");
}

#[test]
fn magit_t05_fixup_squash_instant_reshelve_and_absorb() {
    let _opts = OptionsGuard;
    use crate::magit::RowAction;
    let (mut t, repo) = t05_setup("f.txt", "line1\n");
    let c1 = t05_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    fs::write(t.dir.path().join("f.txt"), "line1\nline2\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "second commit"]).unwrap();
    let c2 = t05_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();

    // 1. Pre-check order: `c f` with nothing staged & ask-to-stage=false errors WITHOUT opening log-select!
    crate::magit::options::set_for_test("magit-commit-ask-to-stage = false\n");
    fs::write(t.dir.path().join("f.txt"), "line1\nline2\nunstaged\n").unwrap();
    t.keys(" mcf");
    magit_settle(&mut t);
    assert!(t.msg().contains("Nothing staged"), "msg={}", t.msg());
    assert!(t.s.ed.magit.as_ref().is_none_or(|v| v.select.is_none()));

    // 2. `magit-commit-squash-confirm = false` uses commit at point immediately without log-select!
    repo.stage_file(Path::new("f.txt")).unwrap();
    crate::magit::options::set_for_test("magit-commit-squash-confirm = false\n");
    t.keys(" mll");
    magit_settle(&mut t);
    let c1_row =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .position(|r| r.action == Some(RowAction::Commit(c1.clone())))
            .expect("c1 row");
    t.s.ed.set_cursor(c1_row, 0);
    // `c s` (`magit-commit-squash`) directly creates squash! commit targeting c1!
    t.keys("cs");
    magit_settle(&mut t);
    t05_run_pending_git(&mut t);
    assert_eq!(
        t05_git(t.dir.path(), &["log", "-1", "--format=%s"]).trim(),
        "squash! initial commit"
    );

    // 3. Exercise `alter` (`c A`), `augment` (`c n`), `revise` (`c W`) producing exact `--fixup=`/`--squash=` args!
    for (key, need_stage, want_flag) in [
        ("cA", true, format!("--fixup=amend:{c2}")),
        ("cn", true, format!("--squash={c2}")),
        ("cW", false, format!("--fixup=reword:{c2}")),
    ] {
        if need_stage {
            fs::write(t.dir.path().join("f.txt"), format!("edit-{key}\n")).unwrap();
            repo.stage_file(Path::new("f.txt")).unwrap();
        }
        t.keys(" mll");
        magit_settle(&mut t);
        let row =
            t.s.ed
                .magit
                .as_ref()
                .unwrap()
                .rows
                .iter()
                .position(|r| r.action == Some(RowAction::Commit(c2.clone())))
                .expect("c2 row");
        t.s.ed.set_cursor(row, 0);
        t.keys(key);
        magit_settle(&mut t);
        let inv = t.s.pending_git.take().expect("commit editor invocation");
        assert!(
            inv.args.iter().any(|a| a == want_flag.as_str()),
            "key={key} args={:?}",
            inv.args
        );
        assert!(inv.args.iter().any(|a| a == "--edit"));
        // Unstage & restore so next op starts clean
        let _ = repo.read(&["reset", "-q", "HEAD", "--", "f.txt"]);
        let _ = repo.read(&["checkout", "--", "f.txt"]);
    }

    // 4. `instant-fixup` (`c F`) and `instant-squash` (`c S`) on a NON-ANCESTOR commit:
    //    prompts `[c]reate without rebasing, [s]elect other, [a]bort`!
    t05_git(t.dir.path(), &["checkout", "-qb", "other", &c1]);
    fs::write(t.dir.path().join("other.txt"), "o\n").unwrap();
    repo.stage_file(Path::new("other.txt")).unwrap();
    repo.read(&["commit", "-qm", "other branch commit"])
        .unwrap();
    let other_id = t05_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    t05_git(t.dir.path(), &["checkout", "-q", "main"]);
    fs::write(t.dir.path().join("f.txt"), "for-instant\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    // Call commit_step directly for non-ancestor instant-squash: `a` aborts, `c` creates without rebasing!
    let next = repo
        .commit_step(
            crate::magit::commit::Op::InstantSquash,
            std::slice::from_ref(&other_id),
            &[],
        )
        .unwrap();
    let na_op = match next {
        crate::magit::branch::Next::Ask(crate::magit::Question::Commit(op), prompts, _) => {
            assert!(prompts[0].contains("[c]reate without rebasing"));
            op
        }
        other => panic!("expected NotAncestor prompt, got {other:?}"),
    };
    assert!(
        repo.commit_step(na_op.clone(), &["a".into()], &[]).is_err(),
        "a should abort"
    );
    match repo.commit_step(na_op, &["c".into()], &[]).unwrap() {
        crate::magit::branch::Next::GitEditor(argv) => {
            assert!(argv.iter().any(|a| a == &format!("--squash={other_id}")));
            assert!(!argv.iter().any(|a| a == "--autosquash"));
        }
        other => panic!("c should create squash without rebase, got {other:?}"),
    }

    // 5. Real `instant-fixup` (`c F`) and `instant-squash` (`c S`) via dispatch + `magit-post-commit-hook`!
    let _ = repo.read(&["reset", "-q", "HEAD", "--", "f.txt"]);
    let _ = repo.read(&["checkout", "--", "f.txt"]);
    fs::write(t.dir.path().join("extra.txt"), "clean-instant\n").unwrap();
    repo.stage_file(Path::new("extra.txt")).unwrap();
    let hook_marker = t.dir.path().join(".instant-hook");
    crate::magit::options::set_for_test(&format!(
        "magit-commit-squash-confirm = true\n\
         magit-post-commit-hook = [\"touch {}\"]\n",
        hook_marker.display(),
    ));
    t.keys(" mcF");
    magit_settle(&mut t);
    // Log-select opened; pick HEAD commit with `.`!
    assert!(t.s.ed.magit.as_ref().is_some_and(|v| v.select.is_some()));
    t.keys(".");
    magit_settle(&mut t);
    t05_run_pending_git(&mut t);
    assert!(
        t05_wait_file(&hook_marker),
        "magit-post-commit-hook must fire after instant-fixup!"
    );
    // Also exercise `c S` (`magit-commit-instant-squash`) selection & abort with `q`.
    fs::write(t.dir.path().join("f.txt"), "for-instant-squash\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    t.keys(" mcS");
    magit_settle(&mut t);
    assert!(t.s.ed.magit.as_ref().is_some_and(|v| v.select.is_some()));
    t.keys("q");
    assert_eq!(t.msg(), "Abort");

    // 6. `magit-commit-reshelve` (`:Magit magit-commit-reshelve`) updates committer & author date!
    let _ = repo.read(&["reset", "-q", "HEAD", "--", "f.txt"]);
    t.keys(":Magit magit-commit-reshelve<Enter>");
    magit_settle(&mut t);
    t.keys("2021-06-07 08:09:10 +0000<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t05_git(t.dir.path(), &["log", "-1", "--format=%ai"]).trim(),
        "2021-06-07 08:09:10 +0000"
    );

    // 7. `magit-commit-absorb-modules` (`:Magit magit-commit-absorb-modules`): pre-check errors when no modified modules!
    t.keys(":Magit magit-commit-absorb-modules<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("no modified modules"), "msg={}", t.msg());

    // 8. `magit-commit-absorb` (`'A'` menu: `-f`, `-v`, `x`) and `magit-commit-autofixup` (`'H'` menu: `-c`, `-s`, `-v`, `x`)!
    // Exercise infix validation on `-c` (`--context=`) and `-s` (`--strict=`) and `-v` (`-vv`)!
    t.keys(":Magit magit-commit-autofixup<Enter>");
    assert_eq!(t.s.ed.magit_menu, Some('H'));
    t.keys("-cbad<Enter>");
    assert!(t.msg().contains("non-negative integer"), "msg={}", t.msg());
    t.keys("-c2<Enter>-s1<Enter>-v-v");
    let h_args = crate::magit::menu_arguments(&t.s.ed, 'H');
    assert!(h_args.contains(&"--context=2".to_owned()), "{h_args:?}");
    assert!(h_args.contains(&"--strict=1".to_owned()), "{h_args:?}");
    assert!(h_args.contains(&"-vv".to_owned()), "{h_args:?}");
    // Running `x` with unstaged changes: pre-checks tool availability BEFORE log-select!
    let has_autofixup = crate::magit::commit::git_exec_exists(&repo, "git-autofixup");
    t.keys("x");
    magit_settle(&mut t);
    if has_autofixup {
        assert!(t.s.ed.magit.as_ref().is_some_and(|v| v.select.is_some()));
        t.keys(".");
        magit_settle(&mut t);
        let inv = t.s.pending_git.take().expect("git-autofixup invocation");
        assert!(
            inv.args.iter().any(|a| a == "autofixup"),
            "args={:?}",
            inv.args
        );
    } else {
        assert!(
            t.msg().contains("git-autofixup"),
            "missing git-autofixup must error before log-select, msg={}",
            t.msg()
        );
        assert!(t.s.ed.magit.as_ref().is_none_or(|v| v.select.is_none()));
    }
    // Same for `magit-commit-absorb` (`'A'` menu: `-f`, `-v`, `x`)!
    let has_absorb = crate::magit::commit::git_exec_exists(&repo, "git-absorb");
    t.keys(":Magit magit-commit-absorb<Enter>");
    assert_eq!(t.s.ed.magit_menu, Some('A'));
    t.keys("-f-v-v");
    let a_args = crate::magit::menu_arguments(&t.s.ed, 'A');
    assert!(a_args.contains(&"--force".to_owned()), "{a_args:?}");
    assert!(a_args.contains(&"--verbose".to_owned()), "{a_args:?}");
    t.keys("x");
    magit_settle(&mut t);
    if has_absorb {
        assert!(t.s.ed.magit.as_ref().is_some_and(|v| v.select.is_some()));
        t.keys(".");
        magit_settle(&mut t);
        let inv = t.s.pending_git.take().expect("git-absorb invocation");
        assert!(
            inv.args.iter().any(|a| a == "absorb"),
            "args={:?}",
            inv.args
        );
    } else {
        assert!(
            t.msg().contains("git-absorb"),
            "missing git-absorb must error before log-select, msg={}",
            t.msg()
        );
        assert!(t.s.ed.magit.as_ref().is_none_or(|v| v.select.is_none()));
    }
}

#[test]
fn magit_t05_git_commit_trailers_history_search_style_and_modes() {
    let _opts = OptionsGuard;
    let (mut t, repo) = t05_setup("code.rs", "fn alpha() {\n    1\n}\n");
    fs::write(t.dir.path().join("code.rs"), "fn alpha() {\n    2\n}\n").unwrap();
    repo.stage_file(Path::new("code.rs")).unwrap();
    repo.read(&["commit", "-qm", "alpha history entry"])
        .unwrap();
    fs::write(t.dir.path().join("code.rs"), "fn alpha() {\n    3\n}\n").unwrap();
    repo.stage_file(Path::new("code.rs")).unwrap();

    crate::magit::options::set_for_test(
        "magit-commit-show-diff = false\n\
         git-commit-use-local-message-ring = true\n",
    );
    t.keys(" mcc");
    magit_settle(&mut t);
    assert!(t.s.ed.commit_repo.is_some());

    // 1. Inserting a trailer into an EMPTY draft keeps a blank line 0 (does NOT become summary line)!
    t.keys("<C-c><C-s>");
    assert!(
        t.s.ed.buf.line(0).trim().is_empty(),
        "empty draft trailer must keep blank summary line: {:?}",
        t.s.ed.buf.text()
    );
    assert!(
        t.s.ed
            .buf
            .text()
            .contains("Signed-off-by: Fred <fred@example.test>")
    );

    // 2. Test ALL 10 trailer commands (direct keys + menu '&' including `C-i` Suggested! + :Magit) + invalid input!
    t.keys("ggccMy summary<Esc>");
    for (cmd, want) in [
        (
            ":Magit git-commit-ack<Enter>",
            "Acked-by: Fred <fred@example.test>",
        ),
        (
            ":Magit git-commit-modified<Enter>",
            "Modified-by: Fred <fred@example.test>",
        ),
        (
            ":Magit git-commit-review<Enter>",
            "Reviewed-by: Fred <fred@example.test>",
        ),
        (
            ":Magit git-commit-signoff<Enter>",
            "Signed-off-by: Fred <fred@example.test>",
        ),
        (
            ":Magit git-commit-test<Enter>",
            "Tested-by: Fred <fred@example.test>",
        ),
    ] {
        t.keys(cmd);
        assert!(
            t.s.ed.buf.text().contains(want),
            "cmd={cmd} text={:?}",
            t.s.ed.buf.text()
        );
    }
    // Someone-else trailers via :Magit AND via menu `'&'` including `C-i` (Tab -> Suggested-by)!
    for (cmd, input, want) in [
        (
            ":Magit git-commit-cc<Enter>",
            "Alice <a@ex.test><Enter>",
            "Cc: Alice <a@ex.test>",
        ),
        (
            ":Magit git-commit-reported<Enter>",
            "Bob <b@ex.test><Enter>",
            "Reported-by: Bob <b@ex.test>",
        ),
        (
            ":Magit git-commit-suggested<Enter>",
            "Cara <c@ex.test><Enter>",
            "Suggested-by: Cara <c@ex.test>",
        ),
        (
            ":Magit git-commit-co-authored<Enter>",
            "Dan <d@ex.test><Enter>",
            "Co-authored-by: Dan <d@ex.test>",
        ),
        (
            ":Magit git-commit-co-developed<Enter>",
            "Eve <e@ex.test><Enter>",
            "Co-developed-by: Eve <e@ex.test>",
        ),
    ] {
        t.keys(cmd);
        t.keys(input);
        assert!(
            t.s.ed.buf.text().contains(want),
            "cmd={cmd} text={:?}",
            t.s.ed.buf.text()
        );
    }
    // Menu `'&'` `C-i` (Tab) must reach `Suggested-by` AND reject malformed ident!
    t.keys(":Magit git-commit-insert-pseudo-header<Enter>");
    assert_eq!(t.s.ed.magit_menu, Some('&'));
    t.keys("<Tab>not-an-email<Enter>");
    assert!(t.msg().contains("Invalid input"), "msg={}", t.msg());
    t.keys("<C-c><Tab><Tab>Zed <z@ex.test><Enter>");
    assert!(t.s.ed.buf.text().contains("Suggested-by: Zed <z@ex.test>"));

    // 3. `git-commit-insert-changelog-gnu` and `git-commit-insert-changelog-plain`!
    t.keys("ggo<Esc>:Magit git-commit-insert-changelog-gnu<Enter>");
    assert!(
        t.s.ed.buf.text().contains("* code.rs (alpha):"),
        "gnu changelog missing:\n{}",
        t.s.ed.buf.text()
    );
    t.keys(":Magit git-commit-insert-changelog-plain<Enter>");
    assert!(
        t.s.ed.buf.text().contains("code.rs:\n  `alpha'"),
        "plain changelog missing:\n{}",
        t.s.ed.buf.text()
    );

    // 4. `git-commit-save-message`, `prev`/`next` preserving `#` comments, AND real search (`C-c M-p` / `C-c M-n`)!
    t.keys(":Magit git-commit-save-message<Enter>");
    assert_eq!(t.msg(), "Message saved");
    // Put a comment block at the bottom and cycle with prev/next -> comments preserved!
    crate::magit::message::replace_text(
        &mut t.s.ed,
        "draft-body\n\n# Please enter the commit message\n# On branch main\n",
    );
    t.keys(":Magit git-commit-prev-message<Enter>");
    assert!(
        t.s.ed.buf.text().contains("My summary") && t.s.ed.buf.text().contains("# On branch main"),
        "prev-message must preserve comments:\n{}",
        t.s.ed.buf.text()
    );
    t.keys(":Magit git-commit-search-message-backward<Enter>alpha<Enter>");
    assert!(
        t.s.ed.buf.text().contains("alpha history entry")
            && t.s.ed.buf.text().contains("# On branch main"),
        "search-backward should jump to alpha entry keeping comments:\n{}",
        t.s.ed.buf.text()
    );
    t.keys(":Magit git-commit-search-message-forward<Enter>My summary<Enter>");
    assert!(
        t.s.ed.buf.text().contains("My summary"),
        "search-forward should find My summary:\n{}",
        t.s.ed.buf.text()
    );
    t.keys(":Magit git-commit-next-message<Enter>");
    assert!(t.s.ed.buf.text().contains("draft-body"));

    // 5. `git-commit-finish-query-functions`, `git-commit-style-convention-checks`,
    //    `git-commit-summary-max-length`, AND raw line-2 `#` comment non-false-positive!
    crate::magit::message::replace_text(&mut t.s.ed, "Short summary\n# comment on line 2\nBody\n");
    assert!(
        crate::magit::message::style_questions_for(&t.s.ed).is_empty(),
        "comment on line 2 must NOT trigger non-empty-second-line"
    );
    crate::magit::options::set_for_test(
        "git-commit-finish-query-functions = [\"git-commit-check-style-conventions\"]\n\
         git-commit-style-convention-checks = [\"overlong-summary-line\", \"non-empty-second-line\"]\n\
         git-commit-summary-max-length = 15\n\
         git-commit-trailers = [\"Custom-Tag\"]\n",
    );
    crate::magit::message::replace_text(
        &mut t.s.ed,
        "[wip] summary is definitely over fifteen chars\nSecond line not empty\n\nCustom-Tag: hello\n# comment line\n",
    );
    // Exact row/column highlighting check via TestBackend!
    let buf = t05_draw(&t.s.ed);
    let row_text =
        |y: u16| -> String { (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect() };
    let sum_y = (0..buf.area.height)
        .find(|&y| row_text(y).contains("[wip] summary"))
        .expect("summary row");
    let sum_col = row_text(sum_y).find("[wip]").expect("[wip] col") as u16;
    assert_eq!(
        buf[(sum_col + 1, sum_y)].fg,
        ratatui::style::Color::Yellow,
        "[wip] keyword must paint Yellow"
    );
    assert_eq!(
        buf[(sum_col + 7, sum_y)].fg,
        ratatui::style::Color::Cyan,
        "summary chars <= max must paint Cyan"
    );
    assert_eq!(
        buf[(sum_col + 16, sum_y)].fg,
        ratatui::style::Color::Red,
        "summary tail > max must paint Red"
    );
    assert!(
        buf[(sum_col + 16, sum_y)]
            .modifier
            .contains(ratatui::style::Modifier::BOLD),
        "summary tail > max must be BOLD"
    );
    let line2_y = sum_y + 1;
    let line2_col = row_text(line2_y).find("Second").expect("line2 col") as u16;
    assert_eq!(buf[(line2_col, line2_y)].fg, ratatui::style::Color::Red);
    assert!(
        buf[(line2_col, line2_y)]
            .modifier
            .contains(ratatui::style::Modifier::BOLD)
    );
    let tr_y = (0..buf.area.height)
        .find(|&y| row_text(y).contains("Custom-Tag:"))
        .expect("trailer row");
    let tr_col = row_text(tr_y).find("Custom-Tag:").expect("trailer col") as u16;
    assert_eq!(buf[(tr_col, tr_y)].fg, ratatui::style::Color::Blue);
    assert!(
        buf[(tr_col, tr_y)]
            .modifier
            .contains(ratatui::style::Modifier::BOLD)
    );
    assert_eq!(buf[(tr_col + 13, tr_y)].fg, ratatui::style::Color::Green);
    let cm_y = (0..buf.area.height)
        .find(|&y| row_text(y).contains("# comment line"))
        .expect("comment row");
    let cm_col = row_text(cm_y).find("# comment").expect("comment col") as u16;
    assert_eq!(buf[(cm_col, cm_y)].fg, ratatui::style::Color::DarkGray);

    // Trying to commit asks overlong question -> answering `n` cancels!
    t.keys("<C-c><C-c>");
    assert!(
        matches!(&t.s.ed.mode, Mode::Command(cl) if cl.prompt.contains("Summary line is too long")),
        "mode={:?}",
        t.s.ed.mode
    );
    t.keys("n<Enter>");
    assert_eq!(t.msg(), "Commit canceled");

    // Disabling `git-commit-finish-query-functions = []` bypasses style checks!
    crate::magit::options::set_for_test("git-commit-finish-query-functions = []\n");
    t.keys("<C-c><C-c>");
    assert!(
        t.s.pending_git.is_some(),
        "empty git-commit-finish-query-functions should skip style checks"
    );
    t.s.pending_git = None;

    // 6. `magit-commit-add-log` (`C`) reuses the ALREADY-OPEN draft buffer even from Status!
    t.keys(" ms");
    magit_settle(&mut t);
    let file_row = t
        .s
        .ed
        .magit
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .position(|r| matches!(&r.action, Some(crate::magit::RowAction::File(p, _)) if p == Path::new("code.rs")))
        .expect("code.rs row");
    t.s.ed.set_cursor(file_row, 0);
    t.keys("C");
    magit_settle(&mut t);
    assert!(t.s.ed.commit_repo.is_some());
    assert!(
        t.s.ed.buf.text().contains("* code.rs:"),
        "C must reuse open draft and insert changelog:\n{}",
        t.s.ed.buf.text()
    );

    // 7. `C-c C-d` second press on non-amend draft says "No alternative diff while committing"!
    t.keys("<C-c><C-d>");
    magit_settle(&mut t);
    assert!(
        t.s.ed.magit.is_some(),
        "first C-c C-d should open diff, got msg={:?}",
        t.msg()
    );
    t.keys("<C-c><C-d>");
    magit_settle(&mut t);
    assert!(
        t.msg().contains("No alternative diff"),
        "kind={:?} msg={:?}",
        t.s.ed.magit.as_ref().map(|v| &v.kind),
        t.msg()
    );
    t.keys("q");

    // 8. `C-c C-k` aborts draft AND auto-saves its message to the ring!
    crate::magit::message::replace_text(&mut t.s.ed, "aborted-but-saved-msg\n");
    t.keys("<C-c><C-k>");
    assert!(t.msg().contains("Message saved"), "msg={}", t.msg());
    assert!(
        crate::magit::message::saved_messages(&repo)
            .iter()
            .any(|m| m.contains("aborted-but-saved-msg")),
        "C-c C-k must save message to ring"
    );

    // 9. `git-commit-mode`, `git-commit-mode-menu`, `global-git-commit-mode` (option false/true,
    //    `:Magit` toggle, `MSG` filename, AND `C-c C-k` exiting with `exit_code = 1` on `$GIT_EDITOR`)!
    t.keys(":Magit git-commit-mode-menu<Enter>");
    assert_eq!(t.s.ed.magit_menu, Some('C'));
    t.keys("<Esc>");
    let plain = t.dir.path().join("notes.txt");
    fs::write(&plain, "plain\n").unwrap();
    t.keys(&format!(":e! {}<Enter>", plain.display()));
    assert!(t.s.ed.commit_repo.is_none());
    t.keys(":Magit git-commit-mode<Enter>");
    assert!(t.s.ed.commit_repo.is_some());
    t.keys(":Magit git-commit-mode<Enter>");
    assert!(t.s.ed.commit_repo.is_none());

    // `global-git-commit-mode = false` prevents auto-attach on `.git/MSG`; toggling enables it!
    crate::magit::options::set_for_test("global-git-commit-mode = false\n");
    let msg_file = t.dir.path().join(".git/MSG");
    fs::write(&msg_file, "external msg\n").unwrap();
    t.keys(&format!(":e! {}<Enter>", msg_file.display()));
    assert!(
        t.s.ed.commit_repo.is_none(),
        "global-git-commit-mode=false must not auto-attach"
    );
    t.keys(":Magit global-git-commit-mode<Enter>");
    assert_eq!(t.msg(), "Global Git-Commit mode enabled");
    t.keys(&format!(":e! {}<Enter>", msg_file.display()));
    assert!(
        t.s.ed.commit_repo.is_some(),
        "global-git-commit-mode enabled should auto-attach on .git/MSG"
    );
    // `C-c C-k` on external `$GIT_EDITOR` message sets `quit = true` AND `exit_code = 1`!
    t.keys("<C-c><C-k>");
    assert!(t.s.quit);
    assert_eq!(t.s.exit_code, 1);
}

#[test]
fn magit_t05_review_regressions() {
    let _opts = OptionsGuard;
    let (mut t, repo) = t05_setup("a.txt", "base\n");
    let c1 = t05_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();

    // C2 + S3: `-C` (`--reuse-message=`) survives `DraftAll` AND rejects flag-like/invalid rev!
    fs::write(t.dir.path().join("a.txt"), "unstaged-1\n").unwrap();
    crate::magit::options::set_for_test(
        "magit-commit-ask-to-stage = true\nmagit-commit-show-diff = false\n",
    );
    t.keys(" ms");
    magit_settle(&mut t);
    t.keys("c-C--help<Enter>c");
    magit_settle(&mut t);
    t.keys("y<Enter>");
    magit_settle(&mut t);
    assert!(
        t.msg().contains("unknown commit"),
        "invalid -C rev must be rejected, msg={}",
        t.msg()
    );
    assert!(t.s.pending_git.is_none());
    // Valid `-C <c1>` survives `DraftAll` and commits directly with verified OID & `--all`!
    t.keys(&format!("c-C{c1}<Enter>c"));
    magit_settle(&mut t);
    t.keys("y<Enter>");
    magit_settle(&mut t);
    let inv = t.s.pending_git.take().expect("-C must survive DraftAll");
    assert!(inv.args.iter().any(|a| a == "--all"), "{:?}", inv.args);
    assert!(
        inv.args
            .iter()
            .any(|a| a == format!("--reuse-message={c1}").as_str()),
        "{:?}",
        inv.args
    );
    // I2: `-C` (`--reuse-message=`) must NOT fire `magit-post-commit-hook`!
    let hook_marker = t.dir.path().join(".reuse-post-commit");
    crate::magit::options::set_for_test(&format!(
        "magit-post-commit-hook = [\"touch {}\"]\n",
        hook_marker.display()
    ));
    t.s.pending_git = Some(inv);
    t05_run_pending_git(&mut t);
    std::thread::sleep(std::time::Duration::from_millis(60));
    assert!(
        !hook_marker.exists(),
        "magit-post-commit-hook must NOT fire on -C (--reuse-message=)"
    );
    // And `-c` (`--reedit-message=`) survives `DraftAll` too!
    fs::write(t.dir.path().join("a.txt"), "unstaged-2\n").unwrap();
    crate::magit::options::set_for_test(
        "magit-commit-ask-to-stage = true\nmagit-commit-show-diff = false\n",
    );
    t.keys(&format!("c-c{c1}<Enter>c"));
    magit_settle(&mut t);
    t.keys("y<Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.ed.commit_repo.is_some() && t.s.ed.buf.text().contains("initial commit"),
        "-c must survive DraftAll: buf={:?}",
        t.s.ed.buf.text()
    );
    assert!(t.s.ed.commit_args.iter().any(|a| a == "--all"));
    t.keys("<C-c><C-k>");

    // C3: `extend` with `ask-to-stage = "stage"` on published HEAD preserves `--all` across `ExtendPublished`!
    t05_git(t.dir.path(), &["branch", "pub-branch"]);
    crate::magit::options::set_for_test(
        "magit-published-branches = [\"pub-branch\"]\n\
         magit-commit-ask-to-stage = \"stage\"\n\
         magit-commit-extend-override-date = true\n",
    );
    t.keys(" mce");
    magit_settle(&mut t);
    assert!(
        matches!(&t.s.ed.mode, Mode::Command(cl) if cl.prompt.contains("already been published")),
        "mode={:?}",
        t.s.ed.mode
    );
    t.keys("y<Enter>");
    magit_settle(&mut t);
    let inv = t.s.pending_git.take().expect("extend invocation");
    assert!(
        inv.args.iter().any(|a| a == "--all"),
        "ExtendPublished must preserve --all from ask-to-stage=stage: {:?}",
        inv.args
    );
    t.s.pending_git = Some(inv);
    t05_run_pending_git(&mut t);

    // C4 + C8: `C-c C-k` with `magit-commit-show-diff = true` closes diff split, drops draft slot,
    // returns to Status (not diff!), AND failed `commit_draft` keeps `commit_diff_win` open!
    fs::write(t.dir.path().join("a.txt"), "for-c4\n").unwrap();
    repo.stage_file(Path::new("a.txt")).unwrap();
    crate::magit::options::set_for_test("magit-commit-show-diff = true\n");
    t.keys(" ms");
    magit_settle(&mut t);
    t.keys("cc");
    magit_settle(&mut t);
    assert!(t.s.ed.commit_repo.is_some());
    assert_eq!(t.s.windows.len(), 2);
    // C8: submitting an empty draft fails validation and MUST keep the diff split open!
    t.keys("<C-c><C-c>");
    assert!(t.msg().contains("empty commit message"), "msg={}", t.msg());
    assert_eq!(
        t.s.windows.len(),
        2,
        "failed commit_draft must preserve commit_diff_win"
    );
    // C4: aborting drops draft slot cleanly and returns to Status (not the diff buffer)!
    let bufs_before = t.s.bufs.len();
    t.keys("<C-c><C-k>");
    assert_eq!(t.s.windows.len(), 1);
    assert!(t.s.bufs.len() < bufs_before, "draft slot must be dropped");
    assert!(
        t.s.ed
            .magit
            .as_ref()
            .is_some_and(|v| v.kind == crate::magit::Kind::Status),
        "C-c C-k must return to Status, not Diff: {:?}",
        t.s.ed.magit.as_ref().map(|v| &v.kind)
    );

    // C4 (manual git-commit-mode on normal file): `C-c C-k` must NOT wipe buffer or quit Fred!
    let normal_file = t.dir.path().join("keepme.txt");
    fs::write(&normal_file, "precious content\n").unwrap();
    t.keys(&format!(":e! {}<Enter>", normal_file.display()));
    t.keys(":Magit git-commit-mode<Enter>");
    assert!(t.s.ed.commit_repo.is_some());
    assert!(!t.s.ed.commit_external);
    t.keys("<C-c><C-k>");
    assert!(!t.s.quit, "normal file commit abort must NOT quit Fred");
    assert!(t.s.ed.commit_repo.is_none());
    assert!(
        t.s.ed.buf.text().contains("precious content"),
        "normal file buffer must NOT be wiped: {:?}",
        t.s.ed.buf.text()
    );
    assert_eq!(
        fs::read_to_string(&normal_file).unwrap(),
        "precious content\n"
    );

    // C6: `pending_add_log` cleared when commit fails (`ask-to-stage = false`), so later `mcc` stays clean!
    t05_git(t.dir.path(), &["reset", "-q", "HEAD", "--", "a.txt"]);
    crate::magit::options::set_for_test(
        "magit-commit-ask-to-stage = false\nmagit-commit-show-diff = false\n",
    );
    t.keys(" ms");
    magit_settle(&mut t);
    let a_row = t
        .s
        .ed
        .magit
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .position(|r| matches!(&r.action, Some(crate::magit::RowAction::File(p, _)) if p == Path::new("a.txt")))
        .expect("a.txt row");
    t.s.ed.set_cursor(a_row, 0);
    t.keys("C");
    magit_settle(&mut t);
    assert!(t.msg().contains("Nothing staged"), "msg={}", t.msg());
    repo.stage_file(Path::new("a.txt")).unwrap();
    t.keys("cc");
    magit_settle(&mut t);
    assert!(
        !t.s.ed.buf.text().contains("* a.txt"),
        "stale pending_add_log must NOT leak into subsequent mcc: {:?}",
        t.s.ed.buf.text()
    );
    t.keys("<C-c><C-k>");

    // I4: `magit-commit-ask-to-stage = "verbose"` opens unstaged diff split before asking and closes on `n`!
    t05_git(t.dir.path(), &["reset", "-q", "HEAD", "--", "a.txt"]);
    crate::magit::options::set_for_test("magit-commit-ask-to-stage = \"verbose\"\n");
    t.keys(" ms");
    magit_settle(&mut t);
    assert_eq!(t.s.windows.len(), 1);
    t.keys("cc");
    magit_settle(&mut t);
    assert_eq!(
        t.s.windows.len(),
        2,
        "ask-to-stage=verbose must open unstaged diff split before asking"
    );
    assert!(
        matches!(&t.s.ed.mode, Mode::Command(cl) if cl.prompt.contains("Commit all uncommitted changes"))
    );
    t.keys("n<Enter>");
    assert_eq!(
        t.s.windows.len(),
        1,
        "answering n must close verbose diff split"
    );

    // I7: Re-amending the same HEAD after a prior commit (0-byte COMMIT_EDITMSG) re-seeds HEAD's message!
    crate::magit::options::set_for_test("magit-commit-show-diff = false\n");
    t.keys(" mca");
    magit_settle(&mut t);
    t.keys("ggccFirst amend text<Esc><C-c><C-c>");
    t05_run_pending_git(&mut t);
    let head_after = t05_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    // Simulate a 0-byte draft file already existing for this exact HEAD OID!
    t.keys(" mca");
    magit_settle(&mut t);
    let amend_path = t.s.ed.path.clone().unwrap();
    t.keys("<C-c><C-k>");
    fs::create_dir_all(amend_path.parent().unwrap()).unwrap();
    fs::write(&amend_path, b"").unwrap();
    assert_eq!(
        t05_git(t.dir.path(), &["rev-parse", "HEAD"]).trim(),
        head_after
    );
    t.keys(" mca");
    magit_settle(&mut t);
    assert!(
        t.s.ed.buf.text().contains("First amend text"),
        "re-amending with 0-byte draft must re-seed HEAD message: {:?}",
        t.s.ed.buf.text()
    );
    t.keys("<C-c><C-k>");

    // I1 + I10: `core.commentChar = ";"` in highlighting, style checks, stripping, pop_revision_stack,
    //           2nd trailer keeping blank summary line, rejecting blank email, and `commit.cleanup = verbatim`!
    t05_git(t.dir.path(), &["config", "core.commentChar", ";"]);
    repo.stage_file(Path::new("a.txt")).unwrap();
    t.keys(" mcc");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.commit_comment_char, ';');
    // 2nd trailer on trailer-only draft keeps blank line 0!
    t.keys("<C-c><C-s>");
    t.keys("<C-c><C-r>");
    assert!(
        t.s.ed.buf.line(0).trim().is_empty(),
        "2nd trailer on trailer-only draft must keep blank summary line: {:?}",
        t.s.ed.buf.text()
    );
    // Reject blank email in `insert_trailer_ident`!
    crate::magit::message::insert_trailer_ident(&mut t.s.ed, "Cc", "Alice <   >");
    assert!(t.msg().contains("Invalid input"), "msg={}", t.msg());
    // Summary line starting with `Signed-off-by:` is styled as summary (Cyan), NOT trailer (Blue),
    // and `;` comment line is DarkGray!
    crate::magit::message::replace_text(
        &mut t.s.ed,
        "Signed-off-by: title\n; semicolon comment on line 2\n",
    );
    assert!(
        crate::magit::message::style_questions_for(&t.s.ed).is_empty(),
        "; comment on line 2 must NOT trigger non-empty-second-line"
    );
    let buf = t05_draw(&t.s.ed);
    let row_text =
        |y: u16| -> String { (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect() };
    let sy = (0..buf.area.height)
        .find(|&y| row_text(y).contains("Signed-off-by: title"))
        .unwrap();
    let sc = row_text(sy).find("Signed-off-by:").unwrap() as u16;
    assert_eq!(
        buf[(sc, sy)].fg,
        ratatui::style::Color::Cyan,
        "summary line starting with trailer token must style as summary (Cyan)"
    );
    let cy = (0..buf.area.height)
        .find(|&y| row_text(y).contains("; semicolon comment"))
        .unwrap();
    let cc_col = row_text(cy).find("; semicolon").unwrap() as u16;
    assert_eq!(buf[(cc_col, cy)].fg, ratatui::style::Color::DarkGray);
    // S3: `pop_revision_stack` preserves stack entry on invalid rev!
    t.s.ed
        .revision_stack
        .push(("--not-a-rev".into(), repo.root.clone()));
    crate::magit::message::pop_revision_stack(&mut t.s.ed);
    assert_eq!(
        t.s.ed.revision_stack.len(),
        1,
        "failed pop_revision_stack must NOT discard stack entry"
    );
    t.s.ed.revision_stack.clear();
    // I1: `pop_revision_stack` places entry before `;` comment lines!
    t.s.ed.revision_stack.push((c1.clone(), repo.root.clone()));
    t.s.ed.set_cursor(0, 0);
    crate::magit::message::pop_revision_stack(&mut t.s.ed);
    let popped = t.s.ed.buf.text();
    assert!(
        popped.find("1: ").unwrap() < popped.find("; semicolon comment").unwrap(),
        "pop_revision_stack must insert before `;` comment:\n{popped}"
    );
    // I6: `prev-message` keeps blank line before comment & `search-forward` wraps when history=None!
    crate::magit::message::save_message(&mut t.s.ed);
    crate::magit::message::replace_text(&mut t.s.ed, "wip-unsaved\n\n; footer comment\n");
    t.s.ed.commit_history = None;
    t.keys(":Magit git-commit-prev-message<Enter>");
    assert!(
        t.s.ed.buf.text().contains("\n\n; footer comment"),
        "prev-message must preserve blank line before comments:\n{}",
        t.s.ed.buf.text()
    );
    t.s.ed.commit_history = None;
    crate::magit::message::search_message(&mut t.s.ed, false, "wip-unsaved");
    assert!(
        t.s.ed.buf.text().contains("wip-unsaved"),
        "search-forward with history=None should wrap and find saved wip-unsaved:\n{}",
        t.s.ed.buf.text()
    );
    // I10: `commit.cleanup = verbatim` preserves `#` / `;` lines in commit!
    t05_git(t.dir.path(), &["config", "commit.cleanup", "verbatim"]);
    crate::magit::message::replace_text(&mut t.s.ed, "Verbatim title\n\n# kept hash line\n");
    t.keys("<C-c><C-c>");
    t05_run_pending_git(&mut t);
    assert!(
        t05_git(t.dir.path(), &["log", "-1", "--format=%B"]).contains("# kept hash line"),
        "commit.cleanup=verbatim must preserve # lines"
    );
    t05_git(t.dir.path(), &["config", "--unset", "commit.cleanup"]);
    t05_git(t.dir.path(), &["config", "--unset", "core.commentChar"]);

    // C7: `MERGE_MSG` with unresolved conflicts refused EVEN with staged file; clean index + unstaged -> MergeUnstaged!
    t05_git(t.dir.path(), &["checkout", "-qb", "side", &c1]);
    fs::write(t.dir.path().join("a.txt"), "side-conflict\n").unwrap();
    repo.stage_file(Path::new("a.txt")).unwrap();
    repo.read(&["commit", "-qm", "side change"]).unwrap();
    t05_git(t.dir.path(), &["checkout", "-q", "main"]);
    let _ = std::process::Command::new("git")
        .arg("-C")
        .arg(t.dir.path())
        .args(["merge", "side"])
        .output();
    // Stage an unrelated file so staged==true while a.txt is STILL unmerged!
    fs::write(t.dir.path().join("unrelated.txt"), "staged\n").unwrap();
    repo.stage_file(Path::new("unrelated.txt")).unwrap();
    assert!(
        repo.commit_ready(&[], false)
            .unwrap_err()
            .contains("Unresolved conflicts"),
        "unresolved conflicts must be refused even with staged files"
    );
    // Resolve conflict, stage a.txt, then leave unstaged edit on unrelated.txt -> MergeUnstaged!
    fs::write(t.dir.path().join("a.txt"), "resolved\n").unwrap();
    repo.stage_file(Path::new("a.txt")).unwrap();
    fs::write(
        t.dir.path().join("unrelated.txt"),
        "unstaged-after-resolve\n",
    )
    .unwrap();
    assert_eq!(
        repo.commit_ready(&[], false).unwrap(),
        crate::magit::commit::CommitReady::MergeUnstaged
    );
    t05_git(
        t.dir.path(),
        &["reset", "-q", "HEAD", "--", "unrelated.txt"],
    );
    let _ = fs::remove_file(t.dir.path().join("unrelated.txt"));
    t05_git(t.dir.path(), &["merge", "--abort"]);

    // C1 + I2 (external $GIT_EDITOR): `C-c C-k` cleans swap file via `cleanup()`, and `C-c C-c` fires `git-commit-post-finish-hook`!
    let ext_msg = t.dir.path().join(".git/COMMIT_EDITMSG");
    fs::write(&ext_msg, "external msg\n").unwrap();
    let (mut ext, _) =
        Session::open(Some(ext_msg.clone()), &Config::default(), &t.s.swap_dir).unwrap();
    ext.lock();
    assert!(ext.ed.commit_external);
    assert!(
        ext.swap_path.exists(),
        "swap file should exist before abort"
    );
    ext.magit_action(crate::magit::Action::CommitAbort);
    assert!(ext.quit && ext.exit_code == 1);
    ext.cleanup();
    assert!(
        !ext.swap_path.exists(),
        "cleanup() must remove swap file even when exit_code == 1"
    );
    let ext_hook = t.dir.path().join(".ext-finish-hook");
    crate::magit::options::set_for_test(&format!(
        "git-commit-post-finish-hook = [\"touch {}\"]\n",
        ext_hook.display()
    ));
    let (mut ext2, _) =
        Session::open(Some(ext_msg.clone()), &Config::default(), &t.s.swap_dir).unwrap();
    ext2.magit_action(crate::magit::Action::Commit);
    assert!(ext2.quit && ext2.exit_code == 0);
    ext2.cleanup();
    assert!(
        t05_wait_file(&ext_hook),
        "external $GIT_EDITOR finish must run git-commit-post-finish-hook"
    );

    // S1: `git_exec_exists` ignores non-executable files and empty PATH entries (CWD)!
    assert!(
        !crate::magit::commit::git_exec_exists(&repo, "definitely-nonexistent-fred-tool"),
        "nonexistent tool must return false"
    );
    // I11: `reshelve_since` works on the ROOT commit (no parent) in both step 1 & step 2!
    let root_sha = t05_git(t.dir.path(), &["rev-list", "--max-parents=0", "HEAD"])
        .trim()
        .to_owned();
    let next = repo
        .commit_step(
            crate::magit::commit::Op::ReshelveSince,
            std::slice::from_ref(&root_sha),
            &[],
        )
        .expect("reshelve_since step 1 must succeed on root commit");
    let date_op = match next {
        crate::magit::branch::Next::Ask(crate::magit::Question::Commit(op), _, _) => op,
        other => panic!("expected ReshelveSinceDate prompt, got {other:?}"),
    };
    repo.commit_step(date_op, &["2022-03-04 05:06:07 +0000".into()], &[])
        .expect("reshelve_since step 2 must rewrite from root commit");
    let new_root = t05_git(t.dir.path(), &["rev-list", "--max-parents=0", "HEAD"])
        .trim()
        .to_owned();
    assert_eq!(
        t05_git(t.dir.path(), &["log", "-1", "--format=%ci", &new_root]).trim(),
        "2022-03-04 05:06:07 +0000"
    );

    // NOTES_EDITMSG skips summary-line checks, and CommitStyle answered `y` commits anyway!
    crate::magit::options::set_for_test(
        "git-commit-style-convention-checks = [\"overlong-summary-line\", \"non-empty-second-line\"]\n\
         git-commit-summary-max-length = 10\n\
         magit-commit-show-diff = false\n",
    );
    let notes_path = t.dir.path().join(".git/NOTES_EDITMSG");
    fs::write(
        &notes_path,
        "This is a very long note line\nAnd non-empty second line\n",
    )
    .unwrap();
    let (mut notes_s, _) =
        Session::open(Some(notes_path), &Config::default(), &t.s.swap_dir).unwrap();
    assert!(
        crate::magit::message::style_questions_for(&notes_s.ed).is_empty(),
        "NOTES_EDITMSG must skip summary-line style checks"
    );
    notes_s.cleanup();
    // CommitStyle `y<Enter>` proceeds via CommitAnyway!
    fs::write(t.dir.path().join("a.txt"), "style-anyway\n").unwrap();
    repo.stage_file(Path::new("a.txt")).unwrap();
    t.keys(" mcc");
    magit_settle(&mut t);
    crate::magit::message::replace_text(&mut t.s.ed, "Long summary line\nNon-empty second\n");
    t.keys("<C-c><C-c>");
    assert!(
        matches!(&t.s.ed.mode, Mode::Command(cl) if cl.prompt.contains("Summary line is too long"))
    );
    t.keys("y<Enter>");
    assert!(
        matches!(&t.s.ed.mode, Mode::Command(cl) if cl.prompt.contains("Second line is not empty"))
    );
    t.keys("y<Enter>");
    t05_run_pending_git(&mut t);
    assert_eq!(
        t05_git(t.dir.path(), &["log", "-1", "--format=%B"]).trim(),
        "Long summary line\nNon-empty second"
    );
}
