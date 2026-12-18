//! Magit acceptance scenarios, roadmap track 8 (docs/magit-roadmap.md).
#![allow(unused_imports)]
use super::*;
use std::process::Command;

struct T08OptionsGuard;
impl Drop for T08OptionsGuard {
    fn drop(&mut self) {
        crate::magit::options::set_for_test("");
    }
}

fn t08_git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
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

fn t08_setup(file: &str, body: &str) -> (T, crate::magit::repo::Repo) {
    let t = T::open(Some(file), Some(body));
    magit_repo(&t);
    let repo = crate::magit::repo::Repo::discover(t.dir.path()).unwrap();
    repo.read(&["config", "user.name", "Fred"]).unwrap();
    repo.read(&["config", "user.email", "fred@example.test"])
        .unwrap();
    repo.stage_file(Path::new(file)).unwrap();
    repo.read(&["commit", "-qm", "base commit"]).unwrap();
    (t, repo)
}

fn t08_ask(t: &mut T, cmd: &str, answers: &[&str]) {
    t.keys(cmd);
    magit_settle(t);
    for ans in answers {
        t.keys(&format!("{ans}<Enter>"));
        magit_settle(t);
    }
}

#[test]
fn magit_t08_log_variants_infixes_navigation_and_options() {
    let _opts = T08OptionsGuard;
    let (mut t, repo) = t08_setup("f.txt", "line1\n");
    let root_sha = t08_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();

    // Set up bare remote `origin` + pushRemote + diverged side branch + merge commit + tag!
    let bare = tempfile::tempdir().unwrap();
    t08_git(bare.path(), &["init", "--bare", "-q"]);
    t08_git(
        t.dir.path(),
        &["remote", "add", "origin", bare.path().to_str().unwrap()],
    );
    t08_git(t.dir.path(), &["push", "-q", "-u", "origin", "main"]);
    t08_git(
        t.dir.path(),
        &["config", "branch.main.pushRemote", "origin"],
    );

    // Side branch `feat/alpha` with 2 commits, merged into `main`, plus a tag `v1.0`.
    t08_git(t.dir.path(), &["checkout", "-qb", "feat/alpha"]);
    fs::write(t.dir.path().join("alpha.txt"), "alpha one\n").unwrap();
    repo.stage_file(Path::new("alpha.txt")).unwrap();
    repo.read(&["commit", "-qm", "alpha one"]).unwrap();
    let alpha1 = t08_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    fs::write(t.dir.path().join("alpha.txt"), "alpha two\n").unwrap();
    repo.stage_file(Path::new("alpha.txt")).unwrap();
    repo.read(&["commit", "-qm", "alpha two"]).unwrap();
    let alpha2 = t08_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();

    t08_git(t.dir.path(), &["checkout", "-q", "main"]);
    fs::write(t.dir.path().join("f.txt"), "line1\nmain two\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "main two"]).unwrap();
    t08_git(t.dir.path(), &["tag", "-a", "v1.0", "-m", "release v1.0"]);
    t08_git(
        t.dir.path(),
        &["merge", "--no-ff", "-qm", "merge feat/alpha", "feat/alpha"],
    );
    let merge_sha = t08_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    fs::write(t.dir.path().join("extra.txt"), "needle token\n").unwrap();
    repo.stage_file(Path::new("extra.txt")).unwrap();
    repo.read(&["commit", "-qm", "add extra needle"]).unwrap();
    let head_sha = t08_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();

    // 1. Menu `'l'` (`magit-log`): exercise ALL infixes & mutual exclusions!
    t.keys(" ml");
    assert_eq!(t.s.ed.magit_menu, Some('l'));
    // Invalid `=g` (`--graph-lane-limit=0`) rejected; valid `=g4` accepted.
    t.keys("=g0<Enter>");
    assert!(t.msg().contains("positive integer"), "msg={}", t.msg());
    t.keys("=g4<Enter>");
    assert!(
        crate::magit::menu_arguments(&t.s.ed, 'l').contains(&"--graph-lane-limit=4".to_owned())
    );
    // Toggle ALL remaining `'l'` infixes: -n, -A, =s, =u, -F, -i, -I, -G, -S, -L, --, =M/=m, =p, -D, -f, /s /d /a /f /m, -o, -r/-g, -c, -d, =S, -h, -p, -s!
    t.keys("-n-n10<Enter>-AFred<Enter>=s2020-01-01<Enter>=u2099-01-01<Enter>");
    t.keys("-Fneedle<Enter>-i-I-Gneedle<Enter>-Sneedle<Enter>-L1,1:f.txt<Enter>--f.txt<Enter>");
    // Mutual exclusions: =M vs =m, /s vs /d, -r vs -g!
    t.keys("=M");
    assert!(crate::magit::menu_arguments(&t.s.ed, 'l').contains(&"--merges".to_owned()));
    t.keys("=m");
    let l_args = crate::magit::menu_arguments(&t.s.ed, 'l');
    assert!(l_args.contains(&"--no-merges".to_owned()) && !l_args.contains(&"--merges".to_owned()));
    t.keys("/s/d");
    let l_args = crate::magit::menu_arguments(&t.s.ed, 'l');
    assert!(l_args.contains(&"--dense".to_owned()) && !l_args.contains(&"--sparse".to_owned()));
    t.keys("-r");
    let l_args = crate::magit::menu_arguments(&t.s.ed, 'l');
    assert!(l_args.contains(&"--reverse".to_owned()) && !l_args.contains(&"--graph".to_owned()));
    t.keys("-g=p-D-f/a/f/m-o-o-o-o-c-d=S-h-p-s");
    let l_args = crate::magit::menu_arguments(&t.s.ed, 'l');
    assert!(l_args.contains(&"--graph".to_owned()) && !l_args.contains(&"--reverse".to_owned()));
    assert!(l_args.contains(&"--first-parent".to_owned()));
    assert!(l_args.contains(&"--simplify-by-decoration".to_owned()));
    assert!(l_args.contains(&"--follow".to_owned()));
    assert!(l_args.contains(&"--ancestry-path".to_owned()));
    assert!(l_args.contains(&"--full-history".to_owned()));
    assert!(l_args.contains(&"--simplify-merges".to_owned()));
    assert!(l_args.contains(&"--color".to_owned()));
    assert!(l_args.contains(&"--show-signature".to_owned()));
    assert!(l_args.contains(&"++header".to_owned()));
    assert!(l_args.contains(&"--patch".to_owned()));
    assert!(l_args.contains(&"--stat".to_owned()));
    assert!(l_args.contains(&"-- f.txt".to_owned()));
    // `<Esc>` cancels and restores default arguments (`-n256 --graph --decorate`)!
    t.keys("<Esc>");
    assert_eq!(
        crate::magit::effective_menu_arguments(&t.s.ed, 'l'),
        vec![
            "--decorate".to_owned(),
            "--graph".to_owned(),
            "-n256".to_owned()
        ]
    );

    // 2. Log suffixes: current, head, related, other, local branches, all branches, all,
    //    reflog objects, matching branches, matching tags, merged!
    t.keys(":Magit magit-log-current<Enter>");
    magit_settle(&mut t);
    assert!(t.s.ed.buf.text().contains("add extra needle"));
    // `branches_at` on the HEAD row extracts local `"main"` accurately via `View::log_refs`!
    let (loc, _) = t.s.ed.magit.as_ref().unwrap().branches_at(0);
    assert_eq!(
        loc.as_deref(),
        Some("main"),
        "branches_at must extract main"
    );

    // Unlocked log buffer: `+`, `=`, `:Magit magit-log-half-commit-limit`, and `L g` reuse SAME buffer!
    let buf_count_before = t.s.bufs.len();
    t.keys("="); // toggle off limit
    magit_settle(&mut t);
    assert_eq!(
        t.s.bufs.len(),
        buf_count_before,
        "= must reuse unlocked log buffer"
    );
    t.keys("+"); // restore 256
    magit_settle(&mut t);
    t.keys(":Magit magit-log-half-commit-limit<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t.s.bufs.len(),
        buf_count_before,
        "half-limit must reuse unlocked log buffer"
    );
    if let Some(crate::magit::Kind::Log(_, args)) = t.s.ed.magit.as_ref().map(|v| &v.kind) {
        assert_eq!(crate::magit::log::limit(args), Some(128));
    } else {
        panic!("expected Kind::Log");
    }

    // Menu `'R'` (`magit-log-refresh`): toggle `-g`, `-d`, `-c`, apply with `g`!
    t.keys("L");
    assert_eq!(t.s.ed.magit_menu, Some('R'));
    t.keys("-g-d-cg");
    magit_settle(&mut t);
    assert_eq!(
        t.s.bufs.len(),
        buf_count_before,
        "L g must reuse unlocked log buffer"
    );
    // Re-enable `-g` and `-d`, and change `-n` from 256 -> 2 (`-n` unsets 256, `-n2<Enter>` sets 2)!
    t.keys("L-g-d-n-n2<Enter>g");
    magit_settle(&mut t);
    assert!(
        t.s.ed.buf.text().contains("Type + to show more history"),
        "{}",
        t.s.ed.buf.text()
    );
    // `magit-log-auto-more = true`: pressing `C-j` past last commit doubles limit from 2 -> 4!
    crate::magit::options::set_for_test("magit-log-auto-more = true\n");
    t.keys("G<C-j>");
    magit_settle(&mut t);
    if let Some(crate::magit::Kind::Log(_, args)) = t.s.ed.magit.as_ref().map(|v| &v.kind) {
        assert_eq!(crate::magit::log::limit(args), Some(4));
    }
    // Halving from 1 clamps to 1 (never becomes unlimited `None`)!
    t.keys("L-n-n1<Enter>g");
    magit_settle(&mut t);
    t.keys(":Magit magit-log-half-commit-limit<Enter>");
    magit_settle(&mut t);
    if let Some(crate::magit::Kind::Log(_, args)) = t.s.ed.magit.as_ref().map(|v| &v.kind) {
        assert_eq!(crate::magit::log::limit(args), Some(1));
    }
    crate::magit::options::set_for_test("");
    t.keys("L-n-n256<Enter>g");
    magit_settle(&mut t);

    // `magit-log-head`, `magit-log-related`, `magit-log-other`, `magit-log-branches`,
    // `magit-log-all-branches`, `magit-log-all`, `magit-log-reflog`,
    // `magit-log-matching-branches`, `magit-log-matching-tags`, `magit-log-merged`!
    for cmd in [
        ":Magit magit-log-head<Enter>",
        ":Magit magit-log-related<Enter>",
        ":Magit magit-log-branches<Enter>",
        ":Magit magit-log-all-branches<Enter>",
        ":Magit magit-log-all<Enter>",
        ":Magit magit-log-reflog<Enter>",
    ] {
        t.keys(cmd);
        magit_settle(&mut t);
        assert!(
            t.s.ed.buf.text().contains("base commit"),
            "{cmd} missing base commit:\n{}",
            t.s.ed.buf.text()
        );
    }
    t08_ask(&mut t, ":Magit magit-log-other<Enter>", &["feat/alpha"]);
    assert!(t.s.ed.buf.text().contains("alpha two"));
    t08_ask(
        &mut t,
        ":Magit magit-log-matching-branches<Enter>",
        &["feat/*"],
    );
    assert!(t.s.ed.buf.text().contains("alpha two"));
    t08_ask(&mut t, ":Magit magit-log-matching-tags<Enter>", &["v1.*"]);
    assert!(t.s.ed.buf.text().contains("main two"));
    // `magit-log-merged` on merged commit `alpha1` into `main` AND on root commit directly on `main`!
    crate::magit::options::set_for_test("magit-log-merged-commit-count = 6\n");
    t08_ask(&mut t, ":Magit magit-log-merged<Enter>", &[&alpha1, "main"]);
    assert!(
        t.s.ed.buf.text().contains("merge feat/alpha"),
        "{}",
        t.s.ed.buf.text()
    );
    t08_ask(
        &mut t,
        ":Magit magit-log-merged<Enter>",
        &[&root_sha, "main"],
    );
    assert!(
        t.s.ed.buf.text().contains("base commit"),
        "magit-log-merged on root commit must include root itself:\n{}",
        t.s.ed.buf.text()
    );
    crate::magit::options::set_for_test("");

    // `C-c C-n` (`magit-log-move-to-parent`), `:Magit magit-log-move-to-revision`,
    // `C-c C-r` (`magit-next-reference`), `:Magit magit-previous-reference`!
    t.keys(":Magit magit-log-all<Enter>");
    magit_settle(&mut t);
    t.keys("gg<C-c><C-n>");
    assert_eq!(
        t.s.ed.magit.as_ref().unwrap().action_at(t.s.ed.cur.line),
        Some(crate::magit::RowAction::Commit(merge_sha.clone()))
    );
    t08_ask(
        &mut t,
        ":Magit magit-log-move-to-revision<Enter>",
        &[&alpha2],
    );
    assert_eq!(
        t.s.ed.magit.as_ref().unwrap().action_at(t.s.ed.cur.line),
        Some(crate::magit::RowAction::Commit(alpha2.clone()))
    );
    t.keys("gg<C-c><C-r>");
    let ref_line = t.s.ed.cur.line;
    assert!(
        ref_line > 0,
        "C-c C-r should advance to next decorated commit"
    );
    t.keys(":Magit magit-previous-reference<Enter>");
    assert!(t.s.ed.cur.line < ref_line);

    // 3. Log options: `magit-log-remove-graph-args`, `magit-log-revision-headers-format`,
    //    `magit-log-show-refname-after-summary`, `magit-log-show-signatures-limit` (false & 1)!
    crate::magit::options::set_for_test(
        "magit-log-remove-graph-args = [\"--grep\"]\n\
         magit-log-revision-headers-format = \"HDR:%aN\"\n\
         magit-log-show-refname-after-summary = true\n\
         magit-log-show-signatures-limit = false\n",
    );
    let ga = crate::magit::log::git_args(&[
        "--graph".into(),
        "--grep=needle".into(),
        "--show-signature".into(),
        "-n1000".into(),
    ])
    .unwrap();
    assert!(
        !ga.contains(&"--graph".to_owned()),
        "remove-graph-args must match --grep=val"
    );
    assert!(
        ga.contains(&"--show-signature".to_owned()),
        "limit=false must keep --show-signature"
    );
    t.keys(" ml-h-n-n2<Enter>l");
    magit_settle(&mut t);
    let txt = t.s.ed.buf.text();
    assert!(txt.contains("HDR:Fred"), "custom header format:\n{txt}");
    assert!(
        txt.lines().next().unwrap_or("").ends_with("main"),
        "refname after summary:\n{txt}"
    );
    crate::magit::options::set_for_test("");

    // 4. `magit-cherry` + `magit-cherry-margin`!
    crate::magit::options::set_for_test(
        "magit-cherry-margin = [true, \"age-abbreviated\", 20, true, 12]\n",
    );
    t08_ask(
        &mut t,
        ":Magit magit-cherry<Enter>",
        &["main", "origin/main"],
    );
    let cherry_txt = t.s.ed.buf.text();
    assert!(cherry_txt.contains("Head:") && cherry_txt.contains("Upstream:"));
    assert!(cherry_txt.contains("add extra needle"), "{cherry_txt}");
    assert!(
        t.s.ed.magit.as_ref().unwrap().action_at(0)
            == Some(crate::magit::RowAction::Commit(head_sha.clone())),
        "Cherry Head: row should be visitable"
    );
    crate::magit::options::set_for_test("");

    // 5. `magit-delete-shelved-branch` (both default & error path)!
    t08_git(
        t.dir.path(),
        &["update-ref", "refs/shelved/old-exp", &root_sha],
    );
    t08_ask(&mut t, ":Magit magit-delete-shelved-branch<Enter>", &[""]);
    assert!(
        t08_git(t.dir.path(), &["for-each-ref", "refs/shelved/"])
            .trim()
            .is_empty(),
        "refs/shelved/old-exp must be deleted"
    );
    t08_ask(
        &mut t,
        ":Magit magit-delete-shelved-branch<Enter>",
        &["missing-sh"],
    );
    assert!(t.msg().contains("No shelved branch"), "msg={}", t.msg());

    // 6. Pushremote status jumps + `magit-log-section-commit-count` (`2` caps Recent commits, `false` hides it)!
    t.keys(" ms");
    magit_settle(&mut t);
    t.keys(":Magit magit-jump-to-unpushed-to-pushremote<Enter>");
    t.keys(":Magit magit-jump-to-unpulled-from-pushremote<Enter>");
    // Push `main` so `Recent commits` (controlled by `magit-log-section-commit-count`) renders!
    t08_git(t.dir.path(), &["push", "-q", "origin", "main"]);
    crate::magit::options::set_for_test("magit-log-section-commit-count = 2\n");
    t.keys("gr");
    magit_settle(&mut t);
    let st_two = t.s.ed.buf.text();
    assert!(
        st_two.contains("Recent commits"),
        "count=2 should show Recent commits:\n{st_two}"
    );
    let recent_rows = st_two
        .lines()
        .skip_while(|l| !l.starts_with("Recent commits"))
        .skip(1)
        .take_while(|l| !l.is_empty())
        .count();
    assert_eq!(
        recent_rows, 2,
        "count=2 must cap Recent commits to 2, got {recent_rows}:\n{st_two}"
    );
    crate::magit::options::set_for_test("magit-log-section-commit-count = false\n");
    t.keys("gr");
    magit_settle(&mut t);
    let st_false = t.s.ed.buf.text();
    assert!(
        !st_false.contains("Recent commits"),
        "count=false must hide Recent commits:\n{st_false}"
    );
    crate::magit::options::set_for_test("");

    // 7. `magit-log-select-show-usage` (`false` omits header) + `magit-log-select-margin`!
    crate::magit::options::set_for_test(
        "magit-log-select-show-usage = false\n\
         magit-log-select-margin = [true, \"age-abbreviated\", 20, true, 12]\n",
    );
    t.keys(" mRi");
    magit_settle(&mut t);
    assert!(
        t.s.ed.magit.as_ref().is_some_and(|v| v.select.is_some()),
        "expected log-select"
    );
    assert!(
        !t.s.ed.buf.line(0).contains("Select a commit") && !t.s.ed.buf.line(0).contains("Type ."),
        "usage=false must omit header row: {}",
        t.s.ed.buf.line(0)
    );
    t.keys("q");
}

#[test]
fn magit_t08_file_log_trace_shortlog_and_reflog() {
    let _opts = T08OptionsGuard;
    let (mut t, repo) = t08_setup("src.rs", "fn hello() {\n    println!(\"v1\");\n}\n");
    fs::write(
        t.dir.path().join("src.rs"),
        "fn hello() {\n    println!(\"v2\");\n}\n",
    )
    .unwrap();
    repo.stage_file(Path::new("src.rs")).unwrap();
    repo.read(&[
        "commit",
        "-qm",
        "update hello v2\n\nSigned-off-by: Fred <fred@example.test>",
    ])
    .unwrap();
    let v2_sha = t08_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    fs::write(
        t.dir.path().join("src.rs"),
        "fn hello() {\n    println!(\"v3\");\n}\n",
    )
    .unwrap();
    repo.stage_file(Path::new("src.rs")).unwrap();
    repo.read(&["commit", "-qm", "update hello v3"]).unwrap();

    // 1. `magit-log-buffer-file` (`Space m L`): full log capabilities (+, =, half-limit, L g, C-c C-r) + margin!
    t.keys(&format!(
        ":e {}<Enter>",
        t.dir.path().join("src.rs").display()
    ));
    t.keys(" mL");
    magit_settle(&mut t);
    assert!(t.s.ed.buf.text().contains("update hello v3"));
    assert!(t.s.ed.buf.text().contains("update hello v2"));
    assert!(
        t.s.ed.magit.as_ref().unwrap().margin.is_some()
            && t.s
                .ed
                .magit
                .as_ref()
                .unwrap()
                .margin_at(0, crate::magit::margin::now())
                .is_some(),
        "fresh FileLog must initialize margin and stamps"
    );
    t.keys("=");
    magit_settle(&mut t);
    t.keys("+");
    magit_settle(&mut t);
    t.keys(":Magit magit-log-half-commit-limit<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        crate::magit::log::limit(
            t.s.ed
                .magit
                .as_ref()
                .unwrap()
                .file_log_args
                .as_deref()
                .unwrap()
        ),
        Some(128)
    );
    // `L g` (`magit-log-refresh`) works inside `Kind::FileLog`!
    t.keys("L-n-n1<Enter>g");
    magit_settle(&mut t);
    assert!(t.s.ed.buf.text().contains("Type + to show more history"));

    // 2. `magit-log-buffer-file-locked = false` shares the unlocked `"Log"` slot!
    crate::magit::options::set_for_test("magit-log-buffer-file-locked = false\n");
    fs::write(t.dir.path().join("other.txt"), "o\n").unwrap();
    repo.stage_file(Path::new("other.txt")).unwrap();
    repo.read(&["commit", "-qm", "add other"]).unwrap();
    t.keys(&format!(
        ":e {}<Enter> mL",
        t.dir.path().join("other.txt").display()
    ));
    magit_settle(&mut t);
    let bufs_after_first = t.s.bufs.len();
    t.keys(&format!(
        ":e {}<Enter> mL",
        t.dir.path().join("src.rs").display()
    ));
    magit_settle(&mut t);
    assert_eq!(
        t.s.bufs.len(),
        bufs_after_first,
        "magit-log-buffer-file-locked=false must reuse the shared Log slot"
    );
    crate::magit::options::set_for_test("");

    // 3. Visual line range in file buffer -> `Space m L` runs `-L start,end:file`!
    t.keys(&format!(
        ":e {}<Enter>ggVj mL",
        t.dir.path().join("src.rs").display()
    ));
    magit_settle(&mut t);
    assert!(
        matches!(&t.s.ed.magit.as_ref().unwrap().kind, crate::magit::Kind::Log(_, args) if args.iter().any(|a| a.starts_with("-L1,2:"))),
        "Visual Space m L must pass -L1,2:src.rs, got {:?}",
        t.s.ed.magit.as_ref().unwrap().kind
    );
    assert!(t.s.ed.buf.text().contains("update hello v3"));

    // 4. `magit-log-trace-definition` (`Space m F t`) even with `-- ` in menu `'l'` does NOT error!
    t.keys(&format!(
        ":e {}<Enter>ggw",
        t.dir.path().join("src.rs").display()
    ));
    t.keys(":Magit magit-log-trace-definition<Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.ed.buf.text().contains("update hello v3"),
        "{}",
        t.s.ed.buf.text()
    );
    let _ = &v2_sha;

    // 5. `magit-shortlog` (menu `'S'`): set level 7 to exercise ALL infixes (-n, -s, -e, -g trailer:, -f, bare -w) + `s` / `r`!
    t.keys(" mls");
    assert_eq!(t.s.ed.magit_menu, Some('S'));
    t.keys("<C-x>l7<Enter>-n-n-s-s-e-gtrailer:Signed-off-by<Enter>-f%s<Enter>-w<Enter>");
    let s_args = crate::magit::menu_arguments(&t.s.ed, 'S');
    assert!(s_args.contains(&"--numbered".to_owned()), "{s_args:?}");
    assert!(s_args.contains(&"--summary".to_owned()), "{s_args:?}");
    assert!(s_args.contains(&"--email".to_owned()), "{s_args:?}");
    assert!(
        s_args.contains(&"--group=trailer:Signed-off-by".to_owned()),
        "{s_args:?}"
    );
    assert!(s_args.contains(&"--format=%s".to_owned()), "{s_args:?}");
    assert!(s_args.contains(&"-w".to_owned()), "{s_args:?}");
    // Reset to clean `-n -s` and run both `magit-shortlog-since` and `magit-shortlog-range`!
    t.keys("<Esc>");
    t08_ask(&mut t, ":Magit magit-shortlog-since<Enter>", &["HEAD~2"]);
    assert!(t.s.ed.buf.text().contains("Fred"), "{}", t.s.ed.buf.text());
    t08_ask(
        &mut t,
        ":Magit magit-shortlog-range<Enter>",
        &["HEAD~2..HEAD"],
    );
    assert!(t.s.ed.buf.text().contains("Fred"), "{}", t.s.ed.buf.text());

    // 6. Reflog: `current`, `other`, `head`, `magit-reflog-limit`, `magit-reflog-margin`,
    //    `+`, `=`, `half-limit`, and per-entry `row_stamps`!
    crate::magit::options::set_for_test(
        "magit-reflog-limit = 2\n\
         magit-reflog-margin = [true, \"age-abbreviated\", 20, true, 12]\n",
    );
    t.keys(":Magit magit-reflog-current<Enter>");
    magit_settle(&mut t);
    assert!(t.s.ed.buf.text().contains("Type + to show more history"));
    assert!(
        !t.s.ed.magit.as_ref().unwrap().row_stamps.is_empty(),
        "reflog must populate per-entry row_stamps"
    );
    assert!(
        t.s.ed.magit.as_ref().unwrap().margin.is_some()
            && t.s
                .ed
                .magit
                .as_ref()
                .unwrap()
                .margin_at(0, crate::magit::margin::now())
                .is_some(),
        "fresh Reflog must initialize margin and show margin_at(0)"
    );
    // `+` doubles reflog limit in-place (reusing the unlocked Reflog buffer)!
    let reflog_bufs = t.s.bufs.len();
    t.keys("+");
    magit_settle(&mut t);
    assert_eq!(t.s.bufs.len(), reflog_bufs);
    assert_eq!(t.s.ed.magit.as_ref().unwrap().reflog_limit, Some(Some(4)));
    t.keys(":Magit magit-log-half-commit-limit<Enter>");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit.as_ref().unwrap().reflog_limit, Some(Some(2)));
    t.keys("=");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit.as_ref().unwrap().reflog_limit, Some(None));
    assert!(
        !t.s.ed.buf.text().contains("Type + to show more history"),
        "unlimited reflog must not show 'Type +'"
    );
    t.keys(":Magit magit-log-half-commit-limit<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.magit.as_ref().unwrap().reflog_limit,
        Some(None),
        "half-limit on unlimited reflog must stay unlimited"
    );
    t.keys(":Magit magit-reflog-head<Enter>");
    magit_settle(&mut t);
    assert!(t.s.ed.buf.text().contains("add other"));
    t08_ask(&mut t, ":Magit magit-reflog-other<Enter>", &["main"]);
    assert!(t.s.ed.buf.text().contains("add other"));
    crate::magit::options::set_for_test("");

    // 7. Stashes buffer `+`/`=` limit!
    for i in 1..=3 {
        fs::write(t.dir.path().join("src.rs"), format!("stash {i}\n")).unwrap();
        t08_git(t.dir.path(), &["stash", "push", "-qm", &format!("st {i}")]);
    }
    t.keys(":Magit magit-stash-list<Enter>");
    magit_settle(&mut t);
    t.s.ed.magit.as_mut().unwrap().stashes_limit = Some(1);
    t.keys("gr");
    magit_settle(&mut t);
    assert!(t.s.ed.buf.text().contains("Type + to show more history"));
    t.keys("+");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit.as_ref().unwrap().stashes_limit, Some(2));
    t.keys("=");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit.as_ref().unwrap().stashes_limit, None);
}

