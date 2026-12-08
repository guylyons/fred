//! Magit acceptance scenarios, roadmap track 6 (docs/magit-roadmap.md).
#![allow(unused_imports)]
use super::*;

#[test]
fn magit_t06_stash_both_defaults_custom_message_untracked_and_errors() {
    // Unborn HEAD -> upstream error "You do not have the initial commit yet".
    let mut t = T::open(Some("f.txt"), Some("one\n"));
    magit_repo(&t);
    t.keys(" mzz");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert!(
        t.msg().contains("You do not have the initial commit yet"),
        "{}",
        t.msg()
    );

    // Committed repo, clean worktree -> "No local changes to save".
    let repo = crate::magit::repo::Repo::discover(t.dir.path()).unwrap();
    repo.read(&["config", "user.name", "Fred"]).unwrap();
    repo.read(&["config", "user.email", "fred@example.test"])
        .unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "initial"]).unwrap();
    t.keys(" mzz");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("No local changes to save"), "{}", t.msg());

    // Default message (empty Enter) uses "On main: <short> <subject>".
    fs::write(t.dir.path().join("f.txt"), "edited\n").unwrap();
    t.keys(" mzz");
    magit_settle(&mut t);
    assert!(
        t.cmdline_text().is_empty() && matches!(t.s.ed.mode, Mode::Command(_)),
        "expected stash message prompt"
    );
    t.keys("<Enter>");
    magit_settle(&mut t);
    let stashes = repo.stashes().unwrap();
    assert_eq!(stashes.len(), 1);
    assert!(
        stashes[0].subject.starts_with("On main: ") && stashes[0].subject.ends_with(" initial"),
        "{}",
        stashes[0].subject
    );
    assert_eq!(
        fs::read_to_string(t.dir.path().join("f.txt")).unwrap(),
        "one\n"
    );

    // -u saves untracked files, leaves ignored files untouched, custom message is verbatim.
    fs::write(t.dir.path().join(".gitignore"), "ign.txt\n").unwrap();
    repo.stage_file(Path::new(".gitignore")).unwrap();
    repo.read(&["commit", "-qm", "ignore"]).unwrap();
    fs::write(t.dir.path().join("new.txt"), "untracked\n").unwrap();
    fs::write(t.dir.path().join("ign.txt"), "ignored\n").unwrap();
    t.keys(" mz-uz");
    magit_settle(&mut t);
    t.keys("custom verbatim<Enter>");
    magit_settle(&mut t);
    let stashes = repo.stashes().unwrap();
    assert_eq!(stashes[0].subject, "custom verbatim");
    assert!(!t.dir.path().join("new.txt").exists());
    assert!(t.dir.path().join("ign.txt").exists());
    assert_eq!(
        repo.read(&["show", "stash@{0}^3:new.txt"]).unwrap(),
        b"untracked\n"
    );
    assert!(repo.read(&["show", "stash@{0}^3:ign.txt"]).is_err());
}

