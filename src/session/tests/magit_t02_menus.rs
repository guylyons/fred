//! Magit acceptance scenarios, roadmap track 2 (docs/magit-roadmap.md).
#![allow(unused_imports)]
use super::*;

#[test]
fn magit_t02_transient_per_suffix_levels_help_and_history() {
    let mut t = T::open(Some("f.txt"), Some("one\n"));
    let repo = magit_committed_fixture(&mut t);

    // Per-suffix level via C-x l: P in stash menu 'z' starts at level 5 (hidden at default 4).
    t.keys(" mz");
    assert_eq!(t.s.ed.magit_menu, Some('z'));
    assert!(
        !crate::magit::shown_entries(&t.s.ed, 'z')
            .iter()
            .any(|e| e.0 == "P")
    );
    // C-h then P describes even a higher-level suffix without leaving the menu.
    t.keys("<C-h>P");
    assert_eq!(t.s.ed.magit_menu, Some('z'));
    assert!(
        t.msg().contains("magit-stash-push") && t.msg().contains("level 5"),
        "{}",
        t.msg()
    );
    // C-h then Esc cancels help mode while staying in the menu.
    t.keys("<C-h><Esc>");
    assert_eq!(t.s.ed.magit_menu, Some('z'));
    // Lower P's own level from 5 to 4 via C-x l -> "P" -> "4": now P shows at default menu level 4!
    t.keys("<C-x>lP<Enter>4<Enter>");
    assert_eq!(t.s.ed.magit_menu, Some('z'));
    assert!(
        crate::magit::shown_entries(&t.s.ed, 'z')
            .iter()
            .any(|e| e.0 == "P")
    );
    // Disable a suffix by setting its level to 0 ("w 0" one-shot syntax).
    t.keys("<C-x>lw 0<Enter>");
    assert_eq!(t.s.ed.magit_menu, Some('z'));
    assert!(
        !crate::magit::shown_entries(&t.s.ed, 'z')
            .iter()
            .any(|e| e.0 == "w")
    );
    t.keys("<Esc>");

    // Transient history: execute a log with -n10, then reopen 'l' and step back with C-x p / M-p.
    fs::write(t.dir.path().join("f.txt"), "two\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "second"]).unwrap();
    t.keys(" ml-n-n10<Enter>l");
    magit_settle(&mut t);
    t.keys("q");
    // Reopen log menu: fresh invocation has default -n256; C-x p recalls -n10; C-x n restores.
    t.keys(" ml");
    assert!(
        crate::magit::menu_arguments(&t.s.ed, 'l')
            .iter()
            .any(|a| a == "-n256")
    );
    t.keys("<C-x>p");
    assert!(
        crate::magit::menu_arguments(&t.s.ed, 'l')
            .iter()
            .any(|a| a == "-n10"),
        "{:?}",
        crate::magit::menu_arguments(&t.s.ed, 'l')
    );
    t.keys("<C-x>n");
    assert!(
        crate::magit::menu_arguments(&t.s.ed, 'l')
            .iter()
            .any(|a| a == "-n256")
    );
    // M-p / M-n also cycle menu history.
    t.keys("<M-p>");
    assert!(
        crate::magit::menu_arguments(&t.s.ed, 'l')
            .iter()
            .any(|a| a == "-n10")
    );
    t.keys("<M-n><Esc>");
}

#[test]
fn magit_t02_hunk_folding_three_state_cycles_and_section_levels() {
    let mut t = T::open(
        Some("f.txt"),
        Some("1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n"),
    );
    let repo = magit_committed_fixture(&mut t);
    fs::write(
        t.dir.path().join("f.txt"),
        "ONE\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\nTWELVE\n",
    )
    .unwrap();
    t.keys(" ms");
    magit_settle(&mut t);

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
    let text = |t: &T| String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();

    // Expand file, then fold ONLY the first hunk with TAB; second hunk stays visible.
    let f_row = find_line(&t, "modified   f.txt");
    t.s.ed.set_cursor(f_row, 0);
    t.keys("<Tab>");
    magit_settle(&mut t);
    assert!(text(&t).contains("+ONE") && text(&t).contains("+TWELVE"));
    let first_hunk = find_line(&t, "@@ -1,");
    t.s.ed.set_cursor(first_hunk, 0);
    t.keys("<Tab>");
    assert!(
        !text(&t).contains("+ONE") && text(&t).contains("+TWELVE"),
        "only first hunk should fold:\n{}",
        text(&t)
    );
    // TAB again expands the hunk back.
    t.keys("<Tab>");
    assert!(text(&t).contains("+ONE"));

    // 3-state magit-section-cycle on a file (via :Magit magit-section-cycle):
    // currently all open -> hides file -> expands file with hunks folded -> opens all hunks.
    let f_row = find_line(&t, "modified   f.txt");
    t.s.ed.set_cursor(f_row, 0);
    t.keys(":Magit magit-section-cycle<Enter>");
    magit_settle(&mut t);
    assert!(!text(&t).contains("@@ "), "cycle 3->1 should hide file");
    t.keys(":Magit magit-section-cycle<Enter>");
    magit_settle(&mut t);
    assert!(
        text(&t).contains("@@ ") && !text(&t).contains("+ONE"),
        "cycle 1->2 should show hunk headers only:\n{}",
        text(&t)
    );
    t.keys(":Magit magit-section-cycle<Enter>");
    magit_settle(&mut t);
    assert!(
        text(&t).contains("+ONE") && text(&t).contains("+TWELVE"),
        "cycle 2->3 should open all hunks"
    );

    // 3-state magit-section-cycle-global via S-Tab (<S-Tab> / BackTab):
    // Starts with Recent commits closed -> opens all sections (files collapsed) -> expands all -> collapses all.
    t.keys("<S-Tab>");
    magit_settle(&mut t);
    assert!(
        !text(&t).contains("Recent commits…") && !text(&t).contains("+ONE"),
        "S-Tab state 2 (headings/files only):\n{}",
        text(&t)
    );
    t.keys("<S-Tab>");
    magit_settle(&mut t);
    assert!(
        text(&t).contains("+ONE"),
        "S-Tab state 3 (all expanded):\n{}",
        text(&t)
    );
    t.keys("<S-Tab>");
    magit_settle(&mut t);
    assert!(
        text(&t).contains("Unstaged changes (1)…"),
        "S-Tab state 1 (all collapsed):\n{}",
        text(&t)
    );

    // Levels 2-all, 3, 3-all, show/hide/show-children/hide-children/toggle-children/show-headings.
    t.keys(":Magit magit-section-show-level-2-all<Enter>");
    magit_settle(&mut t);
    assert!(text(&t).contains("modified   f.txt…"));
    t.keys(":Magit magit-section-show-level-3-all<Enter>");
    magit_settle(&mut t);
    assert!(text(&t).contains("@@ ") && !text(&t).contains("+ONE"));
    let u_row = find_line(&t, "Unstaged changes (1)");
    t.s.ed.set_cursor(u_row, 0);
    t.keys(":Magit magit-section-hide<Enter>");
    assert!(text(&t).contains("Unstaged changes (1)…"));
    t.keys(":Magit magit-section-show<Enter>");
    assert!(!text(&t).contains("Unstaged changes (1)…"));
    t.keys(":Magit magit-section-show-children<Enter>");
    magit_settle(&mut t);
    assert!(text(&t).contains("+ONE"));
    t.keys(":Magit magit-section-hide-children<Enter>");
    assert!(!text(&t).contains("+ONE"));
    t.keys(":Magit magit-section-toggle-children<Enter>");
    magit_settle(&mut t);
    assert!(text(&t).contains("+ONE"));
    t.keys(":Magit magit-section-show-headings<Enter>");
    magit_settle(&mut t);
    assert!(text(&t).contains("@@ ") && !text(&t).contains("+ONE"));
    t.keys(":Magit magit-section-show-level-3<Enter>");
    magit_settle(&mut t);
    assert!(text(&t).contains("@@ ") && !text(&t).contains("+ONE"));

    // Hunk folding and 3-state S-Tab inside a diff buffer (Kind::Diff).
    t.keys(" mdu");
    magit_settle(&mut t);
    assert!(text(&t).contains("+ONE") && text(&t).contains("+TWELVE"));
    let diff_hunk = find_line(&t, "@@ -1,");
    t.s.ed.set_cursor(diff_hunk, 0);
    t.keys("<Tab>");
    assert!(!text(&t).contains("+ONE") && text(&t).contains("+TWELVE"));
    t.keys("<Tab>");
    assert!(text(&t).contains("+ONE"));
    // S-Tab in diff: all open -> all files folded -> files open / hunks folded -> all open.
    t.keys("<S-Tab>");
    assert!(text(&t).contains("modified   f.txt…"));
    t.keys("<S-Tab>");
    assert!(text(&t).contains("@@ ") && !text(&t).contains("+ONE"));
    t.keys("<S-Tab>");
    assert!(text(&t).contains("+ONE"));
    let _ = repo;
}

#[test]
fn magit_t02_bisect_log_item_expansion_and_text_mode_toggle() {
    let mut t = T::open(Some("f.txt"), Some("1\n"));
    let repo = magit_committed_fixture(&mut t);
    for i in 2..=4 {
        fs::write(t.dir.path().join("f.txt"), format!("{i}\n")).unwrap();
        repo.stage_file(Path::new("f.txt")).unwrap();
        repo.read(&["commit", "-qm", &format!("step {i}")]).unwrap();
    }
    repo.read(&["bisect", "start", "HEAD", "HEAD~3"]).unwrap();
    t.keys(" ms");
    magit_settle(&mut t);
    let body = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(body.contains("Bisect Log (1)"), "{body}");
    let bisect_row = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i).starts_with("git bisect start"))
        .expect("bisect item row");
    assert!(t.s.ed.buf.line(bisect_row).ends_with('…'));
    // Expanding the bisect log item reveals its # bad: / # good: commit lines.
    t.s.ed.set_cursor(bisect_row, 0);
    t.keys("<Tab>");
    let expanded = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(
        expanded.contains("# bad:") || expanded.contains("# good:"),
        "{expanded}"
    );
    assert!(!t.s.ed.buf.line(bisect_row).ends_with('…'));

    // Text-mode toggle (C-t and \): in text mode, 'q' does NOT bury the Magit buffer!
    t.keys("<C-t>");
    assert!(t.s.ed.magit.as_ref().is_some_and(|v| v.text_mode));
    t.keys("q");
    assert!(t.s.ed.magit.is_some(), "q must not bury in text mode");
    // Cancel pending Vim 'q' (macro register), then '\' restores Magit mode so 'q' buries.
    t.keys("<Esc>\\");
    assert!(t.s.ed.magit.as_ref().is_some_and(|v| !v.text_mode));
    t.keys("q");
    assert!(t.s.ed.magit.is_none());
}

