//! Magit acceptance scenarios, roadmap track 3 (docs/magit-roadmap.md).
#![allow(unused_imports)]
use super::*;

fn text(t: &T) -> String {
    String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned()
}

fn setup_remote(t: &T, repo: &crate::magit::repo::Repo) -> tempfile::TempDir {
    let bare = tempfile::tempdir().unwrap();
    let out = std::process::Command::new("git")
        .args(["init", "--bare", "-b", "main"])
        .arg(bare.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    let url = bare.path().display().to_string();
    repo.read(&["remote", "add", "origin", &url]).unwrap();
    repo.read(&["push", "-u", "origin", "main"]).unwrap();
    repo.read(&["config", "branch.main.pushRemote", "origin"])
        .unwrap();
    let _ = t;
    bare
}

#[test]
fn magit_t03_status_headers_hooks_hashes_error_and_filter() {
    let mut t = T::open(Some("f.txt"), Some("one\ntwo\n"));
    let repo = magit_committed_fixture(&mut t);
    let _bare = setup_remote(&t, &repo);
    repo.read(&["tag", "v1.0"]).unwrap();
    fs::write(t.dir.path().join("other.txt"), "other\n").unwrap();
    repo.stage_file(Path::new("other.txt")).unwrap();
    repo.read(&["commit", "-qm", "add other"]).unwrap();
    fs::write(t.dir.path().join("f.txt"), "ONE\ntwo\n").unwrap();
    fs::write(t.dir.path().join("other.txt"), "OTHER\n").unwrap();

    let head_short =
        String::from_utf8_lossy(&repo.read(&["rev-parse", "--short", "HEAD"]).unwrap())
            .trim()
            .to_owned();
    let up_short =
        String::from_utf8_lossy(&repo.read(&["rev-parse", "--short", "origin/main"]).unwrap())
            .trim()
            .to_owned();

    // Configure magit-status-show-hashes-in-headers + custom magit-status-headers-hook
    // (including user, repo, remote, error, diff-filter, and omitting tags).
    crate::magit::options::set_for_test(
        r#"
magit-status-show-hashes-in-headers = true
magit-status-headers-hook = [
  "magit-insert-error-header",
  "magit-insert-diff-filter-header",
  "magit-insert-head-branch-header",
  "magit-insert-upstream-branch-header",
  "magit-insert-push-branch-header",
  "magit-insert-user-header",
  "magit-insert-repo-header",
  "magit-insert-remote-header",
]
"#,
    );

    t.keys(" ms");
    magit_settle(&mut t);
    let body = text(&t);
    assert!(
        body.contains(&format!("Head:     {head_short} main add other")),
        "Head header must include short hash: {body}"
    );
    assert!(
        body.contains(&format!("Merge:    {up_short} origin/main")),
        "Merge header must include short hash: {body}"
    );
    assert!(
        body.contains(&format!("Push:     {up_short} origin/main")),
        "Push header must include short hash: {body}"
    );
    assert!(body.contains("User:     "), "User header missing: {body}");
    assert!(body.contains("Repo:     "), "Repo header missing: {body}");
    assert!(
        body.contains("Remote:   origin "),
        "Remote header missing: {body}"
    );
    assert!(
        !body.contains("Tag:") && !body.contains("Tags:"),
        "Tags header must be omitted when removed from hook: {body}"
    );
    assert!(
        body.contains("f.txt") && body.contains("other.txt"),
        "{body}"
    );

    // D (magit-diff-refresh) in Status with file filter `-- f.txt` triggers
    // magit-insert-diff-filter-header ("Filter! f.txt ...") and filters Unstaged changes.
    t.keys("D--f.txt<Enter>g");
    magit_settle(&mut t);
    let filtered = text(&t);
    assert!(
        filtered.contains("Filter!   f.txt [D to change, H for help]"),
        "expected Filter! header: {filtered}"
    );
    assert!(filtered.contains("modified   f.txt"), "{filtered}");
    assert!(
        !filtered.contains("modified   other.txt"),
        "other.txt must be filtered out: {filtered}"
    );
    // Toggle file filter off with :Magit magit-diff-toggle-file-filter.
    t.keys(":Magit magit-diff-toggle-file-filter<Enter>");
    magit_settle(&mut t);
    let unfiltered = text(&t);
    assert!(
        !unfiltered.contains("Filter!"),
        "Filter! must disappear when toggled off: {unfiltered}"
    );
    assert!(unfiltered.contains("modified   other.txt"), "{unfiltered}");

    // magit-insert-error-header: trigger a Git side-effect failure (branch delete of
    // non-existent ref via finish_git / Checkout failure), verify GitError! appears,
    // <Enter> opens process buffer, and gr clears GitError!.
    t.s.finish_git(
        crate::magit::repo::GitInvocation {
            expected_head: None,
            repo: repo.clone(),
            args: vec!["checkout".into(), "no-such-branch".into()],
            input: None,
            draft: None,
            draft_stamp: None,
            editor: false,
            env: vec![],
            after: None,
        },
        Err("pathspec 'no-such-branch' did not match".into()),
    );
    magit_settle(&mut t);
    let with_err = text(&t);
    assert!(
        with_err.contains("GitError! pathspec 'no-such-branch' did not match"),
        "expected GitError! header: {with_err}"
    );
    let err_row = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i).starts_with("GitError!"))
        .expect("GitError! row");
    t.s.ed.set_cursor(err_row, 0);
    t.keys("<Enter>");
    assert!(
        t.s.ed
            .magit
            .as_ref()
            .is_some_and(|v| v.kind == crate::magit::Kind::Process),
        "<Enter> on GitError! must open process buffer"
    );
    t.keys("qgr");
    magit_settle(&mut t);
    assert!(
        !text(&t).contains("GitError!"),
        "gr must clear GitError! header"
    );
}