#[test]
fn magit_t06_stash_both_merge_guard_abort_and_proceed() {
    let mut t = T::open(Some("f.txt"), Some("base\n"));
    let repo = magit_committed_fixture(&mut t);
    repo.read(&["checkout", "-qb", "side"]).unwrap();
    fs::write(t.dir.path().join("f.txt"), "side\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "side"]).unwrap();
    repo.read(&["checkout", "-q", "main"]).unwrap();
    fs::write(t.dir.path().join("f.txt"), "main\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "main"]).unwrap();
    // Create a merge conflict, then resolve & stage it so MERGE_HEAD remains.
    let _ = repo.read(&["merge", "side"]);
    assert!(repo.merge_in_progress());

    // Unresolved conflict: proceed still rejects via "Cannot save the current index state".
    t.keys(" mzz");
    magit_settle(&mut t);
    t.keys("n<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("Abort"), "{}", t.msg());
    assert!(repo.merge_in_progress());
    assert!(repo.stashes().unwrap().is_empty());

    // Confirming while conflict is unresolved asks for message then fails safely.
    t.keys(" mzz");
    magit_settle(&mut t);
    t.keys("y<Enter>");
    magit_settle(&mut t);
    t.keys("conflict stash<Enter>");
    magit_settle(&mut t);
    assert!(
        t.msg().contains("Cannot save the current index state"),
        "{}",
        t.msg()
    );

    // Resolve conflict (MERGE_HEAD still active), then confirm y -> stashes & resets.
    fs::write(t.dir.path().join("f.txt"), "resolved\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    assert!(repo.merge_in_progress());
    t.keys(" mzz");
    magit_settle(&mut t);
    t.keys("y<Enter>");
    magit_settle(&mut t);
    t.keys("during merge<Enter>");
    magit_settle(&mut t);
    assert!(!repo.merge_in_progress());
    assert_eq!(repo.stashes().unwrap()[0].subject, "during merge");
    assert_eq!(
        repo.read(&["show", "stash@{0}:f.txt"]).unwrap(),
        b"resolved\n"
    );
}

#[test]
fn magit_t06_stash_index_worktree_keep_index_and_snapshots() {
    let mut t = T::open(Some("f.txt"), Some("base\n"));
    let repo = magit_committed_fixture(&mut t);

    // Error paths when nothing matches the requested side.
    t.keys(" mzi");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("No staged changes to save"), "{}", t.msg());
    t.keys(" mzw");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert!(
        t.msg().contains("No unstaged changes to save"),
        "{}",
        t.msg()
    );

    // magit-stash-index (z i): stashes only staged changes (including binary), preserves unstaged edits.
    fs::write(t.dir.path().join("staged.txt"), "staged\n").unwrap();
    fs::write(t.dir.path().join("bin.dat"), b"\x00\x01\x02\xff").unwrap();
    repo.stage_file(Path::new("staged.txt")).unwrap();
    repo.stage_file(Path::new("bin.dat")).unwrap();
    fs::write(t.dir.path().join("f.txt"), "unstaged\n").unwrap();
    t.keys(" mzi");
    magit_settle(&mut t);
    t.keys("index only<Enter>");
    magit_settle(&mut t);
    assert_eq!(repo.stashes().unwrap()[0].subject, "index only");
    assert!(!t.dir.path().join("staged.txt").exists());
    assert!(!t.dir.path().join("bin.dat").exists());
    assert_eq!(
        fs::read_to_string(t.dir.path().join("f.txt")).unwrap(),
        "unstaged\n"
    );
    assert_eq!(
        repo.read(&["show", "stash@{0}:staged.txt"]).unwrap(),
        b"staged\n"
    );
    assert_eq!(
        repo.read(&["show", "stash@{0}:bin.dat"]).unwrap(),
        b"\x00\x01\x02\xff"
    );

    // magit-stash-worktree (z w): stashes only unstaged changes, keeps staged changes intact.
    fs::write(t.dir.path().join("staged2.txt"), "keep staged\n").unwrap();
    repo.stage_file(Path::new("staged2.txt")).unwrap();
    t.keys(" mzw");
    magit_settle(&mut t);
    t.keys("worktree only<Enter>");
    magit_settle(&mut t);
    assert_eq!(repo.stashes().unwrap()[0].subject, "worktree only");
    assert_eq!(
        repo.read(&["show", ":staged2.txt"]).unwrap(),
        b"keep staged\n"
    );
    assert_eq!(
        fs::read_to_string(t.dir.path().join("f.txt")).unwrap(),
        "base\n"
    );
    assert_eq!(
        repo.read(&["show", "stash@{0}:f.txt"]).unwrap(),
        b"unstaged\n"
    );

    // magit-stash-keep-index (z x): stashes both, leaves index & staged worktree intact.
    fs::write(t.dir.path().join("f.txt"), "extra unstaged\n").unwrap();
    t.keys(" mzx");
    magit_settle(&mut t);
    t.keys("keep idx<Enter>");
    magit_settle(&mut t);
    assert_eq!(repo.stashes().unwrap()[0].subject, "keep idx");
    assert_eq!(
        repo.read(&["show", ":staged2.txt"]).unwrap(),
        b"keep staged\n"
    );
    assert_eq!(
        fs::read_to_string(t.dir.path().join("f.txt")).unwrap(),
        "base\n"
    );
    assert_eq!(
        repo.read(&["show", "stash@{0}:f.txt"]).unwrap(),
        b"extra unstaged\n"
    );

    // magit-snapshot-index (z I): saves staged tree only, leaves worktree & index untouched.
    fs::write(t.dir.path().join("f.txt"), "dirty again\n").unwrap();
    t.keys(" mzI");
    magit_settle(&mut t);
    assert!(
        repo.stashes().unwrap()[0]
            .subject
            .starts_with("WIP on main: ")
    );
    assert_eq!(repo.read(&["show", "stash@{0}:f.txt"]).unwrap(), b"base\n");
    assert_eq!(
        repo.read(&["show", "stash@{0}:staged2.txt"]).unwrap(),
        b"keep staged\n"
    );
    assert_eq!(
        fs::read_to_string(t.dir.path().join("f.txt")).unwrap(),
        "dirty again\n"
    );

    // magit-snapshot-worktree (z W): saves unstaged tree only, leaves worktree & index untouched.
    t.keys(" mzW");
    magit_settle(&mut t);
    assert!(
        repo.stashes().unwrap()[0]
            .subject
            .starts_with("WIP on main: ")
    );
    assert_eq!(
        repo.read(&["show", "stash@{0}:f.txt"]).unwrap(),
        b"dirty again\n"
    );
    assert_eq!(
        repo.read(&["show", ":staged2.txt"]).unwrap(),
        b"keep staged\n"
    );
    assert_eq!(
        fs::read_to_string(t.dir.path().join("f.txt")).unwrap(),
        "dirty again\n"
    );
}

#[test]
fn magit_t06_stash_push_arguments_u_a_k_k() {
    let mut t = T::open(Some("f.txt"), Some("base\n"));
    let repo = magit_committed_fixture(&mut t);
    fs::write(t.dir.path().join(".gitignore"), "ign.txt\n").unwrap();
    repo.stage_file(Path::new(".gitignore")).unwrap();
    repo.read(&["commit", "-qm", "ignore"]).unwrap();

    // Push with -u and -k (--include-untracked --keep-index); P is at level 5.
    fs::write(t.dir.path().join("staged.txt"), "s\n").unwrap();
    repo.stage_file(Path::new("staged.txt")).unwrap();
    fs::write(t.dir.path().join("untracked.txt"), "u\n").unwrap();
    t.keys(" mz<C-x>l5<Enter>P-u-kP");
    magit_settle(&mut t);
    assert!(!t.dir.path().join("untracked.txt").exists());
    assert_eq!(repo.read(&["show", ":staged.txt"]).unwrap(), b"s\n");
    assert_eq!(
        repo.read(&["show", "stash@{0}^3:untracked.txt"]).unwrap(),
        b"u\n"
    );

    // Push with -a and -K (--all --no-keep-index).
    fs::write(t.dir.path().join("ign.txt"), "i\n").unwrap();
    t.keys(" mzP-a-KP");
    magit_settle(&mut t);
    assert!(!t.dir.path().join("ign.txt").exists());
    assert!(repo.read(&["show", ":staged.txt"]).is_err());
    assert_eq!(repo.read(&["show", "stash@{0}^3:ign.txt"]).unwrap(), b"i\n");
}

#[test]
fn magit_t06_stash_apply_pop_from_file_and_3way_reject_fallback() {
    let mut t = T::open(Some("f.txt"), Some("line1\nline2\nline3\n"));
    let repo = magit_committed_fixture(&mut t);

    // Create a stash with both staged and unstaged changes.
    fs::write(t.dir.path().join("f.txt"), "line1\nstaged2\nline3\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    fs::write(t.dir.path().join("f.txt"), "line1\nworktree2\nline3\n").unwrap();
    repo.save_stash(crate::magit::workflows::Operation::Stash, "both", &[])
        .unwrap();

    // Apply from a plain file buffer via Space m z a (defaults to stash@{0}).
    t.keys(" mza");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert_eq!(repo.stashes().unwrap().len(), 1);
    assert_eq!(
        repo.read(&["show", ":f.txt"]).unwrap(),
        b"line1\nstaged2\nline3\n"
    );
    assert_eq!(
        fs::read_to_string(t.dir.path().join("f.txt")).unwrap(),
        "line1\nworktree2\nline3\n"
    );

    // Reset worktree and test 3-way/reject fallback when unstaged changes collide!
    repo.read(&["reset", "--hard", "HEAD"]).unwrap();
    fs::write(t.dir.path().join("f.txt"), "line1\nlocal-conflict\nline3\n").unwrap();

    // Cancel [c] leaves file untouched and retains stash.
    t.keys(" mza");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert!(matches!(t.s.ed.mode, Mode::Command(_)));
    t.keys("c<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("Abort"), "{}", t.msg());
    assert_eq!(
        fs::read_to_string(t.dir.path().join("f.txt")).unwrap(),
        "line1\nlocal-conflict\nline3\n"
    );

    // Reject [r] runs git apply --reject and creates f.txt.rej, retaining stash.
    t.keys(" mza");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    t.keys("r<Enter>");
    magit_settle(&mut t);
    assert!(t.dir.path().join("f.txt.rej").exists(), "{}", t.msg());
    assert_eq!(repo.stashes().unwrap().len(), 1);
    fs::remove_file(t.dir.path().join("f.txt.rej")).unwrap();

    // Stage + 3-way [s] stages conflicting file and runs git apply --3way (installs conflict markers).
    t.keys(" mza");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    t.keys("s<Enter>");
    magit_settle(&mut t);
    let content = fs::read_to_string(t.dir.path().join("f.txt")).unwrap();
    assert!(
        content.contains("<<<<<<<"),
        "expected 3way conflict: {content}"
    );
    assert_eq!(repo.stashes().unwrap().len(), 1);

    // With magit-no-confirm = ["stash-apply-3way"], skips the [s]/[r]/[c] prompt!
    crate::magit::options::set_for_test(r#"magit-no-confirm = ["stash-apply-3way"]"#);
    repo.read(&["reset", "--hard", "HEAD"]).unwrap();
    fs::write(t.dir.path().join("f.txt"), "line1\nlocal-conflict\nline3\n").unwrap();
    t.keys(" mza");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.mode, Mode::Normal, "should not ask when no-confirm");
    let content = fs::read_to_string(t.dir.path().join("f.txt")).unwrap();
    assert!(
        content.contains("<<<<<<<"),
        "expected auto 3way conflict: {content}"
    );

    // Clean worktree + Pop from file buffer via Space m z p pops and drops stash.
    repo.read(&["reset", "--hard", "HEAD"]).unwrap();
    t.keys(" mzp");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert!(repo.stashes().unwrap().is_empty(), "{}", t.msg());
    assert_eq!(
        fs::read_to_string(t.dir.path().join("f.txt")).unwrap(),
        "line1\nworktree2\nline3\n"
    );
}

#[test]
fn magit_t06_stash_drop_multi_clear_branch_branch_here_and_format_patch() {
    let mut t = T::open(Some("f.txt"), Some("base\n"));
    let repo = magit_committed_fixture(&mut t);

    // Create 3 stashes.
    for name in ["one", "two", "three"] {
        fs::write(t.dir.path().join("f.txt"), format!("{name}\n")).unwrap();
        repo.save_stash(crate::magit::workflows::Operation::Stash, name, &[])
            .unwrap();
    }
    assert_eq!(repo.stashes().unwrap().len(), 3);

    // Visual multi-drop in Kind::Stashes: select stash@{0} and stash@{1}, press x.
    t.keys(" mzl");
    magit_settle(&mut t);
    t.s.ed.set_cursor(1, 0);
    t.keys("Vjx");
    magit_settle(&mut t);
    assert!(matches!(t.s.ed.mode, Mode::Command(_)));
    // magit-slow-confirm defaults to requiring "yes" for drop-stashes; "y" cancels.
    t.keys("y<Enter>");
    magit_settle(&mut t);
    assert_eq!(repo.stashes().unwrap().len(), 3);
    // Typing "yes" drops both in reverse order, leaving only "one".
    t.s.ed.set_cursor(1, 0);
    t.keys("Vjx");
    magit_settle(&mut t);
    t.keys("yes<Enter>");
    magit_settle(&mut t);
    let remaining = repo.stashes().unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].subject, "one");

    // magit-stash-format-patch (z f) writes 0001-one.patch and refuses to overwrite.
    t.keys(" mzf");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    let patch_path = t.dir.path().join("0001-one.patch");
    assert!(patch_path.exists(), "{}", t.msg());
    assert!(fs::read_to_string(&patch_path).unwrap().contains("+one"));
    t.keys(" mzf");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("0001-one.patch"), "{}", t.msg());
    fs::remove_file(&patch_path).unwrap();

    // magit-stash-branch-here (z B) creates branch at current HEAD, adjusts upstream, keeps stash.
    let bare = tempfile::tempdir().unwrap();
    crate::magit::repo::Repo {
        root: bare.path().to_path_buf(),
    }
    .read(&["init", "--bare", "-q", "-b", "main"])
    .unwrap();
    repo.read(&["remote", "add", "origin", &bare.path().to_string_lossy()])
        .unwrap();
    repo.read(&["push", "-q", "-u", "origin", "main"]).unwrap();
    repo.read(&["config", "branch.autoSetupMerge", "always"])
        .unwrap();
    crate::magit::options::set_for_test(r#"magit-branch-prefer-remote-upstream = ["main"]"#);

    fs::write(t.dir.path().join("other.txt"), "later\n").unwrap();
    repo.stage_file(Path::new("other.txt")).unwrap();
    repo.read(&["commit", "-qm", "later"]).unwrap();

    t.keys(" mzB");
    magit_settle(&mut t);
    t.keys("<Enter>here-branch<Enter>");
    magit_settle(&mut t);
    assert_eq!(repo.current_branch().unwrap(), "here-branch");
    assert!(t.dir.path().join("other.txt").exists());
    assert_eq!(
        fs::read_to_string(t.dir.path().join("f.txt")).unwrap(),
        "one\n"
    );
    assert_eq!(repo.stashes().unwrap().len(), 1);
    // adjust_upstream prefers origin/main when branching from main.
    let upstream = String::from_utf8_lossy(
        &repo
            .read(&["rev-parse", "--abbrev-ref", "here-branch@{upstream}"])
            .unwrap(),
    )
    .trim()
    .to_owned();
    assert_eq!(upstream, "origin/main");

    // magit-stash-branch (z b) creates branch at stash's original parent and drops stash.
    repo.read(&["checkout", "-q", "--", "f.txt"]).unwrap();
    repo.read(&["checkout", "-q", "main"]).unwrap();
    t.keys(" mzb");
    magit_settle(&mut t);
    t.keys("<Enter>from-parent<Enter>");
    magit_settle(&mut t);
    assert_eq!(repo.current_branch().unwrap(), "from-parent");
    assert!(!t.dir.path().join("other.txt").exists());
    assert_eq!(
        fs::read_to_string(t.dir.path().join("f.txt")).unwrap(),
        "one\n"
    );
    assert!(repo.stashes().unwrap().is_empty());

    // magit-stash-clear (x on Stashes heading in Kind::Stashes + Space m z C + ClearRef).
    repo.read(&["checkout", "-q", "--", "f.txt"]).unwrap();
    fs::write(t.dir.path().join("f.txt"), "clear-me\n").unwrap();
    repo.save_stash(crate::magit::workflows::Operation::Stash, "clear", &[])
        .unwrap();
    t.keys(" mzl");
    magit_settle(&mut t);
    t.s.ed.set_cursor(0, 0);
    t.keys("x");
    magit_settle(&mut t);
    t.keys("yes<Enter>");
    magit_settle(&mut t);
    assert!(repo.stashes().unwrap().is_empty(), "{}", t.msg());

    // ClearRef on a custom stash ref.
    let head = String::from_utf8_lossy(&repo.read(&["rev-parse", "HEAD"]).unwrap())
        .trim()
        .to_owned();
    repo.read(&["update-ref", "refs/custom-stash", &head])
        .unwrap();
    assert!(
        repo.stash_step(
            crate::magit::stash::Op::ClearRef("refs/custom-stash".into()),
            &["yes".into()]
        )
        .is_ok()
    );
    assert!(
        repo.read(&["rev-parse", "--verify", "refs/custom-stash"])
            .is_err()
    );
}

#[test]
fn magit_t06_stash_list_margin_autostash_show_diff_args_and_jump() {
    let mut t = T::open(Some("f.txt"), Some("1\n2\n3\n4\n5\n6\n7\n8\n"));
    let repo = magit_committed_fixture(&mut t);

    // gz when there are no stashes reports section not found.
    t.keys(" ms");
    magit_settle(&mut t);
    t.keys("gz");
    assert!(t.msg().contains("Stashes"), "{}", t.msg());

    // Create a stash with staged, unstaged, untracked, and a git note.
    fs::write(t.dir.path().join("staged.txt"), "s1\n").unwrap();
    repo.stage_file(Path::new("staged.txt")).unwrap();
    fs::write(t.dir.path().join("f.txt"), "1\n2\n3\n4\nFIVE\n6\n7\n8\n").unwrap();
    fs::write(t.dir.path().join("untracked.txt"), "u1\n").unwrap();
    repo.save_stash(
        crate::magit::workflows::Operation::Stash,
        "full stash",
        &["--include-untracked".into()],
    )
    .unwrap();
    repo.read(&["notes", "add", "-m", "stash note text", "stash@{0}"])
        .unwrap();

    // gz in status jumps to the Stashes section.
    t.keys("gr");
    magit_settle(&mut t);
    t.keys("gz");
    let line = t.s.ed.buf.line(t.s.ed.cur.line);
    assert!(line.starts_with("Stashes"), "cursor on {line:?}");

    // magit-stashes-margin option + magit-section-show-child-count false.
    crate::magit::options::set_for_test(
        r#"
magit-stashes-margin = [true, "age-abbreviated", "magit-log-margin-width", true, 12]
magit-section-show-child-count = false
"#,
    );
    t.keys(" mzl");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.buf.line(0), "Stashes");
    let view = t.s.ed.magit.as_ref().expect("stashes view");
    let margin = view
        .margin_at(1, crate::magit::margin::now())
        .expect("margin text");
    assert!(
        margin.contains("Fred"),
        "expected author in margin: {margin:?}"
    );

    // magit-stash-show via Space m z v from a plain buffer defaults to stash@{0},
    // capitalizes header "Stash@{0} ...", shows Notes/Unstaged/Staged/Untracked,
    // and supports +/-/= context and D refresh file filter.
    t.keys("q");
    t.keys(" mzv");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    let body = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(body.starts_with("Stash@{0} full stash\n"), "{body}");
    assert!(
        body.contains("Notes") && body.contains("stash note text"),
        "{body}"
    );
    assert!(
        body.contains("Unstaged") && body.contains("+FIVE"),
        "{body}"
    );
    assert!(body.contains("Staged") && body.contains("+s1"), "{body}");
    assert!(
        body.contains("Untracked files") && body.contains("+u1"),
        "{body}"
    );

    // '=' reduces context lines (3 -> 2 -> 1 -> 0); '+' increases it; '~' resets to default.
    t.keys("===");
    magit_settle(&mut t);
    let narrow = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(!narrow.contains(" 2\n"), "context should shrink: {narrow}");
    t.keys("~");
    magit_settle(&mut t);
    let default_ctx = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(
        default_ctx.contains(" 2\n"),
        "context should restore: {default_ctx}"
    );

    // D refresh with -- file filter limits stash diff to staged.txt; D F toggles filter off.
    t.keys("D--staged.txt<Enter>g");
    magit_settle(&mut t);
    let filtered = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(
        filtered.contains("+s1") && !filtered.contains("+FIVE"),
        "{filtered}"
    );
    t.keys("DF");
    magit_settle(&mut t);
    let unfiltered = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(unfiltered.contains("+FIVE"), "{unfiltered}");

    // Rebase autostash shows an AUTOSTASH row in both status and stashes list.
    repo.read(&["checkout", "-qb", "topic"]).unwrap();
    fs::write(t.dir.path().join("f.txt"), "topic\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "topic commit"]).unwrap();
    repo.read(&["checkout", "-q", "main"]).unwrap();
    fs::write(t.dir.path().join("f.txt"), "main conflict\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "main commit"]).unwrap();
    repo.read(&["checkout", "-q", "topic"]).unwrap();
    fs::write(t.dir.path().join("other.txt"), "dirty autostash\n").unwrap();
    repo.stage_file(Path::new("other.txt")).unwrap();
    repo.read(&["commit", "-qm", "other"]).unwrap();
    fs::write(t.dir.path().join("other.txt"), "uncommitted work\n").unwrap();
    let _ = repo.read(&["rebase", "--autostash", "main"]);
    assert!(
        repo.autostash().is_some(),
        "expected active rebase autostash"
    );
    // AUTOSTASH appears in both status (once Stashes section is expanded) and stashes list.
    t.keys(" ms");
    magit_settle(&mut t);
    t.keys("gz<Tab>");
    let status_text = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(status_text.contains("AUTOSTASH "), "{status_text}");
    t.keys(" mzl");
    magit_settle(&mut t);
    let list_text = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(list_text.contains("AUTOSTASH "), "{list_text}");
    // Pop/drop on AUTOSTASH gives a clear error instead of a stale-selection error.
    t.s.ed.set_cursor(1, 0);
    t.keys("x");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert!(
        t.msg().contains("Cannot drop rebase AUTOSTASH"),
        "{}",
        t.msg()
    );
    // Show AUTOSTASH via Enter on row 1.
    t.s.ed.set_cursor(1, 0);
    t.keys("<Enter>");
    magit_settle(&mut t);
    let auto_body = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(auto_body.contains("+uncommitted work"), "{auto_body}");
}

#[test]
fn magit_t06_stash_patch_hunk_apply_fold_blob_visit_and_buffer_reuse() {
    let mut t = T::open(Some("f.txt"), Some("base\n"));
    let repo = magit_committed_fixture(&mut t);
    fs::write(t.dir.path().join("staged.txt"), "s-line\n").unwrap();
    repo.stage_file(Path::new("staged.txt")).unwrap();
    fs::write(t.dir.path().join("f.txt"), "u-line\n").unwrap();
    fs::write(t.dir.path().join("extra.txt"), "untracked-line\n").unwrap();
    repo.save_stash(
        crate::magit::workflows::Operation::Stash,
        "multi-section",
        &["--include-untracked".into()],
    )
    .unwrap();

    // Enter on Stashes heading in Kind::Status opens Kind::Stashes.
    t.keys(" ms");
    magit_settle(&mut t);
    t.keys("gz<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.magit.as_ref().map(|v| &v.kind),
        Some(&crate::magit::Kind::Stashes)
    );

    // Open stash patch and verify folding Unstaged's file does NOT swallow Staged heading.
    t.s.ed.set_cursor(1, 0);
    t.keys("<Enter>");
    magit_settle(&mut t);
    let bufs_after_first = t.s.bufs.len();
    let find_line = |t: &T, needle: &str| -> usize {
        (0..t.s.ed.line_count())
            .find(|&i| t.s.ed.buf.line(i).contains(needle))
            .unwrap_or_else(|| {
                panic!(
                    "missing {needle:?} in:\n{}",
                    String::from_utf8_lossy(&t.s.ed.buf.to_bytes())
                )
            })
    };
    let f_row = find_line(&t, "modified   f.txt");
    t.s.ed.set_cursor(f_row, 0);
    t.keys("<Tab>");
    let folded = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(
        folded.contains("Staged\n"),
        "fold swallowed Staged:\n{folded}"
    );
    assert!(
        folded.contains("Untracked files\n"),
        "fold swallowed Untracked files:\n{folded}"
    );
    t.keys("<Tab>");

    // Pressing 'a' on the Unstaged hunk applies ONLY that hunk (f.txt), NOT staged.txt!
    let hunk_row = find_line(&t, "+u-line");
    t.s.ed.set_cursor(hunk_row, 0);
    t.keys("a");
    magit_settle(&mut t);
    assert_eq!(
        fs::read_to_string(t.dir.path().join("f.txt")).unwrap(),
        "u-line\n",
        "{}",
        t.msg()
    );
    assert!(
        !t.dir.path().join("staged.txt").exists(),
        "hunk apply should not apply whole stash"
    );

    // Pressing '-' on the same hunk reverses ONLY that hunk cleanly (no corrupt patch!).
    t.s.ed.set_cursor(hunk_row, 0);
    t.keys("-");
    magit_settle(&mut t);
    t.keys("y<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        fs::read_to_string(t.dir.path().join("f.txt")).unwrap(),
        "base\n",
        "{}",
        t.msg()
    );

    // S-Enter on a line in Staged opens the Staged blob (stash^2), not Unstaged!
    let staged_row = find_line(&t, "+s-line");
    t.s.ed.set_cursor(staged_row, 0);
    t.keys("<S-Enter>");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.buf.line(0), "s-line", "{}", t.msg());
    assert!(
        t.s.ed
            .blob
            .as_ref()
            .is_some_and(|b| b.rev.ends_with("^2") && b.file == Path::new("staged.txt")),
        "{:?}",
        t.s.ed.blob
    );
    t.keys("q");

    // Showing a second stash reuses the single unlocked StashPatch buffer.
    fs::write(t.dir.path().join("f.txt"), "second\n").unwrap();
    repo.save_stash(crate::magit::workflows::Operation::Stash, "second", &[])
        .unwrap();
    t.keys(" mzv");
    magit_settle(&mut t);
    t.keys("stash@{0}<Enter>");
    magit_settle(&mut t);
    assert_eq!(t.s.bufs.len(), bufs_after_first);
}

#[test]
fn magit_t06_stash_detached_head_literal_pathspec_and_pop_fallback() {
    let mut t = T::open(Some("f.txt"), Some("base\n"));
    let repo = magit_committed_fixture(&mut t);

    // Detached HEAD default message uses "On (no branch): ...".
    let head = String::from_utf8_lossy(&repo.read(&["rev-parse", "HEAD"]).unwrap())
        .trim()
        .to_owned();
    repo.read(&["checkout", "-q", "--detach", &head]).unwrap();
    fs::write(t.dir.path().join("f.txt"), "detached-edit\n").unwrap();
    t.keys(" mzz");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert!(
        repo.stashes().unwrap()[0]
            .subject
            .starts_with("On (no branch): "),
        "{:?}",
        repo.stashes().unwrap()[0].subject
    );
    repo.read(&["checkout", "-q", "main"]).unwrap();

    // Literal pathspec in 3way fallback: a glob-like filename "[a]*" must not stage "a1".
    fs::write(t.dir.path().join("[a]*"), "orig\n").unwrap();
    fs::write(t.dir.path().join("a1"), "other\n").unwrap();
    repo.stage_file(Path::new("[a]*")).unwrap();
    repo.stage_file(Path::new("a1")).unwrap();
    repo.read(&["commit", "-qm", "glob-file"]).unwrap();
    fs::write(t.dir.path().join("[a]*"), "from-stash\n").unwrap();
    repo.save_stash(crate::magit::workflows::Operation::Stash, "glob", &[])
        .unwrap();
    fs::write(t.dir.path().join("[a]*"), "local-change\n").unwrap();
    fs::write(t.dir.path().join("a1"), "must-stay-unstaged\n").unwrap();
    t.keys(" mza");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    t.keys("s<Enter>");
    magit_settle(&mut t);
    let staged = String::from_utf8_lossy(&repo.read(&["diff", "--cached", "--name-only"]).unwrap())
        .into_owned();
    assert!(
        !staged.contains("a1"),
        "glob expanded and staged a1: {staged}"
    );
    repo.read(&["reset", "--hard", "HEAD"]).unwrap();

    // Pop with Step 1 index conflict -> falls back and retains stash!
    fs::write(t.dir.path().join("f.txt"), "staged-in-stash\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.save_stash(
        crate::magit::workflows::Operation::Stash,
        "staged-conflict",
        &[],
    )
    .unwrap();
    fs::write(t.dir.path().join("f.txt"), "new-head\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "diverge"]).unwrap();
    let count_before = repo.stashes().unwrap().len();
    t.keys(" mzp");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        repo.stashes().unwrap().len(),
        count_before,
        "pop conflict must retain stash: {}",
        t.msg()
    );

    // Space m z k drops a single stash from any buffer and reports Deleted refs/stash@{0}.
    repo.read(&["reset", "--hard", "HEAD"]).unwrap();
    t.keys(" mzk");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert_eq!(repo.stashes().unwrap().len(), count_before - 1);
    assert!(
        t.msg().contains("Deleted refs/stash@{0} (was "),
        "{}",
        t.msg()
    );
}