#[test]
fn magit_t02_mode_commands_and_options() {
    let mut t = T::open(Some("f.txt"), Some("base\n"));
    let repo = magit_committed_fixture(&mut t);
    let pre_marker = t.dir.path().join("pre-hook-ran");
    let post_marker = t.dir.path().join("post-hook-ran");

    // Configure Track 2 options: hooks, verbose refresh, visibility indicators, line numbers,
    // prefix/direct buffer arguments, refresh-status-buffer, save-repository-buffers.
    crate::magit::options::set_for_test(&format!(
        r#"
magit-pre-refresh-hook = ["touch '{}'"]
magit-post-refresh-hook = ["touch '{}'"]
magit-refresh-verbose = true
magit-section-visibility-indicators = "..."
magit-section-disable-line-numbers = false
magit-prefix-use-buffer-arguments = "never"
magit-direct-use-buffer-arguments = "never"
magit-refresh-status-buffer = false
magit-save-repository-buffers = "dontask"
"#,
        pre_marker.display(),
        post_marker.display()
    ));

    // Edit f.txt unsaved, open status: magit-save-repository-buffers = "dontask" saves it!
    t.keys("iedited <Esc>");
    assert!(t.s.ed.buf.modified);
    t.keys(" ms");
    magit_settle(&mut t);
    assert_eq!(
        fs::read_to_string(t.dir.path().join("f.txt")).unwrap(),
        "edited base\n"
    );
    // Visibility indicator uses "..." instead of "…".
    let status = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(status.contains("Recent commits..."), "{status}");
    // magit-section-disable-line-numbers = false keeps line numbers on when Opt::Number is set.
    t.keys(":set number<Enter>");
    assert!(crate::ui::render::gutter_width(&t.s.ed) > 0);
    // magit-refresh-verbose + hooks on gr.
    t.keys("gr");
    magit_settle(&mut t);
    assert!(
        t.msg().contains("Refreshing buffer") && t.msg().contains("Git calls"),
        "expected verbose refresh timing, got: {}",
        t.msg()
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while (!pre_marker.exists() || !post_marker.exists()) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(pre_marker.exists(), "pre-refresh-hook did not run");
    assert!(post_marker.exists(), "post-refresh-hook did not run");

    // Describe section (full & briefly) on a real section heading.
    let unstaged_row = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i).starts_with("Unstaged changes"))
        .expect("Unstaged changes row");
    t.s.ed.set_cursor(unstaged_row, 0);
    t.keys(":Magit magit-describe-section<Enter>");
    assert!(
        t.msg().to_ascii_lowercase().contains("unstaged")
            || t.msg().to_ascii_lowercase().contains("section"),
        "{}",
        t.msg()
    );
    t.keys(":Magit magit-describe-section-briefly<Enter>");
    assert!(
        t.msg().to_ascii_lowercase().contains("unstaged")
            || t.msg().to_ascii_lowercase().contains("section"),
        "{}",
        t.msg()
    );
    t.s.ed.set_cursor(0, 0);

    // Thing commands & info.
    t.keys(":Magit magit-edit-thing<Enter>");
    assert!(t.msg().contains("no thing at point"), "{}", t.msg());
    t.keys(":Magit magit-browse-thing<Enter>");
    assert!(t.msg().contains("no thing at point"), "{}", t.msg());
    t.keys(":Magit magit-copy-thing<Enter>");
    assert!(t.msg().contains("no thing at point"), "{}", t.msg());
    t.keys(":Magit magit-info<Enter>");
    assert!(t.msg().contains("magit.vc/manual"), "{}", t.msg());

    // Profiling, verbose toggle, zap caches, save-repository-buffers.
    t.keys(":Magit magit-profile-refresh-buffer<Enter>");
    magit_settle(&mut t);
    assert!(
        t.msg().contains("s, ") && t.msg().contains("Git calls"),
        "expected profile timing, got: {}",
        t.msg()
    );
    t.keys(":Magit magit-toggle-profiling<Enter>");
    assert!(
        t.msg().to_ascii_lowercase().contains("profiling"),
        "{}",
        t.msg()
    );
    t.keys(":Magit magit-toggle-profiling<Enter>");
    t.keys(":Magit magit-toggle-verbose-refresh<Enter>");
    assert!(
        t.msg().to_ascii_lowercase().contains("verbose"),
        "{}",
        t.msg()
    );
    t.keys(":Magit magit-zap-caches<Enter>");
    magit_settle(&mut t);
    t.keys(":Magit magit-save-repository-buffers<Enter>");
    assert!(
        t.msg().contains("Saved") || t.msg().contains("No modified"),
        "{}",
        t.msg()
    );

    // Buffer lock (magit-toggle-buffer-lock): locked diff buffer is NOT reused.
    t.keys(" mdu");
    magit_settle(&mut t);
    let bufs_before = t.s.bufs.len();
    t.keys(":Magit magit-toggle-buffer-lock<Enter>");
    assert!(t.s.ed.magit.as_ref().is_some_and(|v| v.locked));
    // Lower context to -U0 (settling between each '=' so all three apply in place).
    for _ in 0..3 {
        t.keys("=");
        magit_settle(&mut t);
    }
    assert!(
        matches!(
            t.s.ed.magit.as_ref().map(|v| &v.kind),
            Some(crate::magit::Kind::Diff(_, args)) if args.iter().any(|a| a == "-U0")
        ),
        "diff buffer must reach -U0"
    );
    assert_eq!(
        t.s.bufs.len(),
        bufs_before,
        "locked diff refreshes in place"
    );
    // magit-prefix-use-buffer-arguments = "never" does not seed -U0 from this diff buffer.
    t.keys(" mds");
    magit_settle(&mut t);
    assert_eq!(
        t.s.bufs.len(),
        bufs_before + 1,
        "locked diff buffer must not be reused"
    );
    assert!(
        !crate::magit::menu_arguments(&t.s.ed, 'd')
            .iter()
            .any(|a| a == "-U0")
    );
    let _ = repo;
}