#[test]
fn magit_t03_status_sections_hook_optional_lists_and_jumpers() {
    let mut t = T::open(Some("f.txt"), Some("one\n"));
    let repo = magit_committed_fixture(&mut t);
    let bare = setup_remote(&t, &repo);
    // Add .gitignore + tracked files a.txt, b.txt, c.txt + ignored.log + untracked.txt.
    fs::write(
        t.dir.path().join(".gitignore"),
        "ignored.log\nfrecency\nrecent\nswap/\n",
    )
    .unwrap();
    fs::write(t.dir.path().join("a.txt"), "a\n").unwrap();
    fs::write(t.dir.path().join("b.txt"), "b\n").unwrap();
    fs::write(t.dir.path().join("c.txt"), "c\n").unwrap();
    repo.stage_file(Path::new(".gitignore")).unwrap();
    repo.stage_file(Path::new("a.txt")).unwrap();
    repo.stage_file(Path::new("b.txt")).unwrap();
    repo.stage_file(Path::new("c.txt")).unwrap();
    repo.read(&["commit", "-qm", "add files"]).unwrap();
    repo.read(&["push", "origin", "main"]).unwrap();

    // Create 1 unpulled commit on bare remote (via a second clone) AND 1 local unpushed commit.
    let peer = tempfile::tempdir().unwrap();
    assert!(
        std::process::Command::new("git")
            .args(["clone", "-q"])
            .arg(bare.path())
            .arg(peer.path())
            .status()
            .unwrap()
            .success()
    );
    for args in [
        &["config", "user.name", "Peer"][..],
        &["config", "user.email", "peer@example.com"][..],
    ] {
        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(peer.path())
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
    fs::write(peer.path().join("remote.txt"), "from remote\n").unwrap();
    for args in [
        &["add", "remote.txt"][..],
        &["commit", "-qm", "remote commit"][..],
        &["push", "-q", "origin", "main"][..],
    ] {
        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(peer.path())
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
    repo.read(&["fetch", "-q", "origin"]).unwrap();
    fs::write(t.dir.path().join("local.txt"), "local\n").unwrap();
    repo.stage_file(Path::new("local.txt")).unwrap();
    repo.read(&["commit", "-qm", "local commit"]).unwrap();

    // Set assume-unchanged on a.txt, skip-worktree on b.txt, create ignored.log and untracked.txt.
    repo.read(&["update-index", "--assume-unchanged", "a.txt"])
        .unwrap();
    repo.read(&["update-index", "--skip-worktree", "b.txt"])
        .unwrap();
    fs::write(t.dir.path().join("ignored.log"), "secret\n").unwrap();
    fs::write(t.dir.path().join("untracked.txt"), "new\n").unwrap();

    crate::magit::options::set_for_test(
        r#"
magit-status-file-list-limit = 2
magit-status-sections-hook = [
  "magit-insert-status-headers",
  "magit-insert-untracked-files",
  "magit-insert-tracked-files",
  "magit-insert-ignored-files",
  "magit-insert-assume-unchanged-files",
  "magit-insert-skip-worktree-files",
  "magit-insert-unstaged-changes",
  "magit-insert-staged-changes",
  "magit-insert-unpushed-to-upstream-or-recent",
  "magit-insert-unpulled-from-upstream",
]
"#,
    );

    t.keys(" ms");
    magit_settle(&mut t);
    let body = text(&t);
    assert!(body.contains("Untracked files (1)…"), "{body}");
    assert!(body.contains("Tracked files (6)…"), "{body}");
    assert!(body.contains("Ignored files ("), "{body}");
    assert!(body.contains("Assume-unchanged files (1)…"), "{body}");
    assert!(body.contains("Skip-worktree files (1)…"), "{body}");
    assert!(body.contains("Unmerged into origin/main (1)"), "{body}");
    assert!(body.contains("Unpulled from origin/main (1)"), "{body}");

    // Jump to each optional section via :Magit magit-jump-to-* and status jump menu.
    t.keys(":Magit magit-jump-to-tracked<Enter>");
    assert!(
        t.s.ed
            .buf
            .line(t.s.ed.cur.line)
            .starts_with("Tracked files"),
        "{}",
        t.s.ed.buf.line(t.s.ed.cur.line)
    );
    // Expand Tracked files and verify magit-status-file-list-limit = 2 truncates with "4 files not listed".
    t.keys("<Tab>");
    assert!(text(&t).contains("4 files not listed"), "{}", text(&t));

    t.keys(":Magit magit-jump-to-ignored<Enter>");
    assert!(
        t.s.ed
            .buf
            .line(t.s.ed.cur.line)
            .starts_with("Ignored files"),
        "{}",
        t.s.ed.buf.line(t.s.ed.cur.line)
    );
    t.keys("<Tab>");
    let ign_row = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i) == "ignored.log")
        .expect("ignored.log row");
    t.s.ed.set_cursor(ign_row, 0);
    t.keys("<Enter>");
    assert!(
        t.s.ed
            .path
            .as_ref()
            .is_some_and(|p| p.ends_with("ignored.log")),
        "visiting ignored file should open ignored.log"
    );
    t.keys(" ms");
    magit_settle(&mut t);

    t.keys(":Magit magit-jump-to-assume-unchanged<Enter>");
    assert!(
        t.s.ed
            .buf
            .line(t.s.ed.cur.line)
            .starts_with("Assume-unchanged files"),
        "{}",
        t.s.ed.buf.line(t.s.ed.cur.line)
    );
    t.keys("<Tab>");
    assert!(text(&t).contains("a.txt"), "{}", text(&t));

    t.keys(":Magit magit-jump-to-skip-worktree<Enter>");
    assert!(
        t.s.ed
            .buf
            .line(t.s.ed.cur.line)
            .starts_with("Skip-worktree files"),
        "{}",
        t.s.ed.buf.line(t.s.ed.cur.line)
    );
    t.keys("<Tab>");
    assert!(text(&t).contains("b.txt"), "{}", text(&t));

    t.keys(":Magit magit-jump-to-untracked<Enter>");
    assert!(
        t.s.ed
            .buf
            .line(t.s.ed.cur.line)
            .starts_with("Untracked files")
    );

    // Jump menu 'h' (`:Magit magit-status-jump`) for pu (unpushed) and fu (unpulled).
    t.keys(":Magit magit-status-jump<Enter>pu");
    assert!(
        t.s.ed
            .buf
            .line(t.s.ed.cur.line)
            .starts_with("Unmerged into origin/main"),
        "j pu must jump to Unmerged into origin/main, got: {}",
        t.s.ed.buf.line(t.s.ed.cur.line)
    );
    t.keys(":Magit magit-status-jump<Enter>fu");
    assert!(
        t.s.ed
            .buf
            .line(t.s.ed.cur.line)
            .starts_with("Unpulled from origin/main"),
        "j fu must jump to Unpulled from origin/main, got: {}",
        t.s.ed.buf.line(t.s.ed.cur.line)
    );
    // Jumping to an absent section reports "wasn't found".
    t.keys(":Magit magit-status-jump<Enter>z");
    assert!(t.msg().contains("wasn't found"), "{}", t.msg());
}

