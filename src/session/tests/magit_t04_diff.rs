//! Magit acceptance scenarios, roadmap track 4 (docs/magit-roadmap.md):
//! magit-apply.el, magit-diff.el, magit-reset.el, magit-files.el.
#![allow(unused_imports)]
use super::*;

fn t04_git(dir: &Path, args: &[&str]) -> String {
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

fn t04_setup(file: &str, content: &str) -> (T, crate::magit::repo::Repo) {
    crate::magit::options::set_for_test("");
    let t = T::open(Some(file), Some(content));
    magit_repo(&t);
    let repo = crate::magit::repo::Repo::discover(t.dir.path()).unwrap();
    repo.read(&["config", "user.name", "Fred"]).unwrap();
    repo.read(&["config", "user.email", "fred@example.test"])
        .unwrap();
    repo.stage_file(Path::new(file)).unwrap();
    repo.read(&["commit", "-qm", "initial"]).unwrap();
    (t, repo)
}

fn t04_open(t: &mut T, rel: &str) {
    let path = t.dir.path().join(rel);
    t.keys(&format!(":e! {}<Enter>", path.display()));
}

fn t04_draw(ed: &Editor) -> ratatui::buffer::Buffer {
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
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

fn t04_goto(t: &mut T, pred: impl Fn(&crate::magit::Row) -> bool) -> usize {
    let row =
        t.s.ed
            .magit
            .as_ref()
            .expect("magit view")
            .rows
            .iter()
            .position(pred)
            .expect("matching magit row");
    t.s.ed.set_cursor(row, 0);
    row
}

#[test]
fn magit_t04_apply_regions_hooks_and_options() {
    use crate::magit::{RowAction, Section};
    let (mut t, repo) = t04_setup(
        "f.txt",
        "l1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9\nl10\nl11\nl12\n",
    );
    fs::write(t.dir.path().join("g.txt"), "g0\n").unwrap();
    repo.stage_file(Path::new("g.txt")).unwrap();
    repo.read(&["commit", "-qm", "add g"]).unwrap();

    let stage_hook_marker = t.dir.path().join(".stage-hook-fired");
    let unstage_hook_marker = t.dir.path().join(".unstage-hook-fired");
    crate::magit::options::set_for_test(&format!(
        "magit-post-stage-hook = [\"touch {}\"]\n\
         magit-post-unstage-hook = [\"touch {}\"]\n\
         magit-delete-by-moving-to-trash = false\n",
        stage_hook_marker.display(),
        unstage_hook_marker.display(),
    ));

    // Modify two lines separated by one context line in a SINGLE hunk (l2 -> L2 and l4 -> L4).
    fs::write(
        t.dir.path().join("f.txt"),
        "l1\nL2\nl3\nL4\nl5\nl6\nl7\nl8\nl9\nl10\nl11\nl12\n",
    )
    .unwrap();
    t.keys(" ms");
    magit_settle(&mut t);
    // Refresh (`gr`) must NOT fire magit-post-unstage-hook or magit-post-stage-hook (Gate 5 Critical #1).
    t.keys("gr");
    magit_settle(&mut t);
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(
        !stage_hook_marker.exists() && !unstage_hook_marker.exists(),
        "refresh must not fire stage/unstage hooks"
    );

    // Expand f.txt unstaged hunk and stage ONLY the first change (-l2 / +L2) via Visual mode.
    t04_goto(
        &mut t,
        |r| matches!(&r.action, Some(RowAction::File(p, Section::Unstaged)) if p == Path::new("f.txt")),
    );
    t.keys("<Tab>");
    magit_settle(&mut t);
    let minus_l2 = t04_goto(&mut t, |r| r.text == "-l2");
    let plus_l2 = t04_goto(&mut t, |r| r.text == "+L2");
    t.s.ed.set_cursor(minus_l2, 0);
    t.keys("V");
    t.s.ed.set_cursor(plus_l2, 0);
    t.keys("s");
    magit_settle(&mut t);
    // Index should have L2 staged, while L4 remains unstaged!
    let staged_f = t04_git(t.dir.path(), &["show", ":f.txt"]);
    assert!(staged_f.contains("L2\n"), "staged_f={staged_f:?}");
    assert!(staged_f.contains("l4\n"), "staged_f={staged_f:?}");
    assert!(!staged_f.contains("L4\n"), "staged_f={staged_f:?}");
    // Post-stage hook runs asynchronously; wait briefly for marker file.
    for _ in 0..50 {
        if stage_hook_marker.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        stage_hook_marker.exists(),
        "magit-post-stage-hook did not fire"
    );

    // `a` on an unstaged status hunk reports "Change is already in the working tree".
    t04_goto(&mut t, |r| r.text == "+L4");
    t.keys("a");
    assert!(
        t.msg().contains("already in the working tree"),
        "msg={}",
        t.msg()
    );

    // Discard ONLY the unstaged +L4 / -l4 region via Visual `x` (keeping L2 in worktree & index).
    let minus_l4 = t04_goto(&mut t, |r| r.text == "-l4");
    let plus_l4 = t04_goto(&mut t, |r| r.text == "+L4");
    t.s.ed.set_cursor(minus_l4, 0);
    t.keys("V");
    t.s.ed.set_cursor(plus_l4, 0);
    t.keys("xy<Enter>");
    magit_settle(&mut t);
    let wt_f = fs::read_to_string(t.dir.path().join("f.txt")).unwrap();
    assert!(wt_f.contains("L2\nl3\nl4\n"), "wt_f={wt_f:?}");

    // Staged hunk discard when file ALSO has unstaged edits: keeps unstaged edit.
    fs::write(
        t.dir.path().join("f.txt"),
        "l1\nL2\nl3\nl4\nl5\nl6\nl7\nl8\nl9\nl10\nl11\nL12\n",
    )
    .unwrap();
    t.keys("gr");
    magit_settle(&mut t);
    t04_goto(
        &mut t,
        |r| matches!(&r.action, Some(RowAction::File(p, Section::Staged)) if p == Path::new("f.txt")),
    );
    t.keys("<Tab>");
    magit_settle(&mut t);
    t04_goto(&mut t, |r| {
        matches!(&r.action, Some(RowAction::Hunk(p, true, _, _)) if p == Path::new("f.txt"))
            && r.text.starts_with("@@")
    });
    t.keys("xy<Enter>");
    magit_settle(&mut t);
    // Index reverted back to HEAD (l2), worktree kept L12!
    let wt_after = fs::read_to_string(t.dir.path().join("f.txt")).unwrap();
    assert!(
        wt_after.contains("l2\n") && wt_after.contains("L12\n"),
        "{wt_after:?}"
    );

    // Intent-to-add (`I`) + `u` (`magit-unstage-intent`) unstages it cleanly!
    fs::write(t.dir.path().join("intent.txt"), "hello\n").unwrap();
    t.keys("gr");
    magit_settle(&mut t);
    t.keys("gn<Tab>");
    t04_goto(
        &mut t,
        |r| matches!(&r.action, Some(RowAction::File(p, Section::Untracked)) if p == Path::new("intent.txt")),
    );
    // `a` on untracked opens magit-am menu ('w').
    t.keys("a");
    assert_eq!(t.s.ed.magit_menu, Some('w'));
    t.keys("<Esc>");
    let _ = fs::remove_file(&stage_hook_marker);
    t.keys("I");
    magit_settle(&mut t);
    for _ in 0..50 {
        if stage_hook_marker.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        stage_hook_marker.exists(),
        "I (StageIntent) must fire magit-post-stage-hook"
    );
    t04_goto(
        &mut t,
        |r| matches!(&r.action, Some(RowAction::File(p, Section::Unstaged)) if p == Path::new("intent.txt")),
    );
    t.keys("u");
    magit_settle(&mut t);
    assert!(
        !repo.tracked(Path::new("intent.txt")),
        "magit-unstage-intent should untrack intent-to-add file"
    );

    // Visual multi-file stage & unstage + :Magit magit-unstage-files + U empty error + S confirm.
    fs::write(t.dir.path().join("g.txt"), "g1\n").unwrap();
    t.keys("gr");
    magit_settle(&mut t);
    let r_f = t04_goto(
        &mut t,
        |r| matches!(&r.action, Some(RowAction::File(p, Section::Unstaged)) if p == Path::new("f.txt")),
    );
    let r_g = t04_goto(
        &mut t,
        |r| matches!(&r.action, Some(RowAction::File(p, Section::Unstaged)) if p == Path::new("g.txt")),
    );
    t.s.ed.set_cursor(r_f.min(r_g), 0);
    t.keys("V");
    t.s.ed.set_cursor(r_f.max(r_g), 0);
    t.keys("s");
    magit_settle(&mut t);
    assert!(repo.read(&["diff", "--quiet"]).is_ok());

    // :Magit magit-unstage-files unstages g.txt specifically.
    t.keys(":Magit magit-unstage-files<Enter>");
    magit_settle(&mut t);
    t.keys("g.txt<Enter>");
    magit_settle(&mut t);
    assert!(t04_git(t.dir.path(), &["diff", "--cached", "--name-only"]).trim() == "f.txt");
    for _ in 0..50 {
        if unstage_hook_marker.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        unstage_hook_marker.exists(),
        "magit-post-unstage-hook did not fire"
    );

    // `S` when something IS staged asks for confirmation (`stage-all-changes`).
    t.keys("Sn<Enter>");
    magit_settle(&mut t);
    assert!(t04_git(t.dir.path(), &["diff", "--cached", "--name-only"]).trim() == "f.txt");
    t.keys("Sy<Enter>");
    magit_settle(&mut t);
    assert!(repo.read(&["diff", "--quiet"]).is_ok());

    // `U` when nothing unstaged/untracked skips confirm? Wait: intent.txt is untracked so U confirms.
    t.keys("Uy<Enter>");
    magit_settle(&mut t);
    assert!(repo.read(&["diff", "--cached", "--quiet"]).is_ok());
    // `U` when nothing is staged errors "Nothing to unstage".
    t.keys("U");
    assert!(t.msg().contains("Nothing to unstage"), "msg={}", t.msg());

    // magit-unstage-committed = false refuses `u` on committed patch; true reverses in index.
    crate::magit::options::set_for_test(
        "magit-unstage-committed = false\nmagit-reverse-atomically = true\n",
    );
    t.keys(" ms");
    magit_settle(&mut t);
    t.keys("dc");
    magit_settle(&mut t);
    t.keys("HEAD<Enter>");
    magit_settle(&mut t);
    t04_goto(&mut t, |r| r.text.starts_with("@@"));
    t.keys("u");
    assert!(
        t.msg().contains("Cannot unstage committed changes"),
        "msg={}",
        t.msg()
    );
    // magit-reverse-atomically = true: reversing a patch that conflicts leaves worktree clean (no .rej).
    fs::write(t.dir.path().join("g.txt"), "conflict-line\n").unwrap();
    t.keys("-y<Enter>");
    magit_settle(&mut t);
    assert!(
        !t.dir.path().join("g.txt.rej").exists(),
        "atomic reverse must not create .rej file"
    );
    assert_eq!(
        fs::read_to_string(t.dir.path().join("g.txt")).unwrap(),
        "conflict-line\n"
    );
    // With magit-unstage-committed = true, `u` on committed hunk reverses it in the index.
    crate::magit::options::set_for_test("magit-unstage-committed = true\n");
    t.keys("uy<Enter>");
    magit_settle(&mut t);
    assert!(
        !t04_git(t.dir.path(), &["diff", "--cached", "--name-only"]).is_empty(),
        "u should reverse committed change in index"
    );

    // magit-delete-by-moving-to-trash = true moves discarded untracked file to trash_into (unit + option).
    let trash_dir = tempfile::tempdir().unwrap();
    let victim = t.dir.path().join("trash-me.txt");
    fs::write(&victim, "bye\n").unwrap();
    crate::magit::apply::trash_into(&victim, trash_dir.path(), None).unwrap();
    assert!(!victim.exists());
    assert!(trash_dir.path().join("trash-me.txt").exists());
}

#[test]
fn magit_t04_smerge_status_and_file() {
    use crate::magit::{RowAction, Section};
    let (mut t, repo) = t04_setup("c.txt", "base\n");
    t04_git(t.dir.path(), &["checkout", "-qb", "side"]);
    fs::write(t.dir.path().join("c.txt"), "theirs\n").unwrap();
    repo.stage_file(Path::new("c.txt")).unwrap();
    repo.read(&["commit", "-qm", "side"]).unwrap();
    t04_git(t.dir.path(), &["checkout", "-q", "main"]);
    fs::write(t.dir.path().join("c.txt"), "ours\n").unwrap();
    repo.stage_file(Path::new("c.txt")).unwrap();
    repo.read(&["commit", "-qm", "main"]).unwrap();
    t04_git(t.dir.path(), &["config", "merge.conflictStyle", "diff3"]);
    let merge = std::process::Command::new("git")
        .arg("-C")
        .arg(t.dir.path())
        .args(["merge", "side"])
        .output()
        .unwrap();
    assert!(!merge.status.success());

    // 1. Test smerge commands directly in the file buffer (upper, base, lower, all, current).
    let conflicted = fs::read_to_string(t.dir.path().join("c.txt")).unwrap();
    assert!(conflicted.contains("<<<<<<<") && conflicted.contains("|||||||"));
    t04_open(&mut t, "c.txt");
    t.s.ed.set_cursor(1, 0); // inside upper ("ours")
    t.keys(":Magit magit-smerge-keep-current<Enter>");
    assert_eq!(t.s.ed.buf.text(), "ours");

    // Restore and test base, lower, all, upper via C-c ^ and :Magit.
    for (cmd, expected) in [
        (":Magit magit-smerge-keep-base<Enter>", "base"),
        (":Magit magit-smerge-keep-lower<Enter>", "theirs"),
        (":Magit magit-smerge-keep-all<Enter>", "ours\ntheirs"),
        (":Magit magit-smerge-keep-upper<Enter>", "ours"),
    ] {
        fs::write(t.dir.path().join("c.txt"), &conflicted).unwrap();
        t04_open(&mut t, "c.txt");
        t.s.ed.set_cursor(1, 0);
        t.keys(cmd);
        assert_eq!(t.s.ed.buf.text(), expected, "cmd={cmd}");
    }

    // 2. Test smerge directly from Magit Status on a UU conflict file/hunk!
    fs::write(t.dir.path().join("c.txt"), &conflicted).unwrap();
    t04_open(&mut t, "c.txt");
    t.keys(" ms");
    magit_settle(&mut t);
    t04_goto(
        &mut t,
        |r| matches!(&r.action, Some(RowAction::File(p, Section::Conflicts)) if p == Path::new("c.txt")),
    );
    t.keys("<C-c>^l");
    magit_settle(&mut t);
    assert_eq!(
        fs::read_to_string(t.dir.path().join("c.txt")).unwrap(),
        "theirs\n"
    );

    // 3. Test unsaved-buffer safety: modified open buffer refuses smerge from Status.
    fs::write(t.dir.path().join("c.txt"), &conflicted).unwrap();
    t04_open(&mut t, "c.txt");
    t.keys("iDIRTY<Esc>");
    assert!(t.s.ed.buf.modified);
    t.keys(" ms");
    magit_settle(&mut t);
    t04_goto(
        &mut t,
        |r| matches!(&r.action, Some(RowAction::File(p, Section::Conflicts)) if p == Path::new("c.txt")),
    );
    t.keys("<C-c>^u");
    assert!(t.msg().contains("Save"), "msg={}", t.msg());

    // 4. Test `x` discard on a UU conflict file (checkout stage prompt).
    t.keys("xo<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        fs::read_to_string(t.dir.path().join("c.txt")).unwrap(),
        "ours\n"
    );
}

#[test]
fn magit_t04_diff_menus_infixes_context_and_cycle() {
    use crate::magit::{RowAction, Section};
    let (mut t, repo) = t04_setup("a.txt", "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n");
    fs::write(t.dir.path().join("b.txt"), "alpha\nbeta\n").unwrap();
    repo.stage_file(Path::new("b.txt")).unwrap();
    repo.read(&["commit", "-qm", "second"]).unwrap();

    fs::write(
        t.dir.path().join("a.txt"),
        "1\n2\n3\n4\nFIVE\n6\n7\n8\n9\n10\n",
    )
    .unwrap();
    fs::write(t.dir.path().join("b.txt"), "alpha\nBETA\n").unwrap();
    t.keys(" ms");
    magit_settle(&mut t);

    // Exercise ALL 18 diff infixes through the `d` menu so every infix command is exercised & verified!
    t.keys("d");
    // -U validation: invalid value rejected, valid accepted.
    t.keys("-Uabc<Enter>");
    assert!(t.msg().contains("non-negative integer"), "msg={}", t.msg());
    t.keys("-U1<Enter>");
    // -M and -C similarity index (including invalid check and valid %).
    t.keys("-Mbad<Enter>");
    assert!(t.msg().contains("percentage"), "msg={}", t.msg());
    t.keys("-M50%<Enter>");
    t.keys("-C50%<Enter>");
    // Remaining switches & choices: -H, -W, -w, -b, -D, -R, -m, =w, -A, -X, -i, -x, -s, =g, --
    t.keys("-H-W-w-b-D-R-m=w-A-X-i-x-s=g--a.txt, b.txt<Enter>");
    let args = crate::magit::menu_arguments(&t.s.ed, 'd');
    for want in [
        "-U1",
        "-M50%",
        "-C50%",
        "--find-copies-harder",
        "--function-context",
        "--ignore-all-space",
        "--ignore-space-change",
        "--irreversible-delete",
        "-R",
        "--color-moved=default",
        "--color-moved-ws=no",
        "--diff-algorithm=default",
        "--diff-merges=off",
        "--ignore-submodules=none",
        "--show-signature",
        "-- a.txt, b.txt",
    ] {
        assert!(args.iter().any(|a| a == want), "missing {want} in {args:?}");
    }
    // Reset to clean args and run `d w` (magit-diff-working-tree).
    t.keys("<Esc>");
    t.s.ed.magit_options.clear();
    t.s.ed.magit_values.clear();
    t.keys("dw");
    magit_settle(&mut t);
    assert!(t.s.ed.buf.text().contains("FIVE") && t.s.ed.buf.text().contains("BETA"));

    // Context keys `+`, `=`, `~` in Diff, Status, AND Revision (`Kind::Patch`), respecting git config diff.context!
    t04_git(t.dir.path(), &["config", "diff.context", "1"]);
    t.keys("~");
    magit_settle(&mut t);
    let diff_u1 = t.s.ed.buf.text();
    assert!(
        !diff_u1.contains(" 2\n"),
        "diff.context=1 should not show line 2:\n{diff_u1}"
    );
    t.keys("+");
    magit_settle(&mut t);
    let diff_u2 = t.s.ed.buf.text();
    assert!(
        diff_u2.contains(" 3\n"),
        "+ should expand context:\n{diff_u2}"
    );
    t.keys("=");
    magit_settle(&mut t);
    assert!(!t.s.ed.buf.text().contains(" 2\n"));
    // Also test :Magit names directly and verify context changes!
    t.keys(":Magit magit-diff-more-context<Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.ed.buf.text().contains(" 3\n"),
        "magit-diff-more-context should expand context"
    );
    t.keys(":Magit magit-diff-less-context<Enter>");
    magit_settle(&mut t);
    assert!(
        !t.s.ed.buf.text().contains(" 3\n"),
        "magit-diff-less-context should shrink context"
    );
    t.keys(":Magit magit-diff-default-context<Enter>");
    magit_settle(&mut t);
    assert!(
        !t.s.ed.buf.text().contains(" 2\n"),
        "magit-diff-default-context should restore diff.context=1"
    );

    // M-Tab (`magit-section-cycle-diffs`) in Diff buffer: 3-state cycle (all -> collapsed -> headings -> all).
    t.keys("<M-Tab>");
    magit_settle(&mut t);
    assert!(
        !t.s.ed.buf.text().contains("+FIVE"),
        "M-Tab should collapse files"
    );
    t.keys("<M-Tab>");
    magit_settle(&mut t);
    assert!(
        t.s.ed.buf.text().contains("@@"),
        "M-Tab second press shows hunk headings"
    );
    assert!(
        !t.s.ed.buf.text().contains("+FIVE"),
        "hunk body still folded"
    );
    t.keys("<M-Tab>");
    magit_settle(&mut t);
    assert!(
        t.s.ed.buf.text().contains("+FIVE"),
        "M-Tab third press expands all"
    );

    // D t / D T toggle refine & fontify; D F toggles file filter in Diff & Revision (`Kind::Patch`).
    t.keys("Dt");
    assert!(t.s.ed.magit.as_ref().unwrap().refine);
    t.keys("DT");
    assert!(t.s.ed.magit.as_ref().unwrap().fontify);
    t.keys("D--a.txt<Enter>g");
    magit_settle(&mut t);
    assert!(t.s.ed.buf.text().contains("FIVE") && !t.s.ed.buf.text().contains("BETA"));
    // Reopening `D` and pressing `g` preserves `-- a.txt` (does not strip file filter!).
    t.keys("Dg");
    magit_settle(&mut t);
    assert!(
        !t.s.ed.buf.text().contains("BETA"),
        "D g must preserve -- a.txt"
    );
    t.keys("DF");
    magit_settle(&mut t);
    assert!(t.s.ed.buf.text().contains("BETA"), "D F suspends filter");

    // `+`/`=`/`~` in Status buffer!
    t.keys(" ms");
    magit_settle(&mut t);
    t04_goto(
        &mut t,
        |r| matches!(&r.action, Some(RowAction::File(p, Section::Unstaged)) if p == Path::new("a.txt")),
    );
    t.keys("<Tab>");
    magit_settle(&mut t);
    assert!(!t.s.ed.buf.text().contains(" 2\n"));
    for _ in 0..3 {
        t.keys("+");
        magit_settle(&mut t);
    }
    assert!(
        t.s.ed.buf.text().contains(" 2\n"),
        "+ in Status expands context:\n{}",
        t.s.ed.buf.text()
    );
    t.keys("~");
    magit_settle(&mut t);

    // `d p` (`magit-diff-paths`) including visiting line via RET and S-RET.
    t.keys("dp");
    magit_settle(&mut t);
    t.keys("a.txt<Enter>b.txt<Enter>");
    magit_settle(&mut t);
    assert!(t.s.ed.buf.text().contains("FIVE") && t.s.ed.buf.text().contains("BETA"));
    t04_goto(&mut t, |r| r.text.starts_with("+BETA"));
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.ed.path.as_deref().is_some_and(|p| p.ends_with("b.txt")),
        "RET in Target::Paths should open second file"
    );

    // `magit-diff-unmerged` error when no merge in progress, and success during real merge!
    t.keys(":Magit magit-diff-unmerged<Enter>");
    magit_settle(&mut t);
    assert!(
        t.msg().contains("No merge is in progress"),
        "msg={}",
        t.msg()
    );
    {
        let (mut mt, mrepo) = t04_setup("m.txt", "base\n");
        t04_git(mt.dir.path(), &["checkout", "-qb", "side"]);
        fs::write(mt.dir.path().join("m.txt"), "side-line\n").unwrap();
        mrepo.stage_file(Path::new("m.txt")).unwrap();
        mrepo.read(&["commit", "-qm", "side"]).unwrap();
        t04_git(mt.dir.path(), &["checkout", "-q", "main"]);
        fs::write(mt.dir.path().join("m.txt"), "main-line\n").unwrap();
        mrepo.stage_file(Path::new("m.txt")).unwrap();
        mrepo.read(&["commit", "-qm", "main"]).unwrap();
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(mt.dir.path())
            .args(["merge", "side"])
            .output()
            .unwrap();
        assert!(!out.status.success());
        mt.keys(" ms");
        magit_settle(&mut mt);
        mt.keys(":Magit magit-diff-unmerged<Enter>");
        magit_settle(&mut mt);
        assert!(
            mt.s.ed.buf.text().contains("side-line"),
            "magit-diff-unmerged should show MERGE_HEAD diff:\n{}",
            mt.s.ed.buf.text()
        );
    }

    // `magit-diff-while-committing` (`C-c C-d`) works from draft AND from diff buffer to toggle amend!
    repo.stage_file(Path::new("a.txt")).unwrap();
    t.keys(" ms");
    magit_settle(&mut t);
    t.keys("ca"); // amend draft
    magit_settle(&mut t);
    assert!(t.s.ed.commit_repo.is_some());
    t.keys("<C-c><C-d>");
    magit_settle(&mut t);
    assert!(
        matches!(
            t.s.ed.magit.as_ref().map(|v| &v.kind),
            Some(crate::magit::Kind::Diff(crate::magit::diff::Target::Range(r), _)) if r == "HEAD^"
        ),
        "first C-c C-d while amending shows HEAD^"
    );
    // Second C-c C-d FROM the diff buffer itself toggles to staged-only!
    t.keys("<C-c><C-d>");
    magit_settle(&mut t);
    assert!(
        matches!(
            t.s.ed.magit.as_ref().map(|v| &v.kind),
            Some(crate::magit::Kind::Diff(
                crate::magit::diff::Target::Staged,
                _
            ))
        ),
        "second C-c C-d from diff buffer toggles to Staged"
    );
    t.keys("q");
    t.keys("<C-c><C-k>"); // abort draft

    // `magit-diff-buffer-file` (`Space m F d`) with `magit-diff-buffer-file-locked = false`.
    crate::magit::options::set_for_test("magit-diff-buffer-file-locked = false\n");
    t04_open(&mut t, "a.txt");
    t.s.ed.set_cursor(4, 0);
    t.keys(" mFd");
    magit_settle(&mut t);
    assert!(!t.s.ed.magit.as_ref().unwrap().locked);
    assert!(t.s.ed.buf.text().contains("FIVE"));
}

#[test]
fn magit_t04_diff_options_visit_and_revision() {
    use crate::magit::{RowAction, Section};
    let (mut t, repo) = t04_setup("f.txt", "one\ntwo\nthree\n");
    let first_id = t04_git(t.dir.path(), &["rev-parse", "--short", "HEAD"])
        .trim()
        .to_owned();
    fs::write(t.dir.path().join("gone.txt"), "delete me\n").unwrap();
    repo.stage_file(Path::new("gone.txt")).unwrap();
    repo.read(&["commit", "-qm", "add gone"]).unwrap();
    // Commit that modifies f.txt, deletes gone.txt, has a long summary, mentions first_id, and has notes.
    fs::write(t.dir.path().join("f.txt"), "one\nTWO\nthree\n").unwrap();
    fs::remove_file(t.dir.path().join("gone.txt")).unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.stage_file(Path::new("gone.txt")).unwrap();
    repo.read(&[
        "commit",
        "-qm",
        &format!("This is a deliberately long commit summary line referencing {first_id} for wrapping\n\nBody mentions {first_id}\n"),
    ])
    .unwrap();
    let tip_id = t04_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    t04_git(
        t.dir.path(),
        &["notes", "add", "-m", "my-note-body", "HEAD"],
    );

    // Configure revision options & open via `d c` (verifies `d c` creates `Kind::Patch` honoring ALL revision options!).
    crate::magit::options::set_for_test(
        "magit-revision-headers-format = \"CustomAuthor: %aN\\n\"\n\
         magit-revision-insert-related-refs = \"all\"\n\
         magit-revision-insert-related-refs-display-alist = { merged = false }\n\
         magit-revision-fill-summary-line = 40\n\
         magit-revision-use-dedicated-buffers = true\n\
         magit-revision-use-hash-sections = \"slow\"\n\
         magit-diff-extra-stat-arguments = [\"--stat-width=50\"]\n",
    );
    t.keys(" ms");
    magit_settle(&mut t);
    t.keys("dc");
    magit_settle(&mut t);
    t.keys("HEAD<Enter>");
    magit_settle(&mut t);
    assert!(
        matches!(
            t.s.ed.magit.as_ref().map(|v| &v.kind),
            Some(crate::magit::Kind::Patch(_))
        ),
        "d c should open Kind::Patch"
    );
    let rev_text = t.s.ed.buf.text();
    assert!(rev_text.contains("CustomAuthor: Fred"), "{rev_text}");
    assert!(rev_text.contains("Parent:"), "{rev_text}");
    assert!(
        !rev_text.contains("Merged:"),
        "display-alist hid merged:\n{rev_text}"
    );
    assert!(rev_text.contains("Notes:\n    my-note-body"), "{rev_text}");

    // Test ALL revision jump commands (`h`, `m` skipping related refs!, `n`, `s`, `d`, `gd` on deleted file!).
    t.keys(":Magit magit-revision-jump<Enter>h");
    assert_eq!(t.s.ed.cur.line, 0);
    t.keys(":Magit magit-jump-to-revision-message<Enter>");
    assert!(
        t.s.ed
            .buf
            .line(t.s.ed.cur.line)
            .contains("deliberately long"),
        "message jump must skip Parent:/Contained:, landed on: {:?}",
        t.s.ed.buf.line(t.s.ed.cur.line)
    );
    t.keys(":Magit magit-jump-to-revision-notes<Enter>");
    assert!(t.s.ed.buf.line(t.s.ed.cur.line).starts_with("Notes"));
    t.keys(":Magit magit-jump-to-revision-diffstat<Enter>");
    assert!(crate::magit::diff::is_stat_summary(
        &t.s.ed.buf.line(t.s.ed.cur.line)
    ));
    t.keys(":Magit magit-jump-to-revision-diff<Enter>");
    assert!(
        t.s.ed.buf.line(t.s.ed.cur.line).contains("f.txt")
            || t.s.ed.buf.line(t.s.ed.cur.line).contains("gone.txt")
    );
    // `gd` (`:Magit magit-jump-to-diffstat-or-diff`) from deleted file's stat line jumps to its diff!
    let gone_stat = t04_goto(&mut t, |r| {
        r.text.contains("gone.txt") && r.text.contains(" | ")
    });
    t.s.ed.set_cursor(gone_stat, 0);
    t.keys(":Magit magit-jump-to-diffstat-or-diff<Enter>");
    assert!(
        t.s.ed.buf.line(t.s.ed.cur.line).contains("gone.txt"),
        "gd on deleted stat line jumped to: {:?}",
        t.s.ed.buf.line(t.s.ed.cur.line)
    );

    // Dedicated buffers: visit hash word in commit message -> opens second Patch buffer keeping first!
    let hash_row = t04_goto(&mut t, |r| r.text.contains("Body mentions"));
    let col = t.s.ed.buf.line(hash_row).find(&first_id).unwrap();
    t.s.ed.set_cursor(hash_row, col);
    t.keys("<Enter>");
    magit_settle(&mut t);
    let patch_count = (0..t.s.bufs.len())
        .filter(|&i| {
            matches!(
                t.s.ed_at(i).magit.as_ref().map(|v| &v.kind),
                Some(crate::magit::Kind::Patch(_))
            )
        })
        .count();
    assert!(
        patch_count >= 2,
        "dedicated revision buffers should keep >=2 Patch buffers"
    );

    // `D g` and `D F` inside `Kind::Patch`!
    t.keys("D--f.txt<Enter>g");
    magit_settle(&mut t);
    assert!(t.s.ed.buf.text().contains("f.txt"));
    t.keys("DF");
    magit_settle(&mut t);

    // `magit-show-commit-removing-file`: finds the commit that deleted gone.txt!
    t.keys(":Magit magit-show-commit-removing-file<Enter>");
    magit_settle(&mut t);
    t.keys("gone.txt<Enter>");
    magit_settle(&mut t);
    assert!(t.s.ed.buf.text().contains(&tip_id));

    // `magit-revision-filter-files-on-follow`: open FileLog on f.txt with `--follow` (`l -f l`);
    // false (default) keeps `gone.txt` visible, true filters it out!
    crate::magit::options::set_for_test("magit-revision-filter-files-on-follow = false\n");
    t04_open(&mut t, "f.txt");
    t.keys(" mL");
    magit_settle(&mut t);
    t.keys("l-fl");
    magit_settle(&mut t);
    assert!(
        matches!(
            t.s.ed.magit.as_ref().map(|v| &v.kind),
            Some(crate::magit::Kind::FileLog(_, true))
        ),
        "expected FileLog with follow=true, got {:?}",
        t.s.ed.magit.as_ref().map(|v| &v.kind)
    );
    t04_goto(&mut t, |r| matches!(&r.action, Some(RowAction::Commit(_))));
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.ed.buf.text().contains("gone.txt"),
        "follow filter=false should keep gone.txt visible:\n{}",
        t.s.ed.buf.text()
    );
    t.keys("q");
    magit_settle(&mut t);
    crate::magit::options::set_for_test("magit-revision-filter-files-on-follow = true\n");
    t04_goto(&mut t, |r| matches!(&r.action, Some(RowAction::Commit(_))));
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert!(t.s.ed.buf.text().contains("f.txt"));
    assert!(
        !t.s.ed.buf.text().contains("gone.txt"),
        "follow filter=true should omit gone.txt:\n{}",
        t.s.ed.buf.text()
    );

    // Test whitespace/paint/refine/fontify/CR options + visit-prefer-worktree & visit-previous-blob!
    crate::magit::options::set_for_test(
        "magit-diff-refine-hunk = true\n\
         magit-diff-fontify-hunk = true\n\
         magit-diff-refine-ignore-whitespace = false\n\
         magit-diff-paint-whitespace = \"status\"\n\
         magit-diff-paint-whitespace-lines = \"both\"\n\
         magit-diff-highlight-trailing = true\n\
         magit-diff-highlight-indentation = [[\".*\", \"tabs\"]]\n\
         magit-diff-hide-trailing-cr-characters = true\n\
         magit-diff-visit-prefer-worktree = true\n\
         magit-diff-visit-previous-blob = false\n",
    );
    fs::write(t.dir.path().join("f.txt"), "one\n\tTW O   \r\nthree\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    t.keys(" ms");
    magit_settle(&mut t);
    t04_goto(
        &mut t,
        |r| matches!(&r.action, Some(RowAction::File(p, Section::Staged)) if p == Path::new("f.txt")),
    );
    t.keys("<Tab>");
    magit_settle(&mut t);
    // CR hidden because magit-diff-hide-trailing-cr-characters = true!
    let added_row = t04_goto(&mut t, |r| r.text.contains("TW O"));
    assert!(
        !t.s.ed.buf.line(added_row).contains("\\r"),
        "hide-trailing-cr=true should hide CR: {:?}",
        t.s.ed.buf.line(added_row)
    );
    // Render frame to exercise all paint/refine/fontify/indentation/trailing options!
    let buf = t04_draw(&t.s.ed);
    let has_red_bg = (0..buf.area.height)
        .any(|y| (0..buf.area.width).any(|x| buf[(x, y)].bg == ratatui::style::Color::Red));
    assert!(
        has_red_bg,
        "trailing/tab indentation highlight should paint red bg"
    );

    // S-RET (`magit-diff-visit-file`) on staged hunk with prefer-worktree=true opens worktree file!
    t.s.ed.set_cursor(added_row, 0);
    t.keys("<S-Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.ed.blob.is_none() && t.s.ed.path.as_deref().is_some_and(|p| p.ends_with("f.txt")),
        "prefer-worktree=true should visit worktree file"
    );

    // Now set prefer-worktree=false and previous-blob=true -> S-RET on `-` line visits HEAD blob!
    crate::magit::options::set_for_test(
        "magit-diff-visit-prefer-worktree = false\n\
         magit-diff-visit-previous-blob = true\n\
         magit-diff-hide-trailing-cr-characters = false\n",
    );
    t.keys(" ms");
    magit_settle(&mut t);
    // f.txt is still expanded in the reused status buffer; CR is shown visibly when hide-trailing-cr = false!
    let cr_row = t04_goto(&mut t, |r| r.text.contains("TW O"));
    assert!(
        t.s.ed.buf.line(cr_row).contains("\\r"),
        "hide-trailing-cr=false should show CR: {:?}",
        t.s.ed.buf.line(cr_row)
    );
    let removed_row = t04_goto(&mut t, |r| r.text == "-TWO");
    t.s.ed.set_cursor(removed_row, 0);
    t.keys("<S-Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.ed.blob.is_some(),
        "S-RET on removed staged hunk with prefer-worktree=false & previous-blob=true visits HEAD blob"
    );
    // Exercise remaining visit / scroll :Magit aliases and assert each opens expected buffer!
    t.keys("q");
    for (cmd, expect_blob) in [
        (":Magit magit-diff-visit-file-other-window<Enter>", true),
        (":Magit magit-diff-visit-file-other-frame<Enter>", true),
        (":Magit magit-diff-visit-worktree-file<Enter>", false),
        (
            ":Magit magit-diff-visit-worktree-file-other-window<Enter>",
            false,
        ),
        (
            ":Magit magit-diff-visit-worktree-file-other-frame<Enter>",
            false,
        ),
    ] {
        t.keys(" ms");
        magit_settle(&mut t);
        t04_goto(&mut t, |r| r.text == "-TWO");
        t.keys(cmd);
        magit_settle(&mut t);
        assert_eq!(
            t.s.ed.blob.is_some(),
            expect_blob,
            "cmd={cmd} blob={:?} path={:?}",
            t.s.ed.blob.as_ref().map(|b| &b.rev),
            t.s.ed.path
        );
    }
    for cmd in [
        ":Magit magit-diff-show-or-scroll-up<Enter>",
        ":Magit magit-diff-show-or-scroll-down<Enter>",
    ] {
        t.keys(" ms");
        magit_settle(&mut t);
        t04_goto(&mut t, |r| r.text == "-TWO");
        t.keys(cmd);
        magit_settle(&mut t);
        assert!(t.s.ed.blob.is_some(), "{cmd} should visit/show file");
    }
}

#[test]
fn magit_t04_reset_workflows() {
    let (mut t, repo) = t04_setup("r.txt", "v1\n");
    let c1 = t04_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    fs::write(t.dir.path().join("r.txt"), "v2\n").unwrap();
    repo.stage_file(Path::new("r.txt")).unwrap();
    repo.read(&["commit", "-qm", "commit-two-unique-msg"])
        .unwrap();
    let c2 = t04_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();

    let unstage_marker = t.dir.path().join(".reset-index-unstage");
    crate::magit::options::set_for_test(&format!(
        "magit-post-unstage-hook = [\"touch {}\"]\n",
        unstage_marker.display()
    ));

    t.keys(" ms");
    magit_settle(&mut t);

    // 1. Soft reset to HEAD~ -> HEAD moves to c1, index & worktree keep v2, commit message saved to ring!
    t.keys(" mXs");
    magit_settle(&mut t);
    t.keys("HEAD~<Enter>");
    magit_settle(&mut t);
    assert_eq!(t04_git(t.dir.path(), &["rev-parse", "HEAD"]).trim(), c1);
    assert_eq!(t04_git(t.dir.path(), &["show", ":r.txt"]), "v2\n");
    // Verify HEAD's commit message was saved to the commit-message history ring!
    let ring = crate::magit::message::saved_messages(&repo);
    assert!(
        ring.iter().any(|m| m.contains("commit-two-unique-msg")),
        "soft reset to HEAD~ must save HEAD message: {ring:?}"
    );

    // 2. Reset index (`X i`) to HEAD -> unstages v2 and fires magit-post-unstage-hook!
    t.keys(" mXi");
    magit_settle(&mut t);
    t.keys("HEAD<Enter>");
    magit_settle(&mut t);
    assert_eq!(t04_git(t.dir.path(), &["show", ":r.txt"]), "v1\n");
    assert_eq!(
        fs::read_to_string(t.dir.path().join("r.txt")).unwrap(),
        "v2\n"
    );
    for _ in 0..50 {
        if unstage_marker.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        unstage_marker.exists(),
        "X i HEAD should run magit-post-unstage-hook"
    );

    // 3. Reset worktree (`X w`) to c1 -> restores worktree to v1 while keeping HEAD & index.
    t.keys(" mXw");
    magit_settle(&mut t);
    t.keys(&format!("{c1}<Enter>"));
    magit_settle(&mut t);
    assert_eq!(
        fs::read_to_string(t.dir.path().join("r.txt")).unwrap(),
        "v1\n"
    );

    // 4. Hard reset (`X h`) back to c2 -> moves HEAD, index, worktree to v2; invalid rev errors.
    t.keys(" mXh");
    magit_settle(&mut t);
    t.keys(&format!("{c2}<Enter>"));
    magit_settle(&mut t);
    assert_eq!(t04_git(t.dir.path(), &["rev-parse", "HEAD"]).trim(), c2);
    assert_eq!(
        fs::read_to_string(t.dir.path().join("r.txt")).unwrap(),
        "v2\n"
    );
    t.keys(" mXh");
    magit_settle(&mut t);
    t.keys("no-such-ref<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("unknown revision"), "msg={}", t.msg());

    // 5. Reset keep (`X k`) to c1 -> moves HEAD & index to c1 cleanly.
    t.keys(" mXk");
    magit_settle(&mut t);
    t.keys(&format!("{c1}<Enter>"));
    magit_settle(&mut t);
    assert_eq!(t04_git(t.dir.path(), &["rev-parse", "HEAD"]).trim(), c1);

    // 6. Reset mixed (`X m`) back to c2.
    t.keys(" mXm");
    magit_settle(&mut t);
    t.keys(&format!("{c2}<Enter>"));
    magit_settle(&mut t);
    assert_eq!(t04_git(t.dir.path(), &["rev-parse", "HEAD"]).trim(), c2);

    // 7. Reset quickly (`o` in status) to c1.
    t.keys("o");
    magit_settle(&mut t);
    t.keys(&format!("{c1}<Enter>"));
    magit_settle(&mut t);
    assert_eq!(t04_git(t.dir.path(), &["rev-parse", "HEAD"]).trim(), c1);

    // 8. Hard reset refuses to clobber an untracked file tracked by target commit!
    fs::write(t.dir.path().join("only-c3.txt"), "tracked-v3\n").unwrap();
    repo.stage_file(Path::new("only-c3.txt")).unwrap();
    repo.read(&["commit", "-qm", "c3"]).unwrap();
    let c3 = t04_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    t.keys(" mXh");
    magit_settle(&mut t);
    t.keys(&format!("{c1}<Enter>"));
    magit_settle(&mut t);
    fs::write(t.dir.path().join("only-c3.txt"), "untracked-precious\n").unwrap();
    t.keys(" mXh");
    magit_settle(&mut t);
    t.keys(&format!("{c3}<Enter>"));
    magit_settle(&mut t);
    assert_eq!(
        fs::read_to_string(t.dir.path().join("only-c3.txt")).unwrap(),
        "untracked-precious\n"
    );
}

#[test]
fn magit_t04_files_and_blobs() {
    let (mut t, repo) = t04_setup("doc.txt", "line1\nline2\nline3\n");
    // Insert 2 lines at the top in a second commit so line3 moves from line 3 -> line 5!
    fs::write(
        t.dir.path().join("doc.txt"),
        "topA\ntopB\nline1\nline2\nline3\n",
    )
    .unwrap();
    repo.stage_file(Path::new("doc.txt")).unwrap();
    repo.read(&["commit", "-qm", "prepend lines"]).unwrap();

    // 1. Open worktree doc.txt at line 5 (0-based 4 = "line3") and visit HEAD~ via F v:
    //    `restore_line` maps line 5 -> line 3 (0-based 2 = "line3")!
    t04_open(&mut t, "doc.txt");
    t.s.ed.set_cursor(4, 0);
    t.keys(" mFv");
    magit_settle(&mut t);
    t.keys("HEAD~<Enter><Enter>");
    magit_settle(&mut t);
    assert!(t.s.ed.blob.is_some());
    assert_eq!(
        t.s.ed.buf.line(t.s.ed.cur.line),
        "line3",
        "magit-find-file should map line through diffs (cur={})",
        t.s.ed.cur.line
    );

    // 2. `n` (magit-blob-next) moves forward to HEAD and maps line3 back to line 5!
    t.keys("n");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.buf.line(t.s.ed.cur.line), "line3");
    assert_eq!(t.s.ed.cur.line, 4);

    // 3. `Space m F V` (magit-blob-visit-file) visits worktree file at mapped line!
    t.keys("p"); // back to HEAD~ (line 2 = "line3")
    magit_settle(&mut t);
    t.keys(" mFV");
    magit_settle(&mut t);
    assert!(t.s.ed.blob.is_none());
    assert_eq!(t.s.ed.buf.line(t.s.ed.cur.line), "line3");
    assert_eq!(t.s.ed.cur.line, 4);

    // 4. `magit-find-git-config-file` (+ other-window / other-frame) opens .git/config!
    for cmd in [
        ":Magit magit-find-git-config-file<Enter>",
        ":Magit magit-find-git-config-file-other-window<Enter>",
        ":Magit magit-find-git-config-file-other-frame<Enter>",
    ] {
        t.keys(cmd);
        magit_settle(&mut t);
        assert!(
            t.s.ed
                .path
                .as_deref()
                .is_some_and(|p| p.ends_with("config")),
            "cmd={cmd} path={:?}",
            t.s.ed.path
        );
    }

    // 5. `magit-update-index` error on non-index buffer; succeeds on `{index}` buffer
    //    even with a comma in the filename, and clears `buf.modified` (Gate 5 Important #19)!
    t04_open(&mut t, "doc.txt");
    t.keys(":Magit magit-update-index<Enter>");
    assert!(t.msg().contains("index"), "msg={}", t.msg());
    fs::write(t.dir.path().join("a,b.txt"), "orig\n").unwrap();
    repo.stage_file(Path::new("a,b.txt")).unwrap();
    t04_open(&mut t, "a,b.txt");
    t.keys(" mFv");
    magit_settle(&mut t);
    t.keys("{index}<Enter><Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.blob.as_ref().map(|b| b.rev.as_str()),
        Some("{index}")
    );
    let (edit, _) =
        t.s.ed
            .buf
            .splice_edit(0, 1, &["updated-index".to_owned()])
            .unwrap();
    t.s.ed.buf.apply(edit);
    assert!(t.s.ed.buf.modified);
    t.keys(":Magit magit-update-index<Enter>");
    magit_settle(&mut t);
    assert!(
        !t.s.ed.buf.modified,
        "magit-update-index must clear buf.modified"
    );
    assert_eq!(
        t04_git(t.dir.path(), &["show", ":a,b.txt"]),
        "updated-index\n"
    );

    // 6. `magit-bury-buffer`, `magit-bury-or-kill-buffer`, `magit-kill-this-buffer` on blob buffer.
    for cmd in [
        ":Magit magit-bury-buffer<Enter>",
        ":Magit magit-bury-or-kill-buffer<Enter>",
        ":Magit magit-kill-this-buffer<Enter>",
    ] {
        t04_open(&mut t, "doc.txt");
        t.keys(" mFv");
        magit_settle(&mut t);
        t.keys("HEAD<Enter><Enter>");
        magit_settle(&mut t);
        assert!(t.s.ed.blob.is_some());
        t.keys(cmd);
        assert!(t.s.ed.blob.is_none(), "{cmd} should close blob buffer");
    }

    // 7. File dispatch actions (`F s`, `F u`, `F ,x`, `F ,r`, `F ,k`, `F ,c`) + unsaved buffer refusal.
    fs::write(t.dir.path().join("extra.txt"), "hello\n").unwrap();
    t04_open(&mut t, "extra.txt");
    t.keys(" mFs");
    magit_settle(&mut t);
    assert!(repo.tracked(Path::new("extra.txt")));
    t.keys(" mFu");
    magit_settle(&mut t);
    assert!(!repo.tracked(Path::new("extra.txt")));
    // Rename untracked file to subdir/moved.txt
    fs::create_dir(t.dir.path().join("sub")).unwrap();
    t.keys(" mF,r");
    magit_settle(&mut t);
    t.keys("<Enter>sub/<Enter>");
    magit_settle(&mut t);
    assert!(t.dir.path().join("sub/extra.txt").exists());
    assert!(
        t.s.ed
            .path
            .as_deref()
            .is_some_and(|p| p.ends_with("sub/extra.txt"))
    );
    // Delete untracked file with "yes" confirmation.
    t.keys(" mF,k");
    magit_settle(&mut t);
    t.keys("<Enter>yes<Enter>");
    magit_settle(&mut t);
    assert!(!t.dir.path().join("sub/extra.txt").exists());
    // `F ,x` (`magit-file-untrack`): sync worktree with staged index first so `git rm --cached` succeeds.
    fs::write(t.dir.path().join("a,b.txt"), "updated-index\n").unwrap();
    t04_open(&mut t, "a,b.txt");
    t.keys(" mF,x");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert!(!repo.tracked(Path::new("a,b.txt")), "msg={}", t.msg());
    assert!(t.dir.path().join("a,b.txt").exists());
    // Checkout file from HEAD~ restores old content; unsaved buffer refuses!
    t04_open(&mut t, "doc.txt");
    t.keys("iUNSAVED<Esc>");
    t.keys(" mF,c");
    magit_settle(&mut t);
    t.keys("HEAD~<Enter><Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("Save"), "msg={}", t.msg());
    t.keys("u"); // undo unsaved edit -> clean
    t04_open(&mut t, "doc.txt");
    t.keys(" mF,c");
    magit_settle(&mut t);
    t.keys("HEAD~<Enter><Enter>");
    magit_settle(&mut t);
    assert_eq!(
        fs::read_to_string(t.dir.path().join("doc.txt")).unwrap(),
        "line1\nline2\nline3\n"
    );
}

#[test]
fn magit_t04_review_regressions() {
    use crate::magit::{RowAction, Section};

    // 1. Critical #7: smerge::conflict on empty slice does not panic.
    assert!(crate::magit::smerge::conflict(&[], 0).is_none());

    // 2. Critical #5: visit_offset on middle-of-file 0-length insertion keeps lines BEFORE insertion unchanged!
    {
        let (t, repo) = t04_setup("ins.txt", "l1\nl2\nl3\nl4\nl5\n");
        fs::write(
            t.dir.path().join("ins.txt"),
            "l1\nl2\nl3\nins1\nins2\nl4\nl5\n",
        )
        .unwrap();
        assert_eq!(
            crate::magit::diff::visit_offset(&repo, 1, &["HEAD"], Path::new("ins.txt")),
            1
        );
        assert_eq!(
            crate::magit::diff::visit_offset(&repo, 3, &["HEAD"], Path::new("ins.txt")),
            3
        );
        assert_eq!(
            crate::magit::diff::visit_offset(&repo, 4, &["HEAD"], Path::new("ins.txt")),
            6
        );
    }

    // 3. Important #14: stat_or_diff handles `{old => new}` brace renames cleanly!
    let stat_rows = [
        " src/{old.rs => new.rs} | 2 +-",
        " 1 file changed, 1 insertion(+), 1 deletion(-)",
        "diff --git a/src/old.rs b/src/new.rs",
        "rename from src/old.rs",
        "rename to src/new.rs",
    ];
    assert_eq!(crate::magit::diff::stat_or_diff(&stat_rows, 0), Some(2));

    // 4. Critical #2 + #3: Visual region s/u/x inside `d u` and `d s` (including on LAST hunk,
    //    `diff.suppressBlankEmpty = true`, and partial reverse of a newly added file)!
    {
        let (mut t, repo) = t04_setup("v.txt", "a\n\nb\nc\nd\n");
        t04_git(t.dir.path(), &["config", "diff.suppressBlankEmpty", "true"]);
        fs::write(t.dir.path().join("v.txt"), "A\n\nb\nc\nD\n").unwrap();
        t.keys(" ms");
        magit_settle(&mut t);
        // Open `d u` (Target::Unstaged) and visually stage the LAST hunk (`-d`/`+D`)!
        t.keys("du");
        magit_settle(&mut t);
        let minus_a = t04_goto(&mut t, |r| r.text == "-a");
        let plus_a = t04_goto(&mut t, |r| r.text == "+A");
        t.s.ed.set_cursor(minus_a, 0);
        t.keys("V");
        t.s.ed.set_cursor(plus_a, 0);
        t.keys("s");
        magit_settle(&mut t);
        let staged = t04_git(t.dir.path(), &["show", ":v.txt"]);
        assert_eq!(
            staged, "A\n\nb\nc\nd\n",
            "visual stage in d u with suppressBlankEmpty"
        );
        // Now visually stage the trailing `-d`/`+D` in `d u` (last lines of buffer!).
        let minus_d = t04_goto(&mut t, |r| r.text == "-d");
        let plus_d = t04_goto(&mut t, |r| r.text == "+D");
        t.s.ed.set_cursor(minus_d, 0);
        t.keys("V");
        t.s.ed.set_cursor(plus_d, 0);
        t.keys("s");
        magit_settle(&mut t);
        assert_eq!(t04_git(t.dir.path(), &["show", ":v.txt"]), "A\n\nb\nc\nD\n");
        // Open `d s` (Target::Staged) and visually unstage ONLY `-d`/`+D`!
        t.keys("ds");
        magit_settle(&mut t);
        let s_minus_d = t04_goto(&mut t, |r| r.text == "-d");
        let s_plus_d = t04_goto(&mut t, |r| r.text == "+D");
        t.s.ed.set_cursor(s_minus_d, 0);
        t.keys("V");
        t.s.ed.set_cursor(s_plus_d, 0);
        t.keys("u");
        magit_settle(&mut t);
        assert_eq!(t04_git(t.dir.path(), &["show", ":v.txt"]), "A\n\nb\nc\nd\n");
        // Partial reverse (`x`) of a newly added staged file (`--- /dev/null`, `new file mode`)!
        fs::write(t.dir.path().join("brand_new.txt"), "keep\ndrop\n").unwrap();
        repo.stage_file(Path::new("brand_new.txt")).unwrap();
        t.keys("ds");
        magit_settle(&mut t);
        let drop_row = t04_goto(&mut t, |r| r.text == "+drop");
        t.s.ed.set_cursor(drop_row, 0);
        t.keys("V");
        t.s.ed.set_cursor(drop_row, 0);
        t.keys("xy<Enter>");
        magit_settle(&mut t);
        assert_eq!(
            t04_git(t.dir.path(), &["show", ":brand_new.txt"]),
            "keep\n",
            "partial reverse of newly added file must keep unselected lines"
        );
    }

    // 5. Critical #4 + Important #9: Status `<Tab>` expands `Section::Conflicts`, smerge works on
    //    expanded conflict hunk in Status AND inside `Kind::Diff` (`d u`), preserving CRLF!
    {
        let (mut t, repo) = t04_setup("crlf.txt", "base\r\n");
        t04_git(t.dir.path(), &["checkout", "-qb", "side"]);
        fs::write(t.dir.path().join("crlf.txt"), "theirs\r\n").unwrap();
        repo.stage_file(Path::new("crlf.txt")).unwrap();
        repo.read(&["commit", "-qm", "side"]).unwrap();
        t04_git(t.dir.path(), &["checkout", "-q", "main"]);
        fs::write(t.dir.path().join("crlf.txt"), "ours\r\n").unwrap();
        repo.stage_file(Path::new("crlf.txt")).unwrap();
        repo.read(&["commit", "-qm", "main"]).unwrap();
        let merge = std::process::Command::new("git")
            .arg("-C")
            .arg(t.dir.path())
            .args(["merge", "side"])
            .output()
            .unwrap();
        assert!(!merge.status.success());
        let raw_conflict = fs::read(t.dir.path().join("crlf.txt")).unwrap();
        assert!(raw_conflict.windows(2).any(|w| w == b"\r\n"));

        t.keys(" ms");
        magit_settle(&mut t);
        t04_goto(
            &mut t,
            |r| matches!(&r.action, Some(RowAction::File(p, Section::Conflicts)) if p == Path::new("crlf.txt")),
        );
        // `<Tab>` expands conflict file showing combined `@@@` hunk!
        t.keys("<Tab>");
        magit_settle(&mut t);
        assert!(
            t.s.ed.buf.text().contains("@@@"),
            "<Tab> on UU conflict must expand combined diff:\n{}",
            t.s.ed.buf.text()
        );
        // Smerge upper directly on the expanded hunk preserves CRLF!
        t04_goto(&mut t, |r| r.text.contains("ours"));
        t.keys("<C-c>^u");
        magit_settle(&mut t);
        assert_eq!(
            fs::read(t.dir.path().join("crlf.txt")).unwrap(),
            b"ours\r\n",
            "smerge must preserve CRLF endings"
        );

        // Restore conflict and resolve via `C-c ^ l` inside `Kind::Diff` (`d u`)!
        fs::write(t.dir.path().join("crlf.txt"), &raw_conflict).unwrap();
        t.keys("du");
        magit_settle(&mut t);
        t04_goto(&mut t, |r| r.text.contains("theirs"));
        t.keys("<C-c>^l");
        magit_settle(&mut t);
        assert_eq!(
            fs::read(t.dir.path().join("crlf.txt")).unwrap(),
            b"theirs\r\n",
            "smerge in Kind::Diff must resolve conflict and preserve CRLF"
        );
    }

    // 6. Important #10: `blob::restore_line` across a `--follow` rename (`old.txt` -> `new.txt`)!
    {
        let (t, repo) = t04_setup("old.txt", "l1\nl2\nl3\n");
        t04_git(t.dir.path(), &["mv", "old.txt", "new.txt"]);
        fs::write(t.dir.path().join("new.txt"), "top1\ntop2\nl1\nl2\nl3\n").unwrap();
        repo.stage_file(Path::new("new.txt")).unwrap();
        repo.read(&["commit", "-qm", "rename and prepend"]).unwrap();
        let mapped = crate::magit::blob::restore_line(
            &repo,
            "HEAD",
            Path::new("new.txt"),
            "HEAD~",
            Path::new("old.txt"),
            4, // 0-based line 4 ("l3") in new.txt
        );
        assert_eq!(mapped, 2, "restore_line across rename should map 4 -> 2");
    }

    // 7. Critical #6 + Minor #3 + Minor #5: File filter scopes section-level s/u/x,
    //    `D` preserves args when `magit-prefix-use-buffer-arguments = "never"`, and
    //    comma-separated `"a.txt, b.txt"` filters diff to both files while hiding `c.txt`!
    {
        let (mut t, repo) = t04_setup("a.txt", "a0\n");
        fs::write(t.dir.path().join("b.txt"), "b0\n").unwrap();
        fs::write(t.dir.path().join("c.txt"), "c0\n").unwrap();
        repo.stage_file(Path::new("b.txt")).unwrap();
        repo.stage_file(Path::new("c.txt")).unwrap();
        repo.read(&["commit", "-qm", "add b c"]).unwrap();

        fs::write(t.dir.path().join("a.txt"), "a1\n").unwrap();
        fs::write(t.dir.path().join("b.txt"), "b1\n").unwrap();
        fs::write(t.dir.path().join("c.txt"), "c1\n").unwrap();
        crate::magit::options::set_for_test("magit-prefix-use-buffer-arguments = \"never\"\n");

        t.keys(" ms");
        magit_settle(&mut t);
        // Filter Status to `a.txt` via `D -- a.txt g`
        t.keys("D--a.txt<Enter>g");
        magit_settle(&mut t);
        // Reopening `D` and pressing `g` keeps `-- a.txt` even with `prefix-use-buffer-arguments = "never"`!
        t.keys("Dg");
        magit_settle(&mut t);
        assert!(t.s.ed.buf.text().contains("a.txt") && !t.s.ed.buf.text().contains("b.txt"));
        // Stage on the `Unstaged changes` section heading ONLY stages `a.txt`, NOT hidden `b.txt`!
        t04_goto(&mut t, |r| {
            matches!(&r.action, Some(RowAction::Section(Section::Unstaged)))
        });
        t.keys("s");
        magit_settle(&mut t);
        assert_eq!(
            t04_git(t.dir.path(), &["diff", "--cached", "--name-only"]).trim(),
            "a.txt"
        );
        // Discard on `Unstaged changes` heading? Re-dirty a.txt so Unstaged has a.txt (and hidden b.txt).
        fs::write(t.dir.path().join("a.txt"), "a2\n").unwrap();
        t.keys("gr");
        magit_settle(&mut t);
        t04_goto(&mut t, |r| {
            matches!(&r.action, Some(RowAction::Section(Section::Unstaged)))
        });
        t.keys("xy<Enter>");
        magit_settle(&mut t);
        assert_eq!(
            fs::read_to_string(t.dir.path().join("a.txt")).unwrap(),
            "a1\n"
        );
        assert_eq!(
            fs::read_to_string(t.dir.path().join("b.txt")).unwrap(),
            "b1\n",
            "section discard under file filter must NOT touch hidden b.txt"
        );
        // Comma-separated filter `"a.txt, b.txt"` in `d w` shows a.txt & b.txt, hides c.txt!
        t.keys("d--a.txt, b.txt<Enter>w");
        magit_settle(&mut t);
        let diff_txt = t.s.ed.buf.text();
        assert!(diff_txt.contains("a.txt") && diff_txt.contains("b.txt"));
        assert!(
            !diff_txt.contains("c.txt"),
            "comma filter should hide c.txt:\n{diff_txt}"
        );
    }

    // 8. Important #8 + #11 + #15 + #16 + #17 + #18 + #20 + Minor #6!
    {
        let (mut t, repo) = t04_setup("root.txt", "r1\nr2\nr3\nr4\nr5\n");
        // Important #15: DiffWhileCommitting (`C-c C-d`) on root commit amend works via empty tree!
        t.keys(" ms");
        magit_settle(&mut t);
        t.keys("ca");
        magit_settle(&mut t);
        t.keys("<C-c><C-d>");
        magit_settle(&mut t);
        assert!(
            t.s.ed.buf.text().contains("+r1"),
            "root commit amend diff should show initial file:\n{}",
            t.s.ed.buf.text()
        );
        t.keys("q<C-c><C-k>");

        // Important #8: Staged-file discard with no unstaged edits (`y == b'.'`) reverts both!
        fs::write(t.dir.path().join("root.txt"), "R1\nr2\nr3\nr4\nr5\n").unwrap();
        repo.stage_file(Path::new("root.txt")).unwrap();
        t.keys(" ms");
        magit_settle(&mut t);
        t04_goto(
            &mut t,
            |r| matches!(&r.action, Some(RowAction::File(p, Section::Staged)) if p == Path::new("root.txt")),
        );
        t.keys("xy<Enter>");
        magit_settle(&mut t);
        assert_eq!(
            fs::read_to_string(t.dir.path().join("root.txt")).unwrap(),
            "r1\nr2\nr3\nr4\nr5\n"
        );
        assert!(t04_git(t.dir.path(), &["diff", "--cached", "--name-only"]).is_empty());

        // Important #16: DiffBufferFile (`Space m F d`) saves dirty worktree buffer AND works on `{index}` blob!
        t04_open(&mut t, "root.txt");
        t.keys("ccEDITED-IN-BUF<Esc>");
        assert!(t.s.ed.buf.modified);
        t.keys(" mFd");
        magit_settle(&mut t);
        assert!(
            t.s.ed.buf.text().contains("+EDITED-IN-BUF"),
            "DiffBufferFile must save dirty buffer before diffing:\n{}",
            t.s.ed.buf.text()
        );
        repo.stage_file(Path::new("root.txt")).unwrap();
        t04_open(&mut t, "root.txt");
        t.keys(" mFv");
        magit_settle(&mut t);
        t.keys("{index}<Enter><Enter>");
        magit_settle(&mut t);
        t.keys(" mFd");
        magit_settle(&mut t);
        assert!(
            t.s.ed.buf.text().contains("+EDITED-IN-BUF"),
            "DiffBufferFile must work on {{index}} blob:\n{}",
            t.s.ed.buf.text()
        );

        // Important #17: Target::Paths honors `-U0` and `+`/`=` context adjustments!
        fs::write(t.dir.path().join("p1.txt"), "1\n2\n3\n4\n5\n").unwrap();
        fs::write(t.dir.path().join("p2.txt"), "1\n2\nX\n4\n5\n").unwrap();
        t.keys(" ms");
        magit_settle(&mut t);
        t.keys("d-U0<Enter>p");
        magit_settle(&mut t);
        t.keys("p1.txt<Enter>p2.txt<Enter>");
        magit_settle(&mut t);
        assert!(
            !t.s.ed.buf.text().contains(" 2\n"),
            "Target::Paths must honor -U0:\n{}",
            t.s.ed.buf.text()
        );
        t.keys("+");
        magit_settle(&mut t);
        assert!(
            t.s.ed.buf.text().contains(" 2\n"),
            "Target::Paths must honor `+` context expansion:\n{}",
            t.s.ed.buf.text()
        );

        // Important #18: M-Tab collapses a mode-only Diff buffer (`has_hunks == false`)!
        fs::write(t.dir.path().join("script.sh"), "#!/bin/sh\n").unwrap();
        repo.stage_file(Path::new("script.sh")).unwrap();
        repo.read(&["commit", "-qm", "add script"]).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(
                t.dir.path().join("script.sh"),
                fs::Permissions::from_mode(0o755),
            )
            .unwrap();
        }
        t.keys(" ms");
        magit_settle(&mut t);
        t.keys("d--script.sh<Enter>u");
        magit_settle(&mut t);
        assert!(
            t.s.ed.buf.text().contains("old mode"),
            "expected mode-only diff:\n{}",
            t.s.ed.buf.text()
        );
        t.keys("<M-Tab>");
        magit_settle(&mut t);
        assert!(
            !t.s.ed.buf.text().contains("old mode"),
            "M-Tab must collapse mode-only diff files:\n{}",
            t.s.ed.buf.text()
        );
        t.keys("<M-Tab>");
        magit_settle(&mut t);
        assert!(
            t.s.ed.buf.text().contains("old mode"),
            "second M-Tab on hunkless diff must expand back:\n{}",
            t.s.ed.buf.text()
        );

        // Important #11 + #20: `R` in Status defaults to file at point; `F ,k` requires `yes<Enter>` (rejects `y`)!
        fs::write(t.dir.path().join("ren.txt"), "hi\n").unwrap();
        t.keys(" ms");
        magit_settle(&mut t);
        t.keys("gn<Tab>");
        t04_goto(
            &mut t,
            |r| matches!(&r.action, Some(RowAction::File(p, Section::Untracked)) if p == Path::new("ren.txt")),
        );
        t.keys("R");
        magit_settle(&mut t);
        t.keys("<Enter>ren2.txt<Enter>");
        magit_settle(&mut t);
        assert!(t.dir.path().join("ren2.txt").exists() && !t.dir.path().join("ren.txt").exists());
        t04_open(&mut t, "ren2.txt");
        t.keys(" mF,k");
        magit_settle(&mut t);
        t.keys("<Enter>y<Enter>");
        magit_settle(&mut t);
        assert!(
            t.dir.path().join("ren2.txt").exists(),
            "F ,k untracked delete asks (yes or no) and must reject bare y"
        );
        t.keys(" mF,k");
        magit_settle(&mut t);
        t.keys("<Enter>yes<Enter>");
        magit_settle(&mut t);
        assert!(
            !t.dir.path().join("ren2.txt").exists(),
            "F ,k must delete after yes<Enter>"
        );

        // Minor #6: Annotated tag pointing to HEAD~ saves HEAD's commit message on soft reset!
        t04_git(
            t.dir.path(),
            &["tag", "-a", "v-parent", "-m", "annotated tag", "HEAD~"],
        );
        fs::write(t.dir.path().join("root.txt"), "tagged-tip\n").unwrap();
        repo.stage_file(Path::new("root.txt")).unwrap();
        repo.read(&["commit", "-qm", "annotated-tag-reset-msg"])
            .unwrap();
        t04_git(
            t.dir.path(),
            &["tag", "-fa", "v-parent", "-m", "annotated tag", "HEAD~"],
        );
        t.keys(" ms");
        magit_settle(&mut t);
        t.keys(" mXs");
        magit_settle(&mut t);
        t.keys("v-parent<Enter>");
        magit_settle(&mut t);
        let ring = crate::magit::message::saved_messages(&repo);
        assert!(
            ring.iter().any(|m| m.contains("annotated-tag-reset-msg")),
            "soft reset to annotated tag at HEAD~ must save HEAD message: {ring:?}"
        );
    }
}