#[test]
fn magit_t02_section_navigation_refresh_status_and_buffer_args() {
    let mut t = T::open(Some("f.txt"), Some("a\nb\nc\nd\ne\n"));
    let repo = magit_committed_fixture(&mut t);
    fs::write(t.dir.path().join("f.txt"), "a\nB\nc\nd\ne\n").unwrap();
    fs::write(t.dir.path().join("u.txt"), "untracked\n").unwrap();

    // Open status and test section navigation keys: C-j/C-k, gj/gk, gh, [[/]].
    t.keys(" ms");
    magit_settle(&mut t);
    let start_line = t.s.ed.cur.line;
    t.keys("<C-j><C-j>");
    assert!(t.s.ed.cur.line > start_line, "C-j moves to next section");
    let after_cj = t.s.ed.cur.line;
    t.keys("<C-k>");
    assert!(t.s.ed.cur.line < after_cj, "C-k moves to previous section");
    t.keys("gj");
    let after_gj = t.s.ed.cur.line;
    t.keys("gk");
    assert!(t.s.ed.cur.line <= after_gj);
    // Navigate into an unstaged file and jump up to its parent section with gh.
    let file_row = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i).contains("modified   f.txt"))
        .expect("f.txt unstaged row");
    t.s.ed.set_cursor(file_row, 0);
    t.keys("gh");
    assert!(
        t.s.ed
            .buf
            .line(t.s.ed.cur.line)
            .starts_with("Unstaged changes"),
        "gh moves up to parent section: {}",
        t.s.ed.buf.line(t.s.ed.cur.line)
    );
    let unstaged_heading = t.s.ed.cur.line;
    t.keys("]]");
    assert!(
        t.s.ed.cur.line > unstaged_heading,
        "]] moves to next sibling"
    );
    t.keys("[[");
    assert_eq!(t.s.ed.cur.line, unstaged_heading, "[[ returns to sibling");

    // C-h C-h shows menu help, C-x p on empty history reports no history, C-x l rejects invalid input.
    t.keys("d<C-h><C-h>");
    assert_eq!(t.s.ed.magit_menu, Some('d'));
    assert!(t.msg().contains("Diff:"), "{}", t.msg());
    t.keys("<C-x>p");
    assert!(t.msg().contains("No transient history"), "{}", t.msg());
    t.keys("<C-x>l9<Enter>");
    assert!(
        t.msg().contains("1-7") || t.msg().contains("level"),
        "{}",
        t.msg()
    );
    t.keys("<Esc>");

    // Open a diff buffer, lower context to -U0, then return to status (diff buffer is parked).
    t.keys("du");
    magit_settle(&mut t);
    t.keys("=");
    magit_settle(&mut t);
    t.keys("=");
    magit_settle(&mut t);
    t.keys("=");
    magit_settle(&mut t);
    t.keys("q");
    assert!(
        t.s.ed
            .magit
            .as_ref()
            .is_some_and(|v| v.kind == crate::magit::Kind::Status)
    );

    // magit-prefix-use-buffer-arguments = "always" seeds -U0 from the parked diff buffer!
    crate::magit::options::set_for_test(
        r#"
magit-prefix-use-buffer-arguments = "always"
magit-direct-use-buffer-arguments = "always"
magit-refresh-status-buffer = false
"#,
    );
    t.keys("d");
    assert!(
        crate::magit::menu_arguments(&t.s.ed, 'd')
            .iter()
            .any(|a| a == "-U0"),
        "{:?}",
        crate::magit::menu_arguments(&t.s.ed, 'd')
    );
    t.keys("<Esc>");

    // Create a stash, visit it directly via <Enter>: magit-direct-use-buffer-arguments = "always"
    // inherits -U0 from the parked diff buffer.
    repo.read(&["stash", "push", "-m", "s1"]).unwrap();
    t.keys("gr");
    magit_settle(&mut t);
    t.keys("gz<Tab>");
    let stash_row = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i).contains("stash@{0}"))
        .expect("stash row");
    t.s.ed.set_cursor(stash_row, 0);
    t.keys("<Enter>");
    magit_settle(&mut t);
    let stash_args = match t.s.ed.magit.as_ref().map(|v| &v.kind) {
        Some(crate::magit::Kind::StashPatch(_, args)) => args.clone(),
        other => panic!("expected StashPatch, got {other:?}"),
    };
    assert!(stash_args.iter().any(|a| a == "-U0"), "{stash_args:?}");

    // With magit-refresh-status-buffer = false, mutating from outside status (creating a branch
    // from stash view) must NOT mark the parked Status buffer dirty!
    t.keys("bntopic<Enter><Enter>");
    magit_settle(&mut t);
    let status_dirty = t.s.bufs.iter().any(|slot| {
        slot.as_ref().is_some_and(|p| {
            p.ed.magit
                .as_ref()
                .is_some_and(|v| v.kind == crate::magit::Kind::Status && v.dirty)
        })
    });
    assert!(
        !status_dirty,
        "parked status buffer must not be marked dirty when magit-refresh-status-buffer = false"
    );

    // magit-prefix-use-buffer-arguments = "current" does NOT seed from a parked diff buffer.
    t.keys("q");
    crate::magit::options::set_for_test(
        r#"
magit-prefix-use-buffer-arguments = "current"
"#,
    );
    t.keys("d");
    assert!(
        !crate::magit::menu_arguments(&t.s.ed, 'd')
            .iter()
            .any(|a| a == "-U0"),
        "{:?}",
        crate::magit::menu_arguments(&t.s.ed, 'd')
    );
    t.keys("<Esc>");
}