#[test]
fn magit_t03_status_here_quick_goto_position_and_initial_section() {
    let mut t = T::open(
        Some("f.txt"),
        Some("1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n"),
    );
    let repo = magit_committed_fixture(&mut t);
    fs::write(
        t.dir.path().join("f.txt"),
        "ONE\n2\n3\n4\n5\n6\n7\n8\n9\nTEN\n11\n12\n",
    )
    .unwrap();
    // Reload f.txt in buffer and move cursor to line 9 (0-based = "TEN").
    t.keys(":e!<Enter>");
    t.s.ed.set_cursor(9, 0);

    // 1. magit-status-goto-file-position = true jumps directly to "+TEN" in status!
    crate::magit::options::set_for_test(
        r#"
magit-status-goto-file-position = true
"#,
    );
    t.keys(":Magit magit-status<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.buf.line(t.s.ed.cur.line),
        "+TEN",
        "goto-file-position must expand f.txt and land on +TEN:\n{}",
        text(&t)
    );

    // 2. magit-status-quick: park status, create new untracked file, run magit-status-quick.
    // Because status is NOT displayed in any window, it must NOT refresh!
    let before_quick = text(&t);
    t.keys("q");
    fs::write(t.dir.path().join("brand_new.txt"), "hi\n").unwrap();
    t.keys(":Magit magit-status-quick<Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.ed
            .magit
            .as_ref()
            .is_some_and(|v| v.kind == crate::magit::Kind::Status)
    );
    assert_eq!(
        text(&t),
        before_quick,
        "magit-status-quick must show unshown status buffer WITHOUT refreshing"
    );
    // Calling magit-status-quick AGAIN while status IS visible refreshes it!
    t.keys(":Magit magit-status-quick<Enter>");
    magit_settle(&mut t);
    t.keys("gn<Tab>");
    assert!(
        text(&t).contains("brand_new.txt"),
        "magit-status-quick while visible must refresh:\n{}",
        text(&t)
    );

    // 3. magit-status-here with magit-status-goto-file-position = false and
    //    magit-save-repository-buffers = false: MUST silently save f.txt AND jump to line 0!
    t.keys("q");
    crate::magit::options::set_for_test(
        r#"
magit-status-goto-file-position = false
magit-save-repository-buffers = false
"#,
    );
    t.s.ed.set_cursor(0, 0);
    t.keys("ccFIRST<Esc>");
    assert!(t.s.ed.buf.modified);
    t.keys(":Magit magit-status-here<Enter>");
    magit_settle(&mut t);
    assert!(
        fs::read_to_string(t.dir.path().join("f.txt"))
            .unwrap()
            .starts_with("FIRST\n"),
        "magit-status-here must save repository buffers without prompting"
    );
    assert_eq!(
        t.s.ed.buf.line(t.s.ed.cur.line),
        "+FIRST",
        "magit-status-here must jump to edited line:\n{}",
        text(&t)
    );

    // 4. magit-status-initial-section + magit-section-initial-visibility-alist on a fresh repo.
    let mut t2 = T::open(Some("f.txt"), Some("base\n"));
    let repo2 = magit_committed_fixture(&mut t2);
    fs::write(t2.dir.path().join("f.txt"), "dirty\n").unwrap();
    repo2.read(&["stash", "push", "-m", "s1"]).unwrap();
    fs::write(t2.dir.path().join("f.txt"), "dirty2\n").unwrap();
    crate::magit::options::set_for_test(
        r#"
magit-status-initial-section = ["stashes", "unstaged"]
[magit-section-initial-visibility-alist]
magit-status-initial-section = "show"
"#,
    );
    t2.keys(":Magit magit<Enter>");
    magit_settle(&mut t2);
    assert!(
        t2.s.ed.buf.line(t2.s.ed.cur.line).starts_with("Stashes"),
        "initial-section must land on Stashes: {}",
        t2.s.ed.buf.line(t2.s.ed.cur.line)
    );
    assert!(
        text(&t2).contains("stash@{0}"),
        "magit-status-initial-section = show must reveal Stashes:\n{}",
        text(&t2)
    );
    let _ = repo;
}