#[test]
fn magit_t08_refs_and_margins() {
    let _opts = T08OptionsGuard;
    let (mut t, repo) = t08_setup("f.txt", "base\n");
    let bare = tempfile::tempdir().unwrap();
    t08_git(bare.path(), &["init", "--bare", "-q"]);
    t08_git(
        t.dir.path(),
        &["remote", "add", "origin", bare.path().to_str().unwrap()],
    );
    t08_git(t.dir.path(), &["push", "-q", "-u", "origin", "main"]);
    t08_git(t.dir.path(), &["tag", "-a", "v1", "-m", "tag one"]);

    // Create a branch `topic` (ahead of main) + `other` (diverged from main) + branch description.
    t08_git(t.dir.path(), &["checkout", "-qb", "topic"]);
    fs::write(t.dir.path().join("t.txt"), "t\n").unwrap();
    repo.stage_file(Path::new("t.txt")).unwrap();
    repo.read(&["commit", "-qm", "topic work"]).unwrap();
    t08_git(t.dir.path(), &["push", "-q", "origin", "topic"]);
    t08_git(
        t.dir.path(),
        &["config", "branch.topic.description", "Topic desc line"],
    );
    t08_git(t.dir.path(), &["checkout", "-q", "main"]);
    fs::write(t.dir.path().join("m.txt"), "m\n").unwrap();
    repo.stage_file(Path::new("m.txt")).unwrap();
    repo.read(&["commit", "-qm", "main ahead"]).unwrap();

    // 1. Menu `'y'` (`magit-show-refs`): exercise ALL 6 infixes (-c, -M, -m, -N, -n, -s) + mutual exclusions!
    t.keys(" ms");
    magit_settle(&mut t);
    t.keys(" my");
    assert_eq!(t.s.ed.magit_menu, Some('y'));
    t.keys("-cHEAD<Enter>-Mmain<Enter>-m");
    let y_args = crate::magit::menu_arguments(&t.s.ed, 'y');
    assert!(y_args.contains(&"--contains=HEAD".to_owned()), "{y_args:?}");
    assert!(y_args.contains(&"--merged".to_owned()), "{y_args:?}");
    assert!(
        !y_args.contains(&"--merged=main".to_owned()),
        "-m must clear -M"
    );
    t.keys("-n-Nmain<Enter>-s-s-s-s-s");
    let y_args = crate::magit::menu_arguments(&t.s.ed, 'y');
    assert!(
        y_args.contains(&"--no-merged=main".to_owned()),
        "{y_args:?}"
    );
    assert!(
        !y_args.contains(&"--no-merged".to_owned()),
        "-N must clear -n"
    );
    t.keys("<Esc>");

    // 2. All 10 `magit-refs-*` options + `show-refs-head`, `show-refs-current`, `show-refs-other`,
    //    `set-show-commit-count` (`C-y` / `y r`)!
    crate::magit::options::set_for_test(
        "magit-refs-show-commit-count = \"all\"\n\
         magit-refs-pad-commit-counts = true\n\
         magit-refs-show-remote-prefix = true\n\
         magit-refs-show-branch-descriptions = true\n\
         magit-refs-margin = [true, \"age\", 30, true, 14]\n\
         magit-refs-margin-for-tags = true\n\
         magit-refs-primary-column-width = [12, 24]\n\
         magit-refs-focus-column-width = 7\n\
         magit-refs-filter-alist = [[\"^refs/heads/topic$\", true]]\n",
    );
    t.keys(":Magit magit-show-refs-head<Enter>");
    magit_settle(&mut t);
    let refs_txt = t.s.ed.buf.text();
    assert!(
        refs_txt.contains("Topic desc line"),
        "descriptions:\n{refs_txt}"
    );
    assert!(
        refs_txt.contains("origin/main"),
        "remote prefix:\n{refs_txt}"
    );
    // Diverged `topic` vs `HEAD` shows both behind and ahead (`1<1`)!
    assert!(
        refs_txt.contains("1<1"),
        "diverged focus column:\n{refs_txt}"
    );
    // Tag row has margin when `magit-refs-margin-for-tags = true`!
    let tag_line =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .refnames
            .iter()
            .find(|(_, r)| r.as_str() == "refs/tags/v1")
            .map(|(l, _)| *l)
            .expect("v1 row");
    assert!(
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .margin_at(tag_line, crate::magit::margin::now())
            .is_some(),
        "tag margin should appear when magit-refs-margin-for-tags=true"
    );
    // And disappears when `magit-refs-margin-for-tags = false` (even when child-count=false)!
    crate::magit::options::set_for_test(
        "magit-refs-margin = [true, \"age\", 30, true, 14]\n\
         magit-refs-margin-for-tags = false\n\
         magit-section-show-child-count = false\n",
    );
    t.keys("gr");
    magit_settle(&mut t);
    let tag_line =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .refnames
            .iter()
            .find(|(_, r)| r.as_str() == "refs/tags/v1")
            .map(|(l, _)| *l)
            .expect("v1 row");
    assert!(
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .margin_at(tag_line, crate::magit::margin::now())
            .is_none(),
        "tag margin must be hidden when magit-refs-margin-for-tags=false"
    );

    // `magit-refs-filter-alist` with `false` hides matching refs (`refs/heads/topic`), keeping others!
    crate::magit::options::set_for_test(
        "magit-refs-filter-alist = [[\"^refs/heads/topic$\", false]]\n",
    );
    t.keys("gr");
    magit_settle(&mut t);
    let refnames = &t.s.ed.magit.as_ref().unwrap().refnames;
    assert!(
        refnames.values().any(|r| r == "refs/heads/main")
            && !refnames.values().any(|r| r == "refs/heads/topic")
            && refnames.values().any(|r| r == "refs/remotes/origin/topic"),
        "filter-alist=false must hide refs/heads/topic only:\n{}",
        t.s.ed.buf.text()
    );
    crate::magit::options::set_for_test("");

    // `show-refs-current`, `show-refs-other`, `C-y` cycle in-place (reusing unlocked Refs buffer)!
    let refs_bufs = t.s.bufs.len();
    t.keys(":Magit magit-show-refs-current<Enter>");
    magit_settle(&mut t);
    assert_eq!(t.s.bufs.len(), refs_bufs);
    t.keys("<C-y>");
    magit_settle(&mut t);
    assert_eq!(
        t.s.bufs.len(),
        refs_bufs,
        "C-y must reuse unlocked Refs buffer"
    );
    t08_ask(&mut t, ":Magit magit-show-refs-other<Enter>", &["topic"]);
    assert_eq!(t.s.bufs.len(), refs_bufs);

    // 3. `magit-visit-ref-behavior`: `focus-on-ref`, `checkout-branch`, `create-branch`!
    crate::magit::options::set_for_test("magit-visit-ref-behavior = [\"focus-on-ref\"]\n");
    let main_line =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .refnames
            .iter()
            .find(|(_, r)| r.as_str() == "refs/heads/main")
            .map(|(l, _)| *l)
            .expect("main row");
    t.s.ed.set_cursor(main_line, 0);
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert!(
        matches!(&t.s.ed.magit.as_ref().unwrap().kind, crate::magit::Kind::Refs(f, _, _) if f == "main"),
        "focus-on-ref must refocus Refs buffer on main"
    );
    crate::magit::options::set_for_test("magit-visit-ref-behavior = [\"checkout-branch\"]\n");
    let topic_line =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .refnames
            .iter()
            .find(|(_, r)| r.as_str() == "refs/heads/topic")
            .map(|(l, _)| *l)
            .expect("topic row");
    t.s.ed.set_cursor(topic_line, 0);
    t.keys("<Enter>");
    magit_settle(&mut t);
    let inv =
        t.s.pending_git
            .take()
            .expect("checkout-branch git invocation");
    assert!(
        inv.args.iter().any(|a| a == "--end-of-options") && inv.args.iter().any(|a| a == "topic")
    );
    crate::magit::options::set_for_test("");

    // 4. `magit-margin.el`: menu `'L'`, toggle/cycle/details/shortstat, `magit-log-margin`,
    //    `magit-log-margin-show-committer-date`, and age rounding!
    t.keys("L");
    assert_eq!(t.s.ed.magit_menu, Some('L'));
    // In Refs buffer, `'v'` IS shown in menu `'L'`; toggle/cycle/details via `:Magit`!
    assert!(
        crate::magit::shown_entries(&t.s.ed, 'L')
            .iter()
            .any(|e| e.0 == "v")
    );
    t.keys("<Esc>");
    let shown_before =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .margin
            .as_ref()
            .unwrap()
            .shown;
    t.keys(":Magit magit-toggle-margin<Enter>");
    magit_settle(&mut t);
    assert_ne!(
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .margin
            .as_ref()
            .unwrap()
            .shown,
        shown_before,
        "magit-toggle-margin must flip margin.shown"
    );
    let style_before =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .margin
            .as_ref()
            .unwrap()
            .style
            .clone();
    t.keys(":Magit magit-cycle-margin-style<Enter>");
    magit_settle(&mut t);
    assert_ne!(
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .margin
            .as_ref()
            .unwrap()
            .style,
        style_before,
        "magit-cycle-margin-style must change margin.style"
    );
    let details_before =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .margin
            .as_ref()
            .unwrap()
            .details;
    t.keys(":Magit magit-toggle-margin-details<Enter>");
    magit_settle(&mut t);
    assert_ne!(
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .margin
            .as_ref()
            .unwrap()
            .details,
        details_before,
        "magit-toggle-margin-details must flip margin.details"
    );
    // `magit-toggle-log-margin-style` refused in Refs buffer, works in Log buffer!
    t.keys(":Magit magit-toggle-log-margin-style<Enter>");
    assert!(t.msg().contains("only supported in log"), "msg={}", t.msg());

    // Distinct author vs committer dates to prove `magit-log-margin-show-committer-date`!
    fs::write(t.dir.path().join("dates.txt"), "d\n").unwrap();
    repo.stage_file(Path::new("dates.txt")).unwrap();
    let status = Command::new("git")
        .current_dir(t.dir.path())
        .env("GIT_AUTHOR_DATE", "1700000000 +0000")
        .env("GIT_COMMITTER_DATE", "1750000000 +0000")
        .args(["commit", "-qm", "distinct dates"])
        .status()
        .unwrap();
    assert!(status.success());
    let dated_sha = t08_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();

    crate::magit::options::set_for_test(
        "magit-log-margin = [true, \"age\", 28, true, 12]\n\
         magit-log-margin-show-committer-date = false\n",
    );
    t.keys(":Magit magit-log-current<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .stamps
            .get(&dated_sha)
            .map(|s| s.time),
        Some(1_700_000_000),
        "show-committer-date=false must use author date"
    );
    crate::magit::options::set_for_test(
        "magit-log-margin = [true, \"age\", 28, true, 12]\n\
         magit-log-margin-show-committer-date = true\n",
    );
    // Re-open fresh Log to reload stamps with committer date.
    t.s.ed.magit.as_mut().unwrap().stamps.clear();
    t.keys("gr");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .stamps
            .get(&dated_sha)
            .map(|s| s.time),
        Some(1_750_000_000),
        "show-committer-date=true must use committer date"
    );
    t.keys(":Magit magit-toggle-margin<Enter>");
    magit_settle(&mut t);
    assert!(
        !t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .margin
            .as_ref()
            .unwrap()
            .shown
    );
    t.keys(":Magit magit-toggle-margin<Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .margin
            .as_ref()
            .unwrap()
            .shown
    );
    t.keys(":Magit magit-toggle-log-margin-style<Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .margin
            .as_ref()
            .unwrap()
            .shortstat
    );
    // Age rounding carry-up (59.5 -> 1 minute, not 60 seconds) + i64::MIN overflow safety!
    assert_eq!(crate::magit::margin::age(60, false), (1, "minute".into()));
    assert_eq!(crate::magit::margin::age(59, false), (59, "seconds".into()));
    let _ = crate::magit::margin::age(i64::MIN, false);
}