#[test]
fn magit_t02_review_regressions() {
    let mut t = T::open(Some("f.txt"), Some("1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n"));
    let repo = magit_committed_fixture(&mut t);
    fs::write(t.dir.path().join(".gitignore"), "frecency\nrecent\nswap/\n").unwrap();
    fs::write(t.dir.path().join("b.txt"), "x\ny\nz\n").unwrap();
    repo.stage_file(Path::new(".gitignore")).unwrap();
    repo.stage_file(Path::new("b.txt")).unwrap();
    repo.read(&["commit", "-qm", "add b"]).unwrap();
    fs::write(
        t.dir.path().join("f.txt"),
        "ONE\n2\n3\n4\n5\n6\n7\n8\n9\nTEN\n",
    )
    .unwrap();
    fs::write(t.dir.path().join("b.txt"), "X\ny\nz\n").unwrap();

    // 1. ReadOption & C-x l inside an open Log buffer must NOT wipe the typed value.
    t.keys(" mll");
    magit_settle(&mut t);
    t.keys("L-n-n5<Enter>");
    assert!(
        crate::magit::menu_arguments(&t.s.ed, 'l')
            .iter()
            .any(|a| a == "-n5"),
        "ReadOption in L must survive seed_magit_menu_args: {:?}",
        crate::magit::menu_arguments(&t.s.ed, 'l')
    );
    t.keys("<C-x>l5<Enter>");
    assert!(
        crate::magit::menu_arguments(&t.s.ed, 'l')
            .iter()
            .any(|a| a == "-n5"),
        "C-x l must preserve unsaved menu edits: {:?}",
        crate::magit::menu_arguments(&t.s.ed, 'l')
    );
    t.keys("<Esc>q");

    // 2. magit-diff-buffer-file-locked: two different files get distinct locked diff buffers,
    //    and "-- <file>" does NOT leak into the 'd' transient menu!
    t.keys(":Magit magit-diff-buffer-file<Enter>");
    magit_settle(&mut t);
    let bufs_after_a = t.s.bufs.len();
    t.keys("d");
    assert!(
        !crate::magit::menu_arguments(&t.s.ed, 'd')
            .iter()
            .any(|a| a.starts_with("-- ")),
        "file filter must not leak into d menu: {:?}",
        crate::magit::menu_arguments(&t.s.ed, 'd')
    );
    t.keys("<Esc>");
    t.keys(&format!(
        ":e {}<Enter>:Magit magit-diff-buffer-file<Enter>",
        t.dir.path().join("b.txt").display()
    ));
    magit_settle(&mut t);
    assert_eq!(
        t.s.bufs.len(),
        bufs_after_a + 2, // b.txt + its own locked diff buffer
        "b.txt must get its own locked diff buffer"
    );

    // 3. Diff buffer folding: C-Tab 3-state cycle on file, C-Tab on hunk body relocates to @@,
    //    and LevelHere(1) folds ONLY the file at point.
    t.keys(" mdu");
    magit_settle(&mut t);
    let a_row = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i).starts_with("modified   f.txt"))
        .expect("f.txt heading");
    t.s.ed.set_cursor(a_row, 0);
    // LevelHere(1) ('1') folds f.txt only, leaving b.txt's diff open!
    t.keys("1");
    let text1 = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(text1.contains("modified   f.txt…"), "{text1}");
    assert!(text1.contains("+X"), "b.txt must stay expanded: {text1}");
    // C-Tab on folded f.txt -> state 2 (file open, hunks folded).
    t.keys("<C-Tab>");
    let text2 = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(!text2.contains("modified   f.txt…"), "{text2}");
    assert!(text2.contains("@@ -1,4 +1,4 @@…"), "{text2}");
    assert!(!text2.contains("+ONE"), "{text2}");
    // C-Tab again -> state 3 (all hunks of a.txt open).
    t.keys("<C-Tab>");
    let text3 = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(text3.contains("+ONE"), "{text3}");
    // Put cursor on a hunk body line (+ONE) and press C-Tab -> folds only that hunk and
    // relocates cursor to its @@ header.
    let one_row = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i) == "+ONE")
        .expect("+ONE row");
    t.s.ed.set_cursor(one_row, 0);
    t.keys("<C-Tab>");
    assert!(
        t.s.ed.buf.line(t.s.ed.cur.line).starts_with("@@ "),
        "cursor must relocate to @@ header: {}",
        t.s.ed.buf.line(t.s.ed.cur.line)
    );
    let text4 = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(!text4.contains("+ONE"), "{text4}");
    assert!(text4.contains("+TEN"), "second hunk stays open: {text4}");

    // 4. Lower diff context to -U0, test magit-prefix-use-buffer-arguments = "selected"
    //    (visible in split window vs hidden), AND direct <Enter> on a commit.
    for _ in 0..3 {
        t.keys("=");
        magit_settle(&mut t);
    }
    crate::magit::options::set_for_test(
        r#"
magit-prefix-use-buffer-arguments = "selected"
magit-direct-use-buffer-arguments = "always"
"#,
    );
    // Open status in a split so the -U0 diff buffer is visible in another window.
    t.keys(":vsplit<Enter> ms");
    magit_settle(&mut t);
    t.keys("d");
    assert!(
        crate::magit::menu_arguments(&t.s.ed, 'd')
            .iter()
            .any(|a| a == "-U0"),
        "selected mode must seed from diff visible in split: {:?}",
        crate::magit::menu_arguments(&t.s.ed, 'd')
    );
    t.keys("<Esc>");
    // Close other window (:only) so the diff buffer is parked (not displayed in frame).
    t.keys(":only<Enter>d");
    assert!(
        !crate::magit::menu_arguments(&t.s.ed, 'd')
            .iter()
            .any(|a| a == "-U0"),
        "selected mode must NOT seed from a parked diff buffer: {:?}",
        crate::magit::menu_arguments(&t.s.ed, 'd')
    );
    t.keys("<Esc>");

    // Direct <Enter> on a commit inherits -U0 when magit-direct-use-buffer-arguments = "always".
    let recent_row = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i).starts_with("Recent commits"))
        .expect("Recent commits");
    t.s.ed.set_cursor(recent_row, 0);
    t.keys("<Tab>j<Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.ed
            .magit
            .as_ref()
            .is_some_and(|v| v.patch_args.iter().any(|a| a == "-U0")),
        "direct commit visit must inherit -U0: {:?}",
        t.s.ed.magit.as_ref().map(|v| &v.patch_args)
    );
    t.keys("q");

    // 5. Status: S-Tab with NO untracked/stashes (no phantom closed sections),
    //    magit-section-show-headings shows hunk headers folded, and Fold::Hide on a hunk body
    //    relocates cursor to its @@ header.
    let unstaged_row = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i).starts_with("Unstaged changes"))
        .expect("Unstaged changes");
    t.s.ed.set_cursor(unstaged_row, 0);
    t.keys(":Magit magit-section-show-headings<Enter>");
    magit_settle(&mut t);
    let headings = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(headings.contains("@@ -1,4 +1,4 @@…"), "{headings}");
    assert!(!headings.contains("+ONE"), "{headings}");
    // Expand all via S-Tab (Level 4), then S-Tab again MUST collapse all (Level 1),
    // not get stuck on phantom Untracked/Stashes closed entries!
    t.keys("<S-Tab>");
    magit_settle(&mut t);
    let open_all = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(open_all.contains("+ONE"), "{open_all}");
    // Put cursor on +ONE hunk body and run magit-section-hide -> cursor relocates to @@.
    let status_one = (0..t.s.ed.line_count())
        .find(|&i| t.s.ed.buf.line(i) == "+ONE")
        .expect("status +ONE");
    t.s.ed.set_cursor(status_one, 0);
    t.keys(":Magit magit-section-hide<Enter>");
    assert!(
        t.s.ed.buf.line(t.s.ed.cur.line).starts_with("@@ "),
        "Fold::Hide on hunk body must land on @@ header: {}",
        t.s.ed.buf.line(t.s.ed.cur.line)
    );
    // Open that hunk back up, then S-Tab collapses all visible sections (Level 1).
    t.keys("<Tab><S-Tab>");
    let collapsed = String::from_utf8_lossy(&t.s.ed.buf.to_bytes()).into_owned();
    assert!(
        collapsed.contains("Unstaged changes (2)…"),
        "S-Tab from fully open must collapse all: {collapsed}"
    );
}