#[test]
fn magit_t03_status_untracked_margin_buffer_args_parent_and_init() {
    let mut t = T::open(Some("f.txt"), Some("1\n2\n3\n4\n5\n6\n7\n8\n"));
    let repo = magit_committed_fixture(&mut t);
    fs::create_dir_all(t.dir.path().join("sub")).unwrap();
    fs::write(t.dir.path().join("sub/deep.txt"), "deep\n").unwrap();
    fs::write(t.dir.path().join("f.txt"), "1\n2\n3\n4\nFIVE\n6\n7\n8\n").unwrap();

    // 1. magit-status-show-untracked-files = "all" lists sub/deep.txt individually,
    //    and magit-status-margin = [true, ...] populates stamps on initial open!
    crate::magit::options::set_for_test(
        r#"
magit-status-show-untracked-files = "all"
magit-status-margin = [true, "age", "magit-log-margin-width", true, 18]
"#,
    );
    t.keys(" ms");
    magit_settle(&mut t);
    t.keys("gn<Tab>");
    assert!(
        text(&t).contains("sub/deep.txt"),
        "show-untracked-files = all must list sub/deep.txt:\n{}",
        text(&t)
    );
    let has_margin_and_stamps =
        t.s.ed
            .magit
            .as_ref()
            .is_some_and(|v| v.margin.as_ref().is_some_and(|m| m.shown) && !v.stamps.is_empty());
    assert!(
        has_margin_and_stamps,
        "magit-status-margin must load stamps on initial status open"
    );

    // 2. magit-status-show-untracked-files = false hides untracked files completely.
    crate::magit::options::set_for_test(
        r#"
magit-status-show-untracked-files = false
"#,
    );
    t.keys("gr");
    magit_settle(&mut t);
    assert!(
        !text(&t).contains("Untracked files"),
        "show-untracked-files = false must omit Untracked files:\n{}",
        text(&t)
    );

    // 3. Repo-local git config `status.showUntrackedFiles = no` respected when option is unset.
    crate::magit::options::set_for_test("");
    repo.read(&["config", "--local", "status.showUntrackedFiles", "no"])
        .unwrap();
    t.keys("gr");
    magit_settle(&mut t);
    assert!(
        !text(&t).contains("Untracked files"),
        "local status.showUntrackedFiles=no must omit Untracked files"
    );
    repo.read(&["config", "--local", "--unset", "status.showUntrackedFiles"])
        .unwrap();

    // 4. magit-status-use-buffer-arguments: set -U0 in status via D, park status,
    //    verify "always" preserves -U0 and "never" resets it!
    t.keys("D-U0<Enter>g");
    magit_settle(&mut t);
    assert!(
        t.s.ed
            .magit
            .as_ref()
            .is_some_and(|v| v.status_diff_args.iter().any(|a| a == "-U0")),
        "D in status must store -U0: {:?}",
        t.s.ed.magit.as_ref().map(|v| &v.status_diff_args)
    );
    t.keys("q");
    crate::magit::options::set_for_test(
        r#"
magit-status-use-buffer-arguments = "always"
"#,
    );
    t.keys(" ms");
    magit_settle(&mut t);
    assert!(
        t.s.ed
            .magit
            .as_ref()
            .is_some_and(|v| v.status_diff_args.iter().any(|a| a == "-U0")),
        "always must keep status_diff_args across reopen"
    );
    t.keys("q");
    crate::magit::options::set_for_test(
        r#"
magit-status-use-buffer-arguments = "never"
"#,
    );
    t.keys(" ms");
    magit_settle(&mut t);
    assert!(
        t.s.ed
            .magit
            .as_ref()
            .is_some_and(|v| !v.status_diff_args.iter().any(|a| a == "-U0")),
        "never must reset status_diff_args to default"
    );

    // 5. magit-parent-status: error when no parent repo, works for nested repo AND real submodule!
    t.keys(":Magit magit-parent-status<Enter>");
    magit_settle(&mut t);
    assert!(
        t.msg().contains("No parent repository"),
        "top-level repo must report No parent repository, got: {}",
        t.msg()
    );
    // Nested repository inside t.dir (`nested/`).
    let nested = t.dir.path().join("nested");
    fs::create_dir_all(&nested).unwrap();
    assert!(
        std::process::Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .arg(&nested)
            .status()
            .unwrap()
            .success()
    );
    fs::write(nested.join("in.txt"), "inside\n").unwrap();
    t.keys(&format!(":e {}<Enter> ms", nested.join("in.txt").display()));
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.magit.as_ref().unwrap().repo.root,
        nested.canonicalize().unwrap()
    );
    t.keys(":Magit magit-parent-status<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.magit.as_ref().unwrap().repo.root,
        repo.root,
        "magit-parent-status from nested repo must open outer repo status"
    );

    // Real submodule superproject test.
    let sub_src = tempfile::tempdir().unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "Sub"][..],
        &["config", "user.email", "sub@example.com"][..],
    ] {
        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(sub_src.path())
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
    fs::write(sub_src.path().join("s.txt"), "sub\n").unwrap();
    for args in [&["add", "s.txt"][..], &["commit", "-qm", "sub init"][..]] {
        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(sub_src.path())
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
    let sub_url = sub_src.path().display().to_string();
    repo.read(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        &sub_url,
        "submod",
    ])
    .unwrap();
    t.keys(&format!(
        ":e {}<Enter> ms",
        t.dir.path().join("submod/s.txt").display()
    ));
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.magit.as_ref().unwrap().repo.root,
        t.dir.path().join("submod").canonicalize().unwrap()
    );
    t.keys(":Magit magit-parent-status<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.magit.as_ref().unwrap().repo.root,
        repo.root,
        "magit-parent-status from submodule must open superproject status"
    );

    // 6. magit-init: directory Tab completion + reinitialize abort ('n').
    fs::create_dir_all(t.dir.path().join("init_target")).unwrap();
    t.keys(" miinit_t<Tab>");
    assert_eq!(
        t.cmdline_text(),
        "init_target/",
        "Tab must complete directory name in magit-init prompt"
    );
    t.keys("<Enter>");
    magit_settle(&mut t);
    // Inside existing repo -> asks confirmation; answer 'n' to abort.
    assert!(
        t.s.ed.magit_prompt.is_some(),
        "nested init must ask confirmation"
    );
    t.keys("n<Enter>");
    assert_eq!(t.msg(), "Abort");
    assert!(!t.dir.path().join("init_target/.git").exists());
}