#[test]
fn magit_t08_review_regressions() {
    let _opts = T08OptionsGuard;
    let (mut t, repo) = t08_setup("app.txt", "alpha\nbeta\ngamma\n");
    let root_sha = t08_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    fs::write(t.dir.path().join("app.txt"), "alpha\nbeta2\ngamma\n").unwrap();
    repo.stage_file(Path::new("app.txt")).unwrap();
    repo.read(&["commit", "-qm", "second commit"]).unwrap();
    let second_sha = t08_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();

    // C2: Visual mode `Space d` does NOT delete text (safe no-op); Select mode (`gh`) `Space` inserts literal space!
    t.keys(&format!(
        ":e {}<Enter>",
        t.dir.path().join("app.txt").display()
    ));
    let before = t.s.ed.buf.text();
    t.keys("ggv d<Esc>");
    assert_eq!(
        t.s.ed.buf.text(),
        before,
        "Visual Space d must not delete text"
    );
    t.keys("gggh <Esc>");
    assert!(
        t.s.ed.buf.text().starts_with(" lpha"),
        "Select mode Space must insert space, got: {:?}",
        t.s.ed.buf.line(0)
    );
    // Undo the Select-mode edit cleanly so working tree stays clean.
    t.keys("u");
    assert_eq!(t.s.ed.buf.text(), before);

    // C4 + I1 + I5: FileLog clearing all args stays empty across `gr`, `L b` unlocks FileLog,
    // and menu `'l'` `-- ` / `-L` are stripped when opening FileLog!
    t.keys(" ml--app.txt<Enter>-L1,1:app.txt<Enter><Esc>");
    // Set menu `'l'` args via magit_values to simulate stale `-- ` / `-L` before `Space m L`.
    t.s.ed.magit_values.insert(('l', "-- "), "other.txt".into());
    t.s.ed
        .magit_values
        .insert(('l', "-L"), "1,1:other.txt".into());
    t.keys(" mL");
    magit_settle(&mut t);
    assert!(
        t.s.ed.buf.text().contains("second commit"),
        "I5: stale -- / -L must not break FileLog"
    );
    // C4: clear ALL FileLog args (`L` unset `-n`, `-g`, `-d`, `-f`, then `g`) and verify `gr` does not re-seed `-n256`!
    t.keys("L");
    assert_eq!(t.s.ed.magit_menu, Some('R'));
    // Unset whichever default flags are active in 'R' (`-n`, `-g`, `-d`, `-f`).
    let active = crate::magit::menu_arguments(&t.s.ed, 'l');
    if active.iter().any(|a| a.starts_with("-n")) {
        t.keys("-n");
    }
    if active.iter().any(|a| a == "--graph") {
        t.keys("-g");
    }
    if active.iter().any(|a| a == "--decorate") {
        t.keys("-d");
    }
    if active.iter().any(|a| a == "--follow") {
        t.keys("-f");
    }
    t.keys("g");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.magit.as_ref().unwrap().file_log_args,
        Some(vec![]),
        "C4: clearing all FileLog args must persist Some(vec![])"
    );
    t.keys("gr");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.magit.as_ref().unwrap().file_log_args,
        Some(vec![]),
        "C4: gr must not re-seed -n256 after clearing all FileLog args"
    );
    // I1: `L b` unlocks locked FileLog so opening another Log reuses that buffer!
    assert!(
        t.s.ed.magit.as_ref().unwrap().locked,
        "FileLog starts locked by default"
    );
    t.keys("Lb");
    assert!(
        !t.s.ed.magit.as_ref().unwrap().locked,
        "I1: L b must unlock FileLog"
    );
    let bufs_unlocked = t.s.bufs.len();
    t.keys(":Magit magit-log-current<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t.s.bufs.len(),
        bufs_unlocked,
        "I1: unlocked FileLog must share Log slot"
    );
    // Clean up test magit_values.
    t.s.ed.magit_values.remove(&('l', "-- "));
    t.s.ed.magit_values.remove(&('l', "-L"));

    // C5: `{index}` blob buffer `Space m L` works (strips synthetic `{index}` rev)!
    t.keys(&format!(
        ":e {}<Enter>",
        t.dir.path().join("app.txt").display()
    ));
    t.s.ed.blob = Some(crate::magit::blob::Blob {
        repo: repo.clone(),
        file: PathBuf::from("app.txt"),
        rev: crate::magit::blob::INDEX.into(),
    });
    t.keys(" mL");
    magit_settle(&mut t);
    assert!(
        t.s.ed.buf.text().contains("second commit"),
        "C5: FileLog from {{index}} blob must succeed:\n{}",
        t.s.ed.buf.text()
    );
    assert_eq!(t.s.ed.magit.as_ref().unwrap().file_log_rev, None);

    // I2: Reusing an unlocked Log buffer with shortstat ON loads shortstat for the new view!
    t.keys(":Magit magit-log-current<Enter>");
    magit_settle(&mut t);
    t.keys(":Magit magit-toggle-log-margin-style<Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .margin
            .as_ref()
            .unwrap()
            .shortstat
    );
    t.keys(":Magit magit-log-head<Enter>");
    magit_settle(&mut t);
    let m_text =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .margin_at(0, crate::magit::margin::now())
            .unwrap_or_default();
    assert!(
        m_text.contains('+')
            || m_text.contains('-')
            || m_text.contains("file")
            || m_text.contains('1'),
        "I2: reused Log buffer with shortstat must load shortstat stamps, got {m_text:?}"
    );

    // I3 + I4 + I7 + S1 + M13 + push-target + [gone] upstream in Refs!
    let bare1 = tempfile::tempdir().unwrap();
    let bare2 = tempfile::tempdir().unwrap();
    let bare3 = tempfile::tempdir().unwrap();
    t08_git(bare1.path(), &["init", "--bare", "-q"]);
    t08_git(bare2.path(), &["init", "--bare", "-q"]);
    t08_git(bare3.path(), &["init", "--bare", "-q"]);
    t08_git(
        t.dir.path(),
        &["remote", "add", "origin", bare1.path().to_str().unwrap()],
    );
    t08_git(
        t.dir.path(),
        &["remote", "add", "upstream", bare2.path().to_str().unwrap()],
    );
    // I7: slash-containing remote name `team/alt`!
    t08_git(
        t.dir.path(),
        &["remote", "add", "team/alt", bare3.path().to_str().unwrap()],
    );
    t08_git(t.dir.path(), &["push", "-q", "-u", "origin", "main"]);
    t08_git(t.dir.path(), &["push", "-q", "upstream", "main"]);
    t08_git(t.dir.path(), &["push", "-q", "team/alt", "main:slash-br"]);
    t08_git(t.dir.path(), &["fetch", "-q", "team/alt"]);
    // Configure pushRemote different from upstream to test push-target ahead/behind, plus a [gone] branch!
    t08_git(
        t.dir.path(),
        &["config", "branch.main.pushRemote", "upstream"],
    );
    t08_git(t.dir.path(), &["checkout", "-qb", "gone-br"]);
    t08_git(t.dir.path(), &["config", "branch.gone-br.remote", "origin"]);
    t08_git(
        t.dir.path(),
        &[
            "config",
            "branch.gone-br.merge",
            "refs/heads/deleted-upstream",
        ],
    );
    // I4: branch and tag with identical name `same-name` pointing to DIFFERENT commits!
    t08_git(t.dir.path(), &["branch", "same-name", &second_sha]);
    t08_git(t.dir.path(), &["tag", "same-name", &root_sha]);
    // M13: non-commit blob tag!
    let blob_oid = t08_git(t.dir.path(), &["hash-object", "-w", "app.txt"])
        .trim()
        .to_owned();
    t08_git(t.dir.path(), &["tag", "blob-tag", &blob_oid]);
    t08_git(t.dir.path(), &["checkout", "-q", "main"]);
    fs::write(t.dir.path().join("app.txt"), "alpha\nbeta3\ngamma\n").unwrap();
    repo.stage_file(Path::new("app.txt")).unwrap();
    repo.read(&["commit", "-qm", "ahead of pushRemote"])
        .unwrap();

    // S1: for-each-ref accepts `--merged=HEAD` safely and ignores unsafe `--format=...`!
    let rows_s1 = repo
        .refs_rows_named(
            "HEAD",
            &["--merged=HEAD".into(), "--format=evil".into()],
            crate::magit::refs::Count::Branches,
        )
        .unwrap();
    assert!(
        rows_s1.iter().any(|(text, _, _)| text.contains("main")),
        "S1: --merged=HEAD must list branches and ignore --format=evil"
    );

    t.keys(":Magit magit-show-refs-head<Enter>");
    magit_settle(&mut t);
    let refs_txt = t.s.ed.buf.text();
    assert!(
        refs_txt.contains("gone"),
        "Refs must show [gone] upstream:\n{refs_txt}"
    );
    // I4: local `same-name` branch has commit id `second_sha` (not `root_sha` from tag `same-name`)!
    let same_branch_line =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .refnames
            .iter()
            .find(|(_, r)| r.as_str() == "refs/heads/same-name")
            .map(|(l, _)| *l)
            .expect("same-name local branch");
    assert_eq!(
        t.s.ed.magit.as_ref().unwrap().action_at(same_branch_line),
        Some(crate::magit::RowAction::Commit(second_sha.clone())),
        "I4: local branch same-name must resolve refs/heads/same-name, not tag"
    );
    // M13: non-commit `blob-tag` has NO visibility indicator (`…`) and `TAB` does not error!
    let blob_tag_line =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .refnames
            .iter()
            .find(|(_, r)| r.as_str() == "refs/tags/blob-tag")
            .map(|(l, _)| *l)
            .expect("blob-tag row");
    assert!(
        !t.s.ed.buf.line(blob_tag_line).ends_with('…'),
        "M13: non-commit tag must not show …: {:?}",
        t.s.ed.buf.line(blob_tag_line)
    );
    t.s.ed.set_cursor(blob_tag_line, 0);
    t.keys("<Tab>");
    magit_settle(&mut t);
    assert!(
        !t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .open_refs
            .contains("refs/tags/blob-tag"),
        "M13: TAB on blob-tag must not expand"
    );

    // I3: Remote heading `upstream` -> `R` defaults to `upstream`, NOT `origin`!
    let upstream_heading =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .remote_headings
            .iter()
            .find(|(_, r)| r.as_str() == "upstream")
            .map(|(l, _)| *l)
            .expect("Remote upstream heading");
    t.s.ed.set_cursor(upstream_heading, 0);
    t.keys("R");
    magit_settle(&mut t);
    assert!(
        matches!(
            &t.s.ed.magit_prompt,
            Some(crate::magit::Prompt::Ask(_, _, _, prompts, _))
                if prompts.first().is_some_and(|p| p.contains("upstream"))
        ),
        "I3: R on Remote upstream heading must default to upstream, got {:?}",
        t.s.ed.magit_prompt
    );
    t.keys("<Esc>");

    // I7 + VisitRef::Create: slash-containing remote `team/alt/slash-br` creates local `slash-br`,
    // and `origin/main` (already exists locally) checks out `main`!
    crate::magit::options::set_for_test("magit-visit-ref-behavior = [\"create-branch\"]\n");
    let slash_line =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .refnames
            .iter()
            .find(|(_, r)| r.as_str() == "refs/remotes/team/alt/slash-br")
            .map(|(l, _)| *l)
            .expect("team/alt/slash-br row");
    t.s.ed.set_cursor(slash_line, 0);
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t08_git(t.dir.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "slash-br",
        "I7: VisitRef::Create on team/alt/slash-br must create and check out local slash-br (not alt/slash-br)"
    );
    assert_eq!(
        t08_git(t.dir.path(), &["config", "branch.slash-br.pushRemote"]).trim(),
        "team/alt",
        "I7: pushRemote for slash-br should be team/alt"
    );
    // Switch back to Refs buffer if needed or re-open Refs to test existing local `main` via `origin/main`.
    t.keys(":Magit magit-show-refs-head<Enter>");
    magit_settle(&mut t);
    let origin_main_line =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .refnames
            .iter()
            .find(|(_, r)| r.as_str() == "refs/remotes/origin/main")
            .map(|(l, _)| *l)
            .expect("origin/main row");
    t.s.ed.set_cursor(origin_main_line, 0);
    t.keys("<Enter>");
    magit_settle(&mut t);
    let inv_existing =
        t.s.pending_git
            .take()
            .expect("checkout existing local main");
    assert!(
        inv_existing.args.iter().any(|a| a == "main")
            && !inv_existing.args.iter().any(|a| a == "-b"),
        "existing local branch must checkout main without -b: {:?}",
        inv_existing.args
    );
    // Return repo HEAD to `main` for the rest of the test.
    t08_git(t.dir.path(), &["checkout", "-q", "main"]);
    crate::magit::options::set_for_test("");

    // I6: `branches_at` ignores `origin/HEAD` / `refs/stash` and parses `origin/HEAD -> origin/main`!
    let mut v = crate::magit::View::status(repo.clone(), Default::default());
    v.kind = crate::magit::Kind::Log(vec!["HEAD".into()], vec![]);
    v.log_refs.insert(
        0,
        vec![
            "origin/HEAD -> origin/main".into(),
            "refs/stash".into(),
            "tag: v1".into(),
        ],
    );
    assert_eq!(v.branches_at(0), (None, Some("origin/main".into())));

    // I8: near-root `magit-log-merged` (only 1 commit above root, count=10 -> half=5 > depth) succeeds!
    crate::magit::options::set_for_test("magit-log-merged-commit-count = 10\n");
    t08_ask(
        &mut t,
        ":Magit magit-log-merged<Enter>",
        &[&second_sha, "main"],
    );
    assert!(
        t.s.ed.buf.text().contains("base commit"),
        "I8: near-root magit-log-merged must include root:\n{}",
        t.s.ed.buf.text()
    );
    crate::magit::options::set_for_test("");

    // I9: `-n0` and `-n-1` are treated as unlimited (omitted from git args)!
    let ga_zero = crate::magit::log::git_args(&["-n0".into(), "--decorate".into()]).unwrap();
    assert!(
        !ga_zero.iter().any(|a| a.starts_with("-n")),
        "I9: -n0 must be omitted: {ga_zero:?}"
    );
    let ga_neg = crate::magit::log::git_args(&["-n-1".into(), "--decorate".into()]).unwrap();
    assert!(
        !ga_neg.iter().any(|a| a.starts_with("-n")),
        "I9: -n-1 must be omitted: {ga_neg:?}"
    );

    // I10: `Stashes` buffer with `magit-log-auto-more = true` doubles `stashes_limit` at bottom!
    for i in 1..=3 {
        fs::write(t.dir.path().join("app.txt"), format!("st {i}\n")).unwrap();
        t08_git(t.dir.path(), &["stash", "push", "-qm", &format!("st {i}")]);
    }
    crate::magit::options::set_for_test("magit-log-auto-more = true\n");
    t.keys(":Magit magit-stash-list<Enter>");
    magit_settle(&mut t);
    t.s.ed.magit.as_mut().unwrap().stashes_limit = Some(1);
    t.keys("gr");
    magit_settle(&mut t);
    t.keys("G<C-j>");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.magit.as_ref().unwrap().stashes_limit,
        Some(2),
        "I10: Stashes C-j at bottom with magit-log-auto-more must double limit"
    );
    crate::magit::options::set_for_test("");

    // ShortlogSince with `A..B` range + `magit-log-select-show-usage` `"echo-area"` and `"header-line"`!
    t08_ask(
        &mut t,
        ":Magit magit-shortlog-since<Enter>",
        &[&format!("{root_sha}..HEAD")],
    );
    assert!(
        t.s.ed.buf.text().contains("Fred"),
        "ShortlogSince A..B:\n{}",
        t.s.ed.buf.text()
    );

    crate::magit::options::set_for_test("magit-log-select-show-usage = \"echo-area\"\n");
    t.keys(" mRi");
    magit_settle(&mut t);
    assert!(
        !t.s.ed.buf.line(0).contains("Type .") && t.msg().contains("Type ."),
        "echo-area must omit header row and show echo message (line0={:?}, msg={:?})",
        t.s.ed.buf.line(0),
        t.msg()
    );
    t.keys("q");
    crate::magit::options::set_for_test("magit-log-select-show-usage = \"header-line\"\n");
    t.keys(" mRi");
    magit_settle(&mut t);
    assert!(
        t.s.ed.buf.line(0).contains("Type .") && !t.msg().contains("Type ."),
        "header-line must show header row and not echo message (line0={:?}, msg={:?})",
        t.s.ed.buf.line(0),
        t.msg()
    );
    t.keys("q");
}