#[test]
fn magit_t03_review_regressions() {
    let mut t = T::open(
        Some("f.txt"),
        Some("1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n"),
    );
    let repo = magit_committed_fixture(&mut t);
    fs::write(
        t.dir.path().join(".gitignore"),
        "ignored.tmp\nfrecency\nrecent\nswap/\n",
    )
    .unwrap();
    repo.stage_file(Path::new(".gitignore")).unwrap();
    repo.read(&["commit", "-qm", "special alpha commit"])
        .unwrap();
    fs::write(t.dir.path().join("b.txt"), "beta\n").unwrap();
    repo.stage_file(Path::new("b.txt")).unwrap();
    repo.read(&["commit", "-qm", "beta commit"]).unwrap();

    // 1. L (magit-log-refresh) inside Status filters Recent commits via --grep= and succeeds.
    t.keys(" ms");
    magit_settle(&mut t);
    t.keys("L-Fspecial alpha<Enter>g");
    magit_settle(&mut t);
    let rc_row = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i).starts_with("Recent commits"))
        .expect("Recent commits");
    t.s.ed.set_cursor(rc_row, 0);
    t.keys("<Tab>");
    let log_filtered = text(&t);
    let recent_body = log_filtered
        .split_once("Recent commits")
        .map(|(_, b)| b)
        .unwrap_or("");
    assert!(
        recent_body.contains("special alpha commit") && !recent_body.contains("beta commit"),
        "L --grep= in status must filter Recent commits:\n{log_filtered}"
    );
    // Clear log filter.
    t.keys("L-Fg");
    magit_settle(&mut t);

    // 2. Non-default status_diff_args (-U0) + hunk staging in Status must succeed!
    fs::write(
        t.dir.path().join("f.txt"),
        "ONE\n2\n3\n4\n5\n6\n7\n8\n9\nTEN\n11\n12\n",
    )
    .unwrap();
    t.keys("D-U0<Enter>g");
    magit_settle(&mut t);
    let f_row = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i).starts_with("modified   f.txt"))
        .expect("f.txt unstaged");
    t.s.ed.set_cursor(f_row, 0);
    t.keys("<Tab>");
    magit_settle(&mut t);
    let h1_row = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i) == "+ONE")
        .expect("+ONE row");
    t.s.ed.set_cursor(h1_row, 0);
    t.keys("s");
    magit_settle(&mut t);
    let after_stage = text(&t);
    assert!(
        after_stage.contains("Staged changes (1)") && after_stage.contains("Unstaged changes (1)"),
        "staging hunk with -U0 in status must succeed (msg: {}):\n{after_stage}",
        t.msg()
    );
    // Reset -U0 back to default and unstage f.txt for goto tests.
    t.keys("D-Ug");
    magit_settle(&mut t);

    // 3. goto_file_position:
    //    (a) Staged '+' on line 0 beats Unstaged context/no-match;
    //    (b) With hunk 0 folded, cursor on line 9 (+TEN) still lands on +TEN without overshoot;
    //    (c) Cursor past last hunk (line 11) lands on the last hunk's @@ header!
    t.keys("q");
    t.keys(":e!<Enter>");
    t.s.ed.set_cursor(0, 0);
    t.keys(":Magit magit-status-here<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.buf.line(t.s.ed.cur.line),
        "+ONE",
        "staged +ONE must match line 0:\n{}",
        text(&t)
    );
    // Make both hunks unstaged, fold hunk 0, then jump to line 9 (+TEN) from file buffer.
    repo.read(&["reset", "-q", "HEAD", "--", "f.txt"]).unwrap();
    t.keys("gr");
    magit_settle(&mut t);
    let f_u = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i).starts_with("modified   f.txt"))
        .expect("f.txt");
    t.s.ed.set_cursor(f_u, 0);
    t.keys(":Magit magit-section-show<Enter>");
    magit_settle(&mut t);
    // Fold hunk 0 (@@ -1,4 +1,4 @@).
    let h0 = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i).starts_with("@@ -1,"))
        .expect("hunk 0");
    t.s.ed.set_cursor(h0, 0);
    t.keys("<Tab>");
    // Return to f.txt, put cursor on line 9 (TEN) -> magit-status-here lands on +TEN!
    t.keys("q");
    t.s.ed.set_cursor(9, 0);
    t.keys(":Magit magit-status-here<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.buf.line(t.s.ed.cur.line),
        "+TEN",
        "goto_file_position with earlier hunk folded must land on +TEN:\n{}",
        text(&t)
    );
    // Put cursor past last hunk (line 11 -> "12" is in context of hunk 1, let's test line 11 or add more lines).
    fs::write(
        t.dir.path().join("f.txt"),
        "ONE\n2\n3\n4\n5\n6\n7\n8\n9\nTEN\n11\n12\n13\n14\n15\n16\n",
    )
    .unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "more lines"]).unwrap();
    fs::write(
        t.dir.path().join("f.txt"),
        "CHANGED\n2\n3\n4\n5\n6\n7\n8\n9\nTEN\n11\n12\n13\n14\n15\n16\n",
    )
    .unwrap();
    t.keys("q:e!<Enter>");
    t.s.ed.set_cursor(15, 0); // line 15 is strictly past hunk 0 (lines 0..4)
    t.keys(":Magit magit-status-here<Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.ed.buf.line(t.s.ed.cur.line).starts_with("@@ -1,"),
        "cursor past last hunk must land on last hunk @@ header, got: {}",
        t.s.ed.buf.line(t.s.ed.cur.line)
    );

    // 4. diff.ignoreSubmodules triggers Filter! header even with default status diff args.
    repo.read(&["config", "--local", "diff.ignoreSubmodules", "dirty"])
        .unwrap();
    t.keys("gr");
    magit_settle(&mut t);
    assert!(
        text(&t).contains("Filter!   diff.ignoreSubmodules=dirty"),
        "diff.ignoreSubmodules must show Filter! header:\n{}",
        text(&t)
    );
    repo.read(&["config", "--local", "--unset", "diff.ignoreSubmodules"])
        .unwrap();

    // 5. Repo-local status.showUntrackedFiles=no overrides global magit-status-show-untracked-files="all".
    fs::write(t.dir.path().join("untr.txt"), "u\n").unwrap();
    crate::magit::options::set_for_test("magit-status-show-untracked-files = \"all\"\n");
    repo.read(&["config", "--local", "status.showUntrackedFiles", "no"])
        .unwrap();
    t.keys("gr");
    magit_settle(&mut t);
    assert!(
        !text(&t).contains("Untracked files"),
        "local status.showUntrackedFiles=no must override global option:\n{}",
        text(&t)
    );
    repo.read(&["config", "--local", "--unset", "status.showUntrackedFiles"])
        .unwrap();

    // 6. Optional file sections: <Tab> on Tracked file does not toggle Unstaged, x on Tracked
    //    refuses cleanly, x on Ignored deletes the ignored file; standalone Recent commits uses
    //    Section::Recent and starts collapsed without colliding with UnpushedUpstream.
    fs::write(t.dir.path().join("ignored.tmp"), "junk\n").unwrap();
    let bare = setup_remote(&t, &repo);
    let _ = bare;
    fs::write(t.dir.path().join("extra.txt"), "e\n").unwrap();
    repo.stage_file(Path::new("extra.txt")).unwrap();
    repo.read(&["commit", "-qm", "unpushed one"]).unwrap();
    crate::magit::options::set_for_test(
        r#"
magit-status-sections-hook = [
  "magit-insert-status-headers",
  "magit-insert-tracked-files",
  "magit-insert-ignored-files",
  "magit-insert-unstaged-changes",
  "magit-insert-unpushed-to-upstream",
  "magit-insert-recent-commits",
]
"#,
    );
    t.keys("q ms");
    magit_settle(&mut t);
    // Trigger <Tab> and x on Tracked files -> f.txt.
    t.keys(":Magit magit-jump-to-tracked<Enter><Tab>");
    let tracked_f = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i) == "f.txt")
        .expect("f.txt in Tracked files");
    t.s.ed.set_cursor(tracked_f, 0);
    t.keys("<Tab>");
    assert!(
        t.msg().contains("select a tracked file or section"),
        "Tab on Tracked file should not expand diff: {}",
        t.msg()
    );
    t.keys("x");
    assert!(
        t.msg().contains("Cannot discard"),
        "x on Tracked file must refuse cleanly: {}",
        t.msg()
    );
    // x on Ignored files -> deletes ignored.tmp after y confirmation!
    t.keys(":Magit magit-jump-to-ignored<Enter><Tab>");
    let ign_row = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i) == "ignored.tmp")
        .expect("ignored.tmp");
    t.s.ed.set_cursor(ign_row, 0);
    t.keys("x");
    magit_settle(&mut t);
    t.keys("y<Enter>");
    magit_settle(&mut t);
    assert!(
        !t.dir.path().join("ignored.tmp").exists(),
        "x on Ignored file must delete it"
    );
    // Standalone Recent commits starts collapsed and toggling it keeps Unmerged open!
    let body_r = text(&t);
    assert!(
        body_r.contains("Unmerged into origin/main (1)") && body_r.contains("Recent commits…"),
        "standalone Recent commits must start collapsed independently:\n{body_r}"
    );
    let rec_row = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i).starts_with("Recent commits"))
        .expect("Recent commits");
    t.s.ed.set_cursor(rec_row, 0);
    t.keys("<Tab>");
    let body_r2 = text(&t);
    assert!(
        !body_r2.contains("Recent commits…") && body_r2.contains("Unmerged into origin/main (1)\n"),
        "toggling Recent commits must not fold Unmerged:\n{body_r2}"
    );

    // 7. magit-init on a fresh directory opens an initialized status buffer with
    //    "In the beginning there was darkness"!
    crate::magit::options::set_for_test("");
    let fresh_dir = tempfile::tempdir().unwrap();
    t.keys(&format!(" mi{}<Enter>", fresh_dir.path().display()));
    magit_settle(&mut t);
    assert!(
        text(&t).contains("In the beginning there was darkness"),
        "magit-init must open full new_status buffer:\n{}",
        text(&t)
    );

    // 8. magit-status-initial-section: [1] jumps over headers to 1st section; false stays on line 0.
    let mut t3 = T::open(Some("f.txt"), Some("base\n"));
    let _repo3 = magit_committed_fixture(&mut t3);
    fs::write(t3.dir.path().join("f.txt"), "mod\n").unwrap();
    crate::magit::options::set_for_test("magit-status-initial-section = [1]\n");
    t3.keys(" ms");
    magit_settle(&mut t3);
    assert!(
        t3.s.ed.cur.line > 0,
        "initial-section = [1] must jump over headers (line {}): {}",
        t3.s.ed.cur.line,
        t3.s.ed.buf.line(t3.s.ed.cur.line)
    );
    let mut t4 = T::open(Some("f.txt"), Some("base\n"));
    let _repo4 = magit_committed_fixture(&mut t4);
    fs::write(t4.dir.path().join("f.txt"), "mod\n").unwrap();
    crate::magit::options::set_for_test("magit-status-initial-section = false\n");
    t4.keys(" ms");
    magit_settle(&mut t4);
    assert_eq!(
        t4.s.ed.cur.line, 0,
        "initial-section = false must stay on line 0"
    );
}
