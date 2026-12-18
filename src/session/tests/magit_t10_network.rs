//! Magit acceptance scenarios, roadmap track 10 (docs/magit-roadmap.md).
#![allow(unused_imports)]
use super::*;
use std::process::Command;

struct T10OptionsGuard;
impl Drop for T10OptionsGuard {
    fn drop(&mut self) {
        crate::magit::options::set_for_test("");
    }
}

fn t10_git(dir: &Path, args: &[&str]) -> String {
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

fn t10_setup(file: &str, body: &str) -> (T, crate::magit::repo::Repo, tempfile::TempDir) {
    let t = T::open(Some(file), Some(body));
    magit_repo(&t);
    let repo = crate::magit::repo::Repo::discover(t.dir.path()).unwrap();
    repo.read(&["config", "user.name", "Fred"]).unwrap();
    repo.read(&["config", "user.email", "fred@example.test"])
        .unwrap();
    repo.stage_file(Path::new(file)).unwrap();
    repo.read(&["commit", "-qm", "base commit"]).unwrap();
    let bare = tempfile::tempdir().unwrap();
    t10_git(bare.path(), &["init", "--bare", "-q", "-b", "main"]);
    t10_git(
        t.dir.path(),
        &["remote", "add", "origin", bare.path().to_str().unwrap()],
    );
    (t, repo, bare)
}

fn t10_ask(t: &mut T, cmd: &str, answers: &[&str]) {
    t.keys(cmd);
    magit_settle(t);
    for ans in answers {
        t.keys(&format!("{ans}<Enter>"));
        magit_settle(t);
    }
}

/// Run `pending_git` (and any chained `After::Git` follow-up) via real `git`, then call `finish_git`.
/// Asserts every Git command succeeds cleanly.
fn t10_run_pending_git(t: &mut T) -> Vec<Vec<String>> {
    let mut ran = vec![];
    while let Some(inv) = t.s.pending_git.take() {
        let argv: Vec<String> = inv
            .args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let res = inv.repo.run(&inv.args, inv.input.as_deref()).map(|_| ());
        assert!(res.is_ok(), "git {argv:?} failed: {res:?}");
        t.s.finish_git(inv, res);
        magit_settle(t);
        ran.push(argv);
    }
    ran
}

fn t10_is_err(t: &T) -> bool {
    t.s.ed.msg.as_ref().is_some_and(|m| m.1)
}

fn t10_open_dir(dir: tempfile::TempDir, file: &str) -> T {
    let path = dir.path().join(file);
    let (s, _) = Session::open(Some(path), &Config::default(), &dir.path().join("swap")).unwrap();
    T { dir, s }
}

fn t10_menu_rows(t: &T) -> Vec<String> {
    match &t.s.ed.mode {
        Mode::Pick(p) => p.rows.iter().map(|r| r.text.clone()).collect(),
        other => panic!("expected Magit menu picker, got {other:?}"),
    }
}

#[test]
fn magit_t10_remote_lifecycle_and_configure() {
    let _opts = T10OptionsGuard;
    let (mut t, repo, bare) = t10_setup("f.txt", "base\n");
    t10_git(t.dir.path(), &["push", "-q", "-u", "origin", "main"]);
    let bare2 = tempfile::tempdir().unwrap();
    t10_git(bare2.path(), &["init", "--bare", "-q", "-b", "main"]);
    let bare2_url = bare2.path().to_str().unwrap().to_owned();
    let bare3 = tempfile::tempdir().unwrap();
    t10_git(bare3.path(), &["init", "--bare", "-q", "-b", "main"]);
    let bare3_url = bare3.path().to_str().unwrap().to_owned();

    // 1. Open `magit-remote` (`Space m M` -> `'O'`) with `magit-remote-direct-configure = true` (default).
    t.keys(" mM");
    assert_eq!(t.s.ed.magit_menu, Some('O'));
    // Default `-f` argument is active; toggling `-f` turns it off and back on.
    assert!(crate::magit::menu_arguments(&t.s.ed, 'O').contains(&"-f".to_owned()));
    let rows = t10_menu_rows(&t);
    assert!(
        rows.iter().any(|r| r.contains("remote.origin.url")),
        "direct configure substitutes <remote> with origin: {rows:?}"
    );
    t.keys("-f");
    assert!(!crate::magit::menu_arguments(&t.s.ed, 'O').contains(&"-f".to_owned()));
    t.keys("-f");
    assert!(crate::magit::menu_arguments(&t.s.ed, 'O').contains(&"-f".to_owned()));

    // 2. `magit-remote-add` (`a`) with `magit-remote-add-set-remote.pushDefault = "ask-if-unset"` (default) + `-f`.
    t.keys("a");
    magit_settle(&mut t);
    t.keys("fork<Enter>");
    magit_settle(&mut t);
    t.keys(&format!("{bare2_url}<Enter>"));
    magit_settle(&mut t);
    // Should prompt to set `remote.pushDefault` because it is unset.
    assert!(
        matches!(t.s.ed.mode, Mode::Command(ref cl) if cl.prompt.contains("remote.pushDefault")),
        "expected pushDefault prompt, got {:?}",
        t.s.ed.mode
    );
    t.keys("y<Enter>");
    magit_settle(&mut t);
    let ran = t10_run_pending_git(&mut t);
    assert_eq!(ran, vec![vec!["fetch", "--", "fork"]]);
    assert!(
        !t10_is_err(&t),
        "adding empty remote with -f must not error"
    );
    assert_eq!(
        t10_git(t.dir.path(), &["config", "--local", "remote.pushDefault"]).trim(),
        "fork"
    );

    // 3. `magit-remote-add-set-remote.pushDefault = false`, `"auto"` (string, when unset), and `"ask"`.
    crate::magit::options::set_for_test(r#""magit-remote-add-set-remote.pushDefault" = false"#);
    t10_ask(&mut t, " mM-fa", &["extra", &bare3_url]);
    assert!(t.s.pending_git.is_none(), "-f was toggled off");
    assert_eq!(
        t10_git(t.dir.path(), &["config", "--local", "remote.pushDefault"]).trim(),
        "fork",
        "false must not overwrite remote.pushDefault"
    );

    t10_git(
        t.dir.path(),
        &["config", "--local", "--unset", "remote.pushDefault"],
    );
    crate::magit::options::set_for_test(r#""magit-remote-add-set-remote.pushDefault" = "auto""#);
    t10_ask(&mut t, " mM-fa", &["auto", &bare3_url]);
    assert_eq!(
        t10_git(t.dir.path(), &["config", "--local", "remote.pushDefault"]).trim(),
        "auto",
        "string value matching remote name must set remote.pushDefault when unset"
    );

    crate::magit::options::set_for_test(r#""magit-remote-add-set-remote.pushDefault" = "ask""#);
    t10_ask(&mut t, " mM-fa", &["asked", &bare3_url, "y"]);
    assert_eq!(
        t10_git(t.dir.path(), &["config", "--local", "remote.pushDefault"]).trim(),
        "asked",
        "ask must prompt even when pushDefault is already set"
    );
    crate::magit::options::set_for_test("");

    // Clean up extra test remotes via `magit-remote-remove` (`x`) and verify error on nonexistent.
    t10_ask(&mut t, " mMx", &["nonexistent"]);
    assert!(t10_is_err(&t), "removing unknown remote must error");
    for rem in ["extra", "auto", "asked"] {
        t10_ask(&mut t, " mMx", &[rem]);
    }
    assert!(
        repo.read(&["config", "--local", "remote.pushDefault"])
            .is_err(),
        "removing asked must clean up local remote.pushDefault"
    );

    // 4. Two-step `magit-remote-rename` (`r`): rejects nonexistent remote BEFORE asking new name.
    t10_ask(&mut t, " mMr", &["ghost"]);
    assert!(
        t10_is_err(&t),
        "rename of unknown remote must fail at step 1"
    );
    t10_git(
        t.dir.path(),
        &["config", "--local", "branch.main.pushRemote", "fork"],
    );
    t10_git(
        t.dir.path(),
        &["config", "--local", "remote.pushDefault", "fork"],
    );
    t10_ask(&mut t, " mMr", &["fork", "upstream"]);
    assert_eq!(
        t10_git(
            t.dir.path(),
            &["config", "--local", "branch.main.pushRemote"]
        )
        .trim(),
        "upstream"
    );
    assert_eq!(
        t10_git(t.dir.path(), &["config", "--local", "remote.pushDefault"]).trim(),
        "upstream"
    );

    // 5. `magit-remote-set-head` (auto & `C-u` explicit branch) and `magit-remote-unset-head`.
    t.keys(":Magit magit-remote-set-head<Enter>");
    magit_settle(&mut t);
    t.keys("origin<Enter>");
    magit_settle(&mut t);
    let ran = t10_run_pending_git(&mut t);
    assert_eq!(
        ran,
        vec![vec!["remote", "set-head", "--auto", "--", "origin"]]
    );
    assert_eq!(
        t10_git(t.dir.path(), &["symbolic-ref", "refs/remotes/origin/HEAD"]).trim(),
        "refs/remotes/origin/main"
    );
    t.keys(":Magit magit-remote-unset-head<Enter>");
    magit_settle(&mut t);
    t.keys("origin<Enter>");
    magit_settle(&mut t);
    let ran = t10_run_pending_git(&mut t);
    assert_eq!(
        ran,
        vec![vec!["remote", "set-head", "--delete", "--", "origin"]]
    );
    assert!(
        repo.read(&["symbolic-ref", "refs/remotes/origin/HEAD"])
            .is_err()
    );
    // `C-u` (`:Magit! magit-remote-set-head`) prompts for remote, then explicit branch!
    t.keys(":Magit! magit-remote-set-head<Enter>");
    magit_settle(&mut t);
    t.keys("origin<Enter>");
    magit_settle(&mut t);
    t.keys("main<Enter>");
    magit_settle(&mut t);
    let ran = t10_run_pending_git(&mut t);
    assert_eq!(
        ran,
        vec![vec!["remote", "set-head", "--", "origin", "main"]]
    );

    // 6. `magit-remote-prune` (`p`) deletes stale remote-tracking branch.
    t10_git(
        t.dir.path(),
        &["update-ref", "refs/remotes/origin/stale", "HEAD"],
    );
    t10_ask(&mut t, " mMp", &["origin"]);
    let ran = t10_run_pending_git(&mut t);
    assert_eq!(ran, vec![vec!["remote", "prune", "--", "origin"]]);
    assert!(
        repo.read(&["show-ref", "--verify", "-q", "refs/remotes/origin/stale"])
            .is_err()
    );

    // 7. `magit-remote-prune-refspecs` (`P`): partial stale refspec + preserves `origin/HEAD`!
    t10_git(
        t.dir.path(),
        &[
            "config",
            "--add",
            "remote.origin.fetch",
            "+refs/heads/gone:refs/remotes/origin/gone",
        ],
    );
    t10_git(
        t.dir.path(),
        &["update-ref", "refs/remotes/origin/gone", "HEAD"],
    );
    t10_ask(&mut t, " mMP", &["origin", "y"]);
    assert!(
        repo.read(&["show-ref", "--verify", "-q", "refs/remotes/origin/gone"])
            .is_err(),
        "stale refspec tracking ref must be deleted"
    );
    assert!(
        repo.read(&["symbolic-ref", "refs/remotes/origin/HEAD"])
            .is_ok(),
        "refs/remotes/origin/HEAD must be preserved"
    );
    // All-stale refspecs path: `[d]efault` resets to default fetch refspec!
    t10_git(
        t.dir.path(),
        &[
            "config",
            "--replace-all",
            "remote.origin.fetch",
            "+refs/heads/onlygone:refs/remotes/origin/onlygone",
        ],
    );
    t10_ask(&mut t, " mMP", &["origin", "d"]);
    assert_eq!(
        t10_git(
            t.dir.path(),
            &["config", "--get-all", "remote.origin.fetch"]
        )
        .trim(),
        "+refs/heads/*:refs/remotes/origin/*"
    );

    // 8. `magit-remote-direct-configure = false`, `magit-remote-configure` (`'e'`), and all 6 remote vars!
    crate::magit::options::set_for_test("magit-remote-direct-configure = false");
    t.keys(" mM");
    let rows = t10_menu_rows(&t);
    assert!(
        !rows.iter().any(|r| r.contains("remote.origin.url")),
        "direct-configure=false must omit remote vars from 'O': {rows:?}"
    );
    // Pressing `C` with direct-configure=false opens `'e'` directly for current remote (`origin`).
    t.keys("C");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit_menu, Some('e'));
    assert_eq!(t.s.ed.magit_remote_scope.as_deref(), Some("origin"));
    let e_rows = t10_menu_rows(&t);
    assert!(
        e_rows.iter().any(|r| r.contains("remote.origin.url")),
        "configure menu replaces <remote>: {e_rows:?}"
    );
    // Toggle `O` (tagOpt) -> `:transient t` reopens `'e'` with live `*--no-tags*`!
    t.keys("O");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit_menu, Some('e'), "tagOpt must reopen 'e'");
    assert_eq!(
        t10_git(t.dir.path(), &["config", "--local", "remote.origin.tagOpt"]).trim(),
        "--no-tags"
    );
    assert!(
        t10_menu_rows(&t).iter().any(|r| r.contains("*--no-tags*")),
        "live label updated in reopened 'e'"
    );
    // Toggle `h` (followRemoteHEAD) -> `:transient t` reopens `'e'` with `*create*`!
    t.keys("h");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit_menu, Some('e'));
    assert_eq!(
        t10_git(
            t.dir.path(),
            &["config", "--local", "remote.origin.followRemoteHEAD"]
        )
        .trim(),
        "create"
    );
    // `C-u h` reads explicit value (e.g., `warn`)!
    t.keys("<C-u>h");
    magit_settle(&mut t);
    t.keys("warn<Enter>");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit_menu, Some('e'));
    assert_eq!(
        t10_git(
            t.dir.path(),
            &["config", "--local", "remote.origin.followRemoteHEAD"]
        )
        .trim(),
        "warn"
    );
    // Multi-value `s` (`pushurl`), `S` (`push`), `U` (`fetch`), `u` (`url`) all reopen `'e'`!
    t.keys("s");
    magit_settle(&mut t);
    t.keys(&format!("{bare2_url}, {bare3_url}<Enter>"));
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit_menu, Some('e'));
    let pushurls: Vec<String> = t10_git(
        t.dir.path(),
        &["config", "--local", "--get-all", "remote.origin.pushurl"],
    )
    .lines()
    .map(str::to_owned)
    .collect();
    assert_eq!(pushurls, vec![bare2_url.clone(), bare3_url.clone()]);
    t.keys("S");
    magit_settle(&mut t);
    t.keys("refs/heads/main:refs/heads/main<Enter>");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit_menu, Some('e'));
    assert_eq!(
        t10_git(t.dir.path(), &["config", "--local", "remote.origin.push"]).trim(),
        "refs/heads/main:refs/heads/main"
    );
    t.keys("U");
    magit_settle(&mut t);
    t.keys("+refs/heads/*:refs/remotes/origin/*<Enter>");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit_menu, Some('e'));
    t.keys("u");
    magit_settle(&mut t);
    t.keys(&format!("{}<Enter>", bare.path().to_str().unwrap()));
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit_menu, Some('e'));
    t.keys("<Esc>");

    // With `magit-remote-direct-configure = true` (default), `O C` prompts for remote scope (`upstream`)!
    crate::magit::options::set_for_test("");
    t10_ask(&mut t, " mMC", &["upstream"]);
    assert_eq!(t.s.ed.magit_menu, Some('e'));
    assert_eq!(t.s.ed.magit_remote_scope.as_deref(), Some("upstream"));
    t.keys("<Esc>");
    // `:Magit! magit-remote-configure` (`C-u`) also prompts for remote scope!
    t10_ask(
        &mut t,
        ":Magit! magit-remote-configure<Enter>",
        &["upstream"],
    );
    assert_eq!(t.s.ed.magit_menu, Some('e'));
    assert_eq!(t.s.ed.magit_remote_scope.as_deref(), Some("upstream"));
    t.keys("<Esc>");

    // 9. `magit-update-default-branch` (`O du`): honors `magit.primaryRemote`, fetches & updates `main` -> `trunk`!
    t10_git(
        t.dir.path(),
        &["config", "--local", "magit.primaryRemote", "origin"],
    );
    t10_git(bare.path(), &["branch", "-m", "main", "trunk"]);
    t10_git(bare.path(), &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
    t10_ask(&mut t, " mMdu", &["y"]);
    assert_eq!(
        t10_git(t.dir.path(), &["symbolic-ref", "--short", "HEAD"]).trim(),
        "trunk"
    );

    // 10. `magit-remote-unshallow` (`O z`): slow-confirm `(yes or no)` rejects `y`, accepts `yes`!
    let shallow_dir = tempfile::tempdir().unwrap();
    let bare_url_file = format!("file://{}", bare.path().to_str().unwrap());
    t10_git(
        shallow_dir.path(),
        &["clone", "--depth=1", "--single-branch", &bare_url_file, "."],
    );
    let mut ts = t10_open_dir(shallow_dir, "f.txt");
    // First reject with `"y"` -> slow confirm treats `"y"` as `"no"` (keeps single-branch refspec).
    t10_ask(&mut ts, " mM<C-x>l7<Enter>z", &["y"]);
    let ran = t10_run_pending_git(&mut ts);
    assert_eq!(ran, vec![vec!["fetch", "--unshallow", "--", "origin"]]);
    assert!(
        t10_git(
            ts.dir.path(),
            &["config", "--get-all", "remote.origin.fetch"]
        )
        .contains("refs/heads/trunk"),
        "slow-confirm must not rewrite refspec on bare 'y'"
    );
    // Re-create a fresh shallow clone and confirm with `"yes"` -> rewrites refspec to wildcard!
    let shallow_dir2 = tempfile::tempdir().unwrap();
    t10_git(
        shallow_dir2.path(),
        &["clone", "--depth=1", "--single-branch", &bare_url_file, "."],
    );
    let mut ts2 = t10_open_dir(shallow_dir2, "f.txt");
    t10_ask(&mut ts2, " mM<C-x>l7<Enter>z", &["yes"]);
    let ran = t10_run_pending_git(&mut ts2);
    assert_eq!(ran, vec![vec!["fetch", "--unshallow", "--", "origin"]]);
    assert_eq!(
        t10_git(
            ts2.dir.path(),
            &["config", "--get-all", "remote.origin.fetch"]
        )
        .trim(),
        "+refs/heads/*:refs/remotes/origin/*"
    );
}

#[test]
fn magit_t10_fetch_and_modules() {
    let _opts = T10OptionsGuard;
    let (mut t, repo, bare) = t10_setup("f.txt", "base\n");
    t10_git(t.dir.path(), &["push", "-q", "-u", "origin", "main"]);
    let bare2 = tempfile::tempdir().unwrap();
    t10_git(bare2.path(), &["init", "--bare", "-q", "-b", "main"]);
    t10_git(
        t.dir.path(),
        &["remote", "add", "fork", bare2.path().to_str().unwrap()],
    );
    t10_git(t.dir.path(), &["push", "-q", "fork", "main"]);

    // 1. Open `magit-fetch` (`Space m f` -> `'f'`): dynamic descriptions for `p` and `u`.
    t.keys(" mf");
    assert_eq!(t.s.ed.magit_menu, Some('f'));
    let f_rows = t10_menu_rows(&t);
    assert!(
        f_rows
            .iter()
            .any(|r| r.contains("branch.main.pushRemote, setting that")),
        "dynamic fetch p desc: {f_rows:?}"
    );
    assert!(
        f_rows.iter().any(|r| r.contains("Fetch from: u  origin")),
        "dynamic fetch u desc: {f_rows:?}"
    );
    // Toggle all 4 `'f'` infixes: `-p`, `-t`, `-F`, `-u` (level 7).
    t.keys("<C-x>l7<Enter>-p-t-F-u");
    let f_args = crate::magit::menu_arguments(&t.s.ed, 'f');
    for want in ["--prune", "--tags", "--force", "--unshallow"] {
        assert!(
            f_args.contains(&want.to_owned()),
            "missing {want}: {f_args:?}"
        );
    }
    // Untoggle `-u` (repo isn't shallow) and run `u` (`magit-fetch-from-upstream`).
    t.keys("-uu");
    magit_settle(&mut t);
    let ran = t10_run_pending_git(&mut t);
    assert_eq!(ran.len(), 1);
    assert_eq!(ran[0][0], "fetch");
    assert_eq!(ran[0][1], "origin");
    assert!(ran[0].contains(&"--prune".to_owned()));
    assert!(ran[0].contains(&"--tags".to_owned()));
    assert!(ran[0].contains(&"--force".to_owned()));

    // 2. `magit-fetch-from-pushremote` (`f p`) with `magit-prefer-push-default = false` then `true` + `C-u` reconfigure!
    t10_ask(&mut t, " mfp", &["fork"]);
    let ran = t10_run_pending_git(&mut t);
    assert_eq!(ran, vec![vec!["fetch", "fork"]]);
    assert_eq!(
        t10_git(
            t.dir.path(),
            &["config", "--local", "branch.main.pushRemote"]
        )
        .trim(),
        "fork"
    );
    // `C-u p` reconfigures with `magit-prefer-push-default = true` -> sets `remote.pushDefault`!
    crate::magit::options::set_for_test("magit-prefer-push-default = true");
    t10_ask(&mut t, " mf<C-u>p", &["origin"]);
    let ran = t10_run_pending_git(&mut t);
    assert_eq!(ran, vec![vec!["fetch", "origin"]]);
    assert_eq!(
        t10_git(t.dir.path(), &["config", "--local", "remote.pushDefault"]).trim(),
        "origin"
    );
    crate::magit::options::set_for_test("");

    // 3. `magit-fetch-other` (`e`), `magit-fetch-all` (`a`), `magit-fetch-branch` (`o`), `magit-fetch-refspec` (`r`).
    t10_ask(&mut t, " mfe", &["fork"]);
    assert_eq!(t10_run_pending_git(&mut t), vec![vec!["fetch", "fork"]]);
    t10_ask(&mut t, " mfe", &["nope"]);
    assert!(t10_is_err(&t), "unknown remote must error");

    t.keys(" mfa");
    magit_settle(&mut t);
    assert_eq!(t10_run_pending_git(&mut t), vec![vec!["fetch", "--all"]]);

    t10_ask(&mut t, " mfo", &["origin", "main"]);
    assert_eq!(
        t10_run_pending_git(&mut t),
        vec![vec!["fetch", "origin", "main"]]
    );

    t10_ask(&mut t, " mfr", &["origin", "refs/heads/main"]);
    assert_eq!(
        t10_run_pending_git(&mut t),
        vec![vec!["fetch", "origin", "refs/heads/main"]]
    );

    // 4. `magit-fetch-all-prune` & `magit-fetch-all-no-prune`.
    t.keys(":Magit magit-fetch-all-prune<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t10_run_pending_git(&mut t),
        vec![vec!["remote", "update", "--prune"]]
    );
    t.keys(":Magit magit-fetch-all-no-prune<Enter>");
    magit_settle(&mut t);
    assert_eq!(t10_run_pending_git(&mut t), vec![vec!["remote", "update"]]);

    // 5. `magit-fetch-modules`: plain `f m` runs directly with default `Z` args (`--jobs=4 --verbose`),
    //    `C-u m` opens `'Z'` transient; `-j` validates positive int; `-v` toggles `--verbose`!
    t.keys(" mfm");
    magit_settle(&mut t);
    let ran = t10_run_pending_git(&mut t);
    assert_eq!(
        ran,
        vec![vec![
            "fetch",
            "--recurse-submodules",
            "--verbose",
            "--jobs=4"
        ]]
    );
    t.keys(" mf<C-u>m");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.magit_menu,
        Some('Z'),
        "C-u m must open 'Z' transient"
    );
    // Unset `-j` (was `--jobs=4`), then try invalid `0`, then set `2`, and toggle `-v` off & back on.
    t.keys("-j-j0<Enter>");
    assert!(t10_is_err(&t), "--jobs=0 must be rejected");
    t.keys("-j2<Enter>-v-vm");
    magit_settle(&mut t);
    let ran = t10_run_pending_git(&mut t);
    assert_eq!(
        ran,
        vec![vec![
            "fetch",
            "--recurse-submodules",
            "--jobs=2",
            "--verbose"
        ]]
    );

    // 6. Unnamed URL upstream in `magit-fetch-from-upstream`, and no-remotes guard in `magit-fetch-modules` + hidden `u`!
    let bare_url = bare.path().to_str().unwrap().to_owned();
    t10_git(t.dir.path(), &["remote", "remove", "origin"]);
    t10_git(t.dir.path(), &["remote", "remove", "fork"]);
    // With 0 remotes, `magit-fetch-modules` errors and `f u` is hidden!
    t.keys(" mfm");
    magit_settle(&mut t);
    assert!(t10_is_err(&t), "fetch-modules without remotes must error");
    t.keys(" mf");
    assert!(
        !t10_menu_rows(&t).iter().any(|r| r.contains(": u  ")),
        "u hidden when no current remote"
    );
    t.keys("<Esc>");
    // Configure unnamed URL upstream and verify `f u` fetches it!
    repo.read(&["config", "branch.main.remote", &bare_url])
        .unwrap();
    repo.read(&["config", "branch.main.merge", "refs/heads/main"])
        .unwrap();
    t.keys(" mfu");
    magit_settle(&mut t);
    assert_eq!(t10_run_pending_git(&mut t), vec![vec!["fetch", &bare_url]]);
}

#[test]
fn magit_t10_pull_workflows_and_options() {
    let _opts = T10OptionsGuard;
    let (mut t, repo, bare) = t10_setup("f.txt", "base\n");
    t10_git(t.dir.path(), &["push", "-q", "-u", "origin", "main"]);
    let bare2 = tempfile::tempdir().unwrap();
    t10_git(bare2.path(), &["init", "--bare", "-q", "-b", "main"]);
    t10_git(
        t.dir.path(),
        &["remote", "add", "fork", bare2.path().to_str().unwrap()],
    );
    t10_git(t.dir.path(), &["push", "-q", "fork", "main"]);

    // Advance `origin/main` from a sibling clone so pulls have real commits to integrate.
    let other = tempfile::tempdir().unwrap();
    t10_git(
        other.path(),
        &["clone", "-q", bare.path().to_str().unwrap(), "."],
    );
    t10_git(other.path(), &["config", "user.name", "Other"]);
    t10_git(
        other.path(),
        &["config", "user.email", "other@example.test"],
    );
    fs::write(other.path().join("f.txt"), "remote1\n").unwrap();
    t10_git(other.path(), &["add", "f.txt"]);
    t10_git(other.path(), &["commit", "-qm", "remote 1"]);
    t10_git(other.path(), &["push", "-q", "origin", "main"]);

    // 1. `magit-pull` (`Space m P` -> `'P'`): default `magit-pull-or-fetch = false` hides `f/F/o/s/m`.
    t.keys(" mP");
    assert_eq!(t.s.ed.magit_menu, Some('P'));
    let p_rows = t10_menu_rows(&t);
    assert!(
        p_rows.iter().any(|r| r.starts_with("Arguments:")),
        "default heading is Arguments: {p_rows:?}"
    );
    assert!(
        p_rows.iter().any(|r| r.starts_with("Pull into main from:")),
        "dynamic pull group heading: {p_rows:?}"
    );
    assert!(
        p_rows
            .iter()
            .any(|r| r == "Pull into main from: u  origin/main"),
        "dynamic upstream desc without bogus config suffix: {p_rows:?}"
    );
    assert!(
        !p_rows.iter().any(|r| r.starts_with("Fetch")),
        "fetch suffixes hidden when magit-pull-or-fetch = false: {p_rows:?}"
    );
    // Toggle `r` (`branch.main.rebase`) -> `:transient t` reopens `'P'` with refreshed live label!
    t.keys("r");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.magit_menu,
        Some('P'),
        "branch.rebase must reopen 'P'"
    );
    assert_eq!(
        t10_git(t.dir.path(), &["config", "--local", "branch.main.rebase"]).trim(),
        "true"
    );
    // Exercise all 4 `'P'` infixes: `-f` (`--ff-only`), `-r` (`--rebase=`, incompatible with `-f`), `-F` (`--force`), `-A` (`--autostash` lvl 7).
    t.keys("<C-x>l7<Enter>-f");
    assert!(crate::magit::menu_arguments(&t.s.ed, 'P').contains(&"--ff-only".to_owned()));
    t.keys("-r");
    let args = crate::magit::menu_arguments(&t.s.ed, 'P');
    assert!(args.contains(&"--rebase=true".to_owned()), "{args:?}");
    assert!(
        !args.contains(&"--ff-only".to_owned()),
        "--rebase=true clears --ff-only"
    );
    t.keys("-F-A");
    let args = crate::magit::menu_arguments(&t.s.ed, 'P');
    assert!(args.contains(&"--force".to_owned()), "{args:?}");
    assert!(args.contains(&"--autostash".to_owned()), "{args:?}");
    // Run `u` (`magit-pull-from-upstream`) and verify `editor: true` + real commit pulled!
    t.keys("u");
    magit_settle(&mut t);
    assert!(
        t.s.pending_git.as_ref().is_some_and(|inv| inv.editor),
        "pull must set editor: true"
    );
    let ran = t10_run_pending_git(&mut t);
    assert_eq!(ran.len(), 1);
    assert_eq!(ran[0][0], "pull");
    assert!(ran[0].contains(&"--autostash".to_owned()));
    assert!(ran[0].contains(&"--force".to_owned()));
    assert!(ran[0].contains(&"--rebase=true".to_owned()));
    assert_eq!(
        fs::read_to_string(t.dir.path().join("f.txt")).unwrap(),
        "remote1\n"
    );

    // 2. `magit-pull-or-fetch = true`: shows `Pull arguments` + `f`, `F`, `o`, `s`, `m` in `'P'`!
    crate::magit::options::set_for_test("magit-pull-or-fetch = true");
    t.keys(" mP");
    let pf_rows = t10_menu_rows(&t);
    assert!(
        pf_rows.iter().any(|r| r.starts_with("Pull arguments:")),
        "heading switches to Pull arguments: {pf_rows:?}"
    );
    for key in ["f", "F", "o", "s", "m"] {
        assert!(
            pf_rows
                .iter()
                .any(|r| r.starts_with("Fetch") && r.contains(&format!(": {key}  "))),
            "missing fetch suffix {key} in 'P': {pf_rows:?}"
        );
    }
    t.keys("<Esc>");
    crate::magit::options::set_for_test("");

    // 3. `magit-pull-from-pushremote` (`P p`) + `C-u` reconfigure, and `magit-pull-branch` (`P e`).
    t10_ask(&mut t, " mPp", &["fork"]);
    assert!(t.s.pending_git.as_ref().is_some_and(|inv| inv.editor));
    let ran = t10_run_pending_git(&mut t);
    assert_eq!(ran, vec![vec!["pull", "fork", "main"]]);
    assert_eq!(
        t10_git(
            t.dir.path(),
            &["config", "--local", "branch.main.pushRemote"]
        )
        .trim(),
        "fork"
    );
    // `C-u p` reconfigures pushRemote to `origin`!
    t10_ask(&mut t, " mP<C-u>p", &["origin"]);
    assert_eq!(
        t10_run_pending_git(&mut t),
        vec![vec!["pull", "origin", "main"]]
    );
    // `magit-pull-branch` (`P e`) pulls from `fork/main`.
    t10_ask(&mut t, " mPe", &["fork/main"]);
    assert!(t.s.pending_git.as_ref().is_some_and(|inv| inv.editor));
    assert_eq!(
        t10_run_pending_git(&mut t),
        vec![vec!["pull", "fork", "main"]]
    );

    // 4. `magit-pull-into-upstream` (`P U`, level 7): `work -> main -> origin/main` updates `main` in background!
    t10_git(
        t.dir.path(),
        &["checkout", "-qb", "work", "--track", "main"],
    );
    fs::write(other.path().join("f.txt"), "remote2\n").unwrap();
    t10_git(other.path(), &["add", "f.txt"]);
    t10_git(other.path(), &["commit", "-qm", "remote 2"]);
    t10_git(other.path(), &["push", "-q", "origin", "main"]);
    let want_sha = t10_git(other.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    t.keys(" mP<C-x>l7<Enter>");
    let u_rows = t10_menu_rows(&t);
    assert!(
        u_rows
            .iter()
            .any(|r| r.contains("Pull into main from: U  origin/main")),
        "dynamic U heading & desc: {u_rows:?}"
    );
    t.keys("U");
    magit_settle(&mut t);
    let ran = t10_run_pending_git(&mut t);
    assert_eq!(ran.len(), 2, "expected fetch + update-ref: {ran:?}");
    assert_eq!(ran[0], ["fetch", "origin", "refs/heads/main"]);
    assert_eq!(ran[1], ["update-ref", "refs/heads/main", "FETCH_HEAD"]);
    assert_eq!(
        t10_git(t.dir.path(), &["rev-parse", "main"]).trim(),
        want_sha
    );
    assert_eq!(repo.current_branch().unwrap(), "work");

    // 5. Detached HEAD in `'P'`: hides `p`, `u`, `r`, `U` and shows `"Pull from"`!
    t10_git(t.dir.path(), &["checkout", "-q", "--detach", "HEAD"]);
    t.keys(" mP");
    let det_rows = t10_menu_rows(&t);
    assert!(
        det_rows.iter().any(|r| r.starts_with("Pull from:")),
        "detached heading is Pull from: {det_rows:?}"
    );
    for hidden in [": p  ", ": u  ", ": r  ", ": U  "] {
        assert!(
            !det_rows.iter().any(|r| r.contains(hidden)),
            "{hidden} must be hidden on detached HEAD: {det_rows:?}"
        );
    }
    t.keys("<Esc>");
}

#[test]
fn magit_t10_push_workflows_and_options() {
    let _opts = T10OptionsGuard;
    let (mut t, repo, bare) = t10_setup("f.txt", "base\n");
    let bare2 = tempfile::tempdir().unwrap();
    t10_git(bare2.path(), &["init", "--bare", "-q", "-b", "main"]);
    t10_git(
        t.dir.path(),
        &["remote", "add", "fork", bare2.path().to_str().unwrap()],
    );
    t10_git(t.dir.path(), &["tag", "-a", "v1.0", "-m", "release 1.0"]);
    t10_git(t.dir.path(), &["notes", "add", "-m", "note text", "HEAD"]);

    // 1. Open `magit-push` (`Space m p` -> `'p'`): exercise all 8 infixes + `magit-push-options` + multi-value `-o`!
    crate::magit::options::set_for_test(
        r#"magit-push-options = ["ci.skip", "merge_request.create"]"#,
    );
    t.keys(" mp");
    assert_eq!(t.s.ed.magit_menu, Some('p'));
    let p_rows = t10_menu_rows(&t);
    assert!(
        p_rows.iter().any(|r| r.starts_with("Push main to:")),
        "dynamic push heading: {p_rows:?}"
    );
    // Raise level to 7 so `-u`, `-o`, and `n` are visible, then toggle all switches and read multi-value `-o`!
    t.keys("<C-x>l7<Enter>-f-F-h-n-u-T-t-o");
    assert!(
        matches!(t.s.ed.mode, Mode::Command(ref cl) if cl.prompt.contains("merge_request.create")),
        "push-option prompt must show custom magit-push-options: {:?}",
        t.s.ed.mode
    );
    t.keys("ci.skip, merge_request.create<Enter>");
    let p_args = crate::magit::menu_arguments(&t.s.ed, 'p');
    for want in [
        "--force-with-lease",
        "--force",
        "--no-verify",
        "--dry-run",
        "--set-upstream",
        "--tags",
        "--follow-tags",
        "--push-option=ci.skip",
        "--push-option=merge_request.create",
    ] {
        assert!(
            p_args.contains(&want.to_owned()),
            "missing {want}: {p_args:?}"
        );
    }
    t.keys("<Esc>");
    crate::magit::options::set_for_test("");

    // 2. `magit-push-current-to-pushremote` (`p p`) with `magit-confirm 'set-and-push` (enabled by clearing `magit-no-confirm`)!
    crate::magit::options::set_for_test("magit-no-confirm = []");
    // Abort on `n`:
    t10_ask(&mut t, " mpp", &["origin", "n"]);
    assert!(
        t.s.pending_git.is_none(),
        "aborting set-and-push must not push"
    );
    assert!(
        repo.read(&["config", "--local", "branch.main.pushRemote"])
            .is_err(),
        "aborting set-and-push must not write pushRemote"
    );
    // Confirm on `y`:
    t10_ask(&mut t, " mpp", &["origin", "y"]);
    let ran = t10_run_pending_git(&mut t);
    assert_eq!(
        ran,
        vec![vec![
            "push",
            "-v",
            "origin",
            "refs/heads/main:refs/heads/main"
        ]]
    );
    assert_eq!(
        t10_git(
            t.dir.path(),
            &["config", "--local", "branch.main.pushRemote"]
        )
        .trim(),
        "origin"
    );
    assert_eq!(
        t10_git(bare.path(), &["rev-parse", "refs/heads/main"]).trim(),
        t10_git(t.dir.path(), &["rev-parse", "HEAD"]).trim()
    );
    crate::magit::options::set_for_test("");

    // 3. `magit-push-current-to-upstream` (`p u`) sets upstream & pushes; `C-u u` reconfigures!
    t10_ask(&mut t, " mpu", &["origin/main"]);
    let ran = t10_run_pending_git(&mut t);
    assert_eq!(
        ran,
        vec![vec![
            "push",
            "-v",
            "--set-upstream",
            "origin",
            "main:refs/heads/main"
        ]]
    );
    assert_eq!(
        t10_git(t.dir.path(), &["config", "--local", "branch.main.remote"]).trim(),
        "origin"
    );
    t10_ask(&mut t, " mp<C-u>u", &["fork/main"]);
    let ran = t10_run_pending_git(&mut t);
    assert_eq!(
        ran,
        vec![vec![
            "push",
            "-v",
            "--set-upstream",
            "fork",
            "main:refs/heads/main"
        ]]
    );

    // 4. `magit-push-current` (`p e`): rejects bare local branch, pushes to remote branch!
    t10_ask(&mut t, " mpe", &["main"]);
    assert!(t10_is_err(&t), "push-current must reject bare local branch");
    t10_ask(&mut t, " mpe", &["origin/alt"]);
    assert_eq!(
        t10_run_pending_git(&mut t),
        vec![vec!["push", "-v", "origin", "main:refs/heads/alt"]]
    );

    // 5. `magit-push-other` (`p o`): two-step prompt (source, then target with default)!
    t10_git(t.dir.path(), &["branch", "topic", "main"]);
    t10_ask(&mut t, " mpo", &["topic", "origin/topic"]);
    assert_eq!(
        t10_run_pending_git(&mut t),
        vec![vec!["push", "-v", "origin", "topic:refs/heads/topic"]]
    );

    // 6. `magit-push-refspecs` (`p r`), `magit-push-matching` (`p m`), `magit-push-tag` (`p T`), `magit-push-tags` (`p t`).
    t10_ask(&mut t, " mpr", &["origin", ":refs/heads/alt"]);
    assert_eq!(
        t10_run_pending_git(&mut t),
        vec![vec!["push", "-v", "origin", ":refs/heads/alt"]]
    );
    t10_ask(&mut t, " mpm", &["origin"]);
    assert_eq!(
        t10_run_pending_git(&mut t),
        vec![vec!["push", "-v", "origin", ":"]]
    );
    t10_ask(&mut t, " mpT", &["v1.0", "origin"]);
    assert_eq!(
        t10_run_pending_git(&mut t),
        vec![vec!["push", "origin", "v1.0"]]
    );
    t10_ask(&mut t, " mpt", &["origin"]);
    assert_eq!(
        t10_run_pending_git(&mut t),
        vec![vec!["push", "origin", "--tags"]]
    );

    // 7. `magit-push-notes-ref` (`p n`): passes `'p'` args (e.g. `-n` -> `--dry-run`) and defaults to `core.notesRef`!
    t10_ask(&mut t, " mp-nn", &["", "origin"]);
    assert_eq!(
        t10_run_pending_git(&mut t),
        vec![vec![
            "push",
            "-v",
            "--dry-run",
            "origin",
            "refs/notes/commits"
        ]]
    );

    // 8. `magit-push-implicitly` & `magit-push-to-remote` pass session-set `'p'` args!
    t.keys(" mp-n<C-x>s<Esc>");
    t.keys(":Magit magit-push-implicitly<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t10_run_pending_git(&mut t),
        vec![vec!["push", "-v", "--dry-run"]]
    );
    t10_ask(&mut t, ":Magit magit-push-to-remote<Enter>", &["origin"]);
    assert_eq!(
        t10_run_pending_git(&mut t),
        vec![vec!["push", "-v", "--dry-run", "origin"]]
    );

    // 9. Detached HEAD in `'p'`: hides `p`, `u`, `e` while keeping `o`, `r`, `m`, `T`, `t`, `n`!
    t10_git(t.dir.path(), &["checkout", "-q", "--detach", "HEAD"]);
    t.keys(" mp");
    let det_rows = t10_menu_rows(&t);
    for hidden in [": p  ", ": u  ", ": e  "] {
        assert!(
            !det_rows.iter().any(|r| r.contains(hidden)),
            "{hidden} must be hidden on detached HEAD: {det_rows:?}"
        );
    }
    assert!(det_rows.iter().any(|r| r.contains(": o  ")));
    t.keys("<Esc>");
}

#[test]
fn magit_t10_review_regressions() {
    let _opts = T10OptionsGuard;
    let (mut t, repo, bare) = t10_setup("f.txt", "base\n");
    t10_git(t.dir.path(), &["push", "-q", "-u", "origin", "main"]);
    let bare2 = tempfile::tempdir().unwrap();
    t10_git(bare2.path(), &["init", "--bare", "-q", "-b", "main"]);
    let bare2_url = bare2.path().to_str().unwrap().to_owned();
    t10_git(t.dir.path(), &["remote", "add", "fork", &bare2_url]);
    t10_git(t.dir.path(), &["push", "-q", "fork", "main"]);

    // 1. C1: `C-u O` (`remote.origin.tagOpt` read-var) accepts `--no-tags` and `--tags`!
    t10_ask(&mut t, " mMC", &["origin"]);
    assert_eq!(t.s.ed.magit_menu, Some('e'));
    t.keys("<C-u>O");
    magit_settle(&mut t);
    t.keys("--tags<Enter>");
    magit_settle(&mut t);
    assert!(
        !t10_is_err(&t),
        "C-u O must accept --tags: {:?}",
        t.s.ed.msg
    );
    assert_eq!(
        t10_git(t.dir.path(), &["config", "--local", "remote.origin.tagOpt"]).trim(),
        "--tags"
    );
    t.keys("<C-u>O");
    magit_settle(&mut t);
    t.keys("--no-tags<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t10_git(t.dir.path(), &["config", "--local", "remote.origin.tagOpt"]).trim(),
        "--no-tags"
    );
    t.keys("<Esc>");

    // 2. C2: One-shot transient toggles must NEVER leak into later direct `:Magit` calls or cross-menu suffixes!
    t10_git(
        t.dir.path(),
        &["config", "--local", "branch.main.pushRemote", "origin"],
    );
    t.keys(" mp-Fp");
    magit_settle(&mut t);
    let ran = t10_run_pending_git(&mut t);
    assert!(
        ran[0].contains(&"--force".to_owned()),
        "one-shot -F used: {ran:?}"
    );
    t.keys(":Magit magit-push-implicitly<Enter>");
    magit_settle(&mut t);
    let ran2 = t10_run_pending_git(&mut t);
    assert!(
        !ran2[0].contains(&"--force".to_owned()),
        "one-shot --force must NOT leak into subsequent magit-push-implicitly: {ran2:?}"
    );
    // One-shot `-j2` in `'Z'` must not leak into subsequent `Space m f m`!
    t.keys(" mf<C-u>m");
    magit_settle(&mut t);
    t.keys("-j-j2<Enter>m");
    magit_settle(&mut t);
    let ran_z1 = t10_run_pending_git(&mut t);
    assert!(ran_z1[0].contains(&"--jobs=2".to_owned()), "{ran_z1:?}");
    t.keys(" mfm");
    magit_settle(&mut t);
    let ran_z2 = t10_run_pending_git(&mut t);
    assert!(
        ran_z2[0].contains(&"--jobs=4".to_owned()),
        "subsequent f m must use default --jobs=4, not leaked --jobs=2: {ran_z2:?}"
    );
    // Toggling off `-f` in `'O'` for a one-shot add must not leak into later `:Magit magit-remote-add`!
    let bare3 = tempfile::tempdir().unwrap();
    t10_git(bare3.path(), &["init", "--bare", "-q", "-b", "main"]);
    let bare3_url = bare3.path().to_str().unwrap().to_owned();
    crate::magit::options::set_for_test(r#""magit-remote-add-set-remote.pushDefault" = false"#);
    t10_ask(&mut t, " mM-fa", &["tmp1", &bare3_url]);
    assert!(t.s.pending_git.is_none());
    t10_ask(
        &mut t,
        ":Magit magit-remote-add<Enter>",
        &["tmp2", &bare3_url],
    );
    let ran_add = t10_run_pending_git(&mut t);
    assert_eq!(ran_add, vec![vec!["fetch", "--", "tmp2"]]);
    t10_git(t.dir.path(), &["remote", "remove", "tmp1"]);
    t10_git(t.dir.path(), &["remote", "remove", "tmp2"]);
    crate::magit::options::set_for_test("");

    // 3. C3 & M1: `'P'` menu never attaches config annotations to `p`/`u`, AND toggling `r` preserves unsaved `-F`!
    t.keys(" mP-F");
    let rows = t10_menu_rows(&t);
    assert!(
        rows.iter()
            .any(|r| r == "Pull into main from: p  origin/main"),
        "C3: PullRemote must not have config suffix: {rows:?}"
    );
    assert!(
        rows.iter()
            .any(|r| r == "Pull into main from: u  origin/main"),
        "C3: PullUpstream must not have config suffix: {rows:?}"
    );
    assert!(
        rows.iter()
            .any(|r| r.contains("branch.main.rebase") && r.contains('[')),
        "Configure r must keep its live annotation: {rows:?}"
    );
    t.keys("r");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit_menu, Some('P'));
    assert!(
        crate::magit::menu_arguments(&t.s.ed, 'P').contains(&"--force".to_owned()),
        "M1: unsaved -F must survive :transient t reopen of 'P'"
    );
    t.keys("<Esc>");

    // 4. I2: `C-u C-u` (`--worktree`) writes to worktree config for prompting remote vars when enabled!
    t10_git(
        t.dir.path(),
        &["config", "--local", "extensions.worktreeConfig", "true"],
    );
    t10_ask(&mut t, " mMC", &["origin"]);
    t.keys("<C-u><C-u>s");
    magit_settle(&mut t);
    t.keys(&format!("{bare2_url}<Enter>"));
    magit_settle(&mut t);
    assert!(!t10_is_err(&t), "C-u C-u s must succeed: {:?}", t.s.ed.msg);
    assert_eq!(
        t10_git(
            t.dir.path(),
            &["config", "--worktree", "remote.origin.pushurl"]
        )
        .trim(),
        bare2_url
    );
    t.keys("<Esc>");

    // 5. I3: Cancelling a configure prompt with `<Esc>` clears `magit_remote_scope`!
    t10_ask(&mut t, " mMC", &["fork"]);
    assert_eq!(t.s.ed.magit_remote_scope.as_deref(), Some("fork"));
    t.keys("u");
    magit_settle(&mut t);
    t.keys("<Esc>");
    assert!(
        t.s.ed.magit_remote_scope.is_none(),
        "I3: cancelling prompt must clear magit_remote_scope"
    );

    // 6. I4: Deleted local upstream prompts to replace + `'P'`/`'p'` show non-existent / unnamed URL / custom refspec!
    t10_git(
        t.dir.path(),
        &["checkout", "-qb", "localup", "--track", "main"],
    );
    t10_git(
        t.dir.path(),
        &[
            "config",
            "branch.localup.merge",
            "refs/heads/deleted-branch",
        ],
    );
    t.keys(" mP");
    let lu_rows = t10_menu_rows(&t);
    assert!(
        lu_rows
            .iter()
            .any(|r| r.contains("@{upstream}, replacing non-existent")),
        "I4: deleted local upstream must show replacing non-existent: {lu_rows:?}"
    );
    t.keys("u");
    magit_settle(&mut t);
    assert!(
        matches!(t.s.ed.mode, Mode::Command(ref cl) if cl.prompt.contains("Set upstream of localup")),
        "I4: PullUpstream must prompt to replace deleted local upstream, got {:?}",
        t.s.ed.mode
    );
    t.keys("<Esc>");
    // Unnamed URL upstream descriptions in `'P'` and `'p'`:
    let bare_url = bare.path().to_str().unwrap().to_owned();
    t10_git(
        t.dir.path(),
        &["config", "branch.localup.remote", &bare_url],
    );
    t10_git(
        t.dir.path(),
        &["config", "branch.localup.merge", "refs/heads/main"],
    );
    t.keys(" mP");
    assert!(
        t10_menu_rows(&t)
            .iter()
            .any(|r| r.contains(&format!("refs/heads/main of {bare_url}"))),
        "I4: 'P' unnamed URL upstream format"
    );
    t.keys("<Esc> mp");
    assert!(
        t10_menu_rows(&t)
            .iter()
            .any(|r| r.contains(&format!("{bare_url} as refs/heads/main"))),
        "I4: 'p' unnamed URL upstream format"
    );
    t.keys("<Esc>");
    t10_git(t.dir.path(), &["checkout", "-q", "main"]);

    // 7. I5: `PushOther` rejects leading `-` at step 1 AND defaults target for ancestor commit (`HEAD~1`)!
    fs::write(t.dir.path().join("f.txt"), "second\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "second commit"]).unwrap();
    t10_ask(&mut t, " mpo", &["--bad"]);
    assert!(t10_is_err(&t), "I5: leading - source must fail at step 1");
    t.keys(" mpo");
    magit_settle(&mut t);
    t.keys("HEAD~1<Enter>");
    magit_settle(&mut t);
    assert!(
        matches!(t.s.ed.mode, Mode::Command(ref cl) if cl.prompt.contains("default origin/main")),
        "I5: ancestor commit HEAD~1 must default target to origin/main, got {:?}",
        t.s.ed.mode
    );
    t.keys("<Esc>");

    // 8. M2: Comma-only `--push-option=` emits no argument!
    t.keys(" mp<C-x>l7<Enter>-o , , <Enter>");
    assert!(
        !crate::magit::menu_arguments(&t.s.ed, 'p')
            .iter()
            .any(|a| a.starts_with("--push-option=")),
        "M2: comma-only --push-option must not emit empty flag"
    );
    t.keys("<Esc>");

    // 9. M6: Case-sensitive remote subsection name (`MyRemote`) shows live labels in `'e'`!
    t10_git(t.dir.path(), &["remote", "add", "MyRemote", &bare2_url]);
    t10_git(
        t.dir.path(),
        &["config", "--local", "remote.MyRemote.tagOpt", "--tags"],
    );
    t10_ask(&mut t, " mMC", &["MyRemote"]);
    assert!(
        t10_menu_rows(&t).iter().any(|r| r.contains("*--tags*")),
        "M6: case-sensitive remote subsection must display live label"
    );
    t.keys("<Esc>");

    // 10. M7: `set-and-push` validates invalid remote BEFORE asking confirmation!
    crate::magit::options::set_for_test("magit-no-confirm = []");
    t10_git(
        t.dir.path(),
        &["config", "--local", "--unset", "branch.main.pushRemote"],
    );
    t10_ask(&mut t, " mpp", &["nonexistent-remote"]);
    assert!(
        t10_is_err(&t),
        "M7: invalid remote must error immediately before set-and-push confirm"
    );
    crate::magit::options::set_for_test("");

    // 11. Detached HEAD `magit-fetch-from-pushremote` sets `remote.pushDefault`!
    t10_git(t.dir.path(), &["checkout", "-q", "--detach", "HEAD"]);
    t10_ask(&mut t, " mfp", &["origin"]);
    assert_eq!(t10_run_pending_git(&mut t), vec![vec!["fetch", "origin"]]);
    assert_eq!(
        t10_git(t.dir.path(), &["config", "--local", "remote.pushDefault"]).trim(),
        "origin"
    );
    t10_git(t.dir.path(), &["checkout", "-q", "main"]);

    // 12. M8: Direct `:Magit magit-remote.<remote>.url` with 2 non-primary remotes prompts for scope!
    t10_git(
        t.dir.path(),
        &["config", "--worktree", "--remove-section", "remote.origin"],
    );
    t10_git(t.dir.path(), &["remote", "remove", "origin"]);
    t.keys(":Magit magit-remote.<remote>.url<Enter>");
    magit_settle(&mut t);
    assert!(
        matches!(t.s.ed.mode, Mode::Command(ref cl) if cl.prompt.contains("Configure remote")),
        "M8: direct remote var without current remote must prompt scope, got {:?}",
        t.s.ed.mode
    );
    t.keys("fork<Enter>");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit_menu, Some('e'));
    assert_eq!(t.s.ed.magit_remote_scope.as_deref(), Some("fork"));
    t.keys("<Esc>");

    // 13. `AllStale` `[r]` removes remote and `[a]` aborts!
    t10_git(
        t.dir.path(),
        &[
            "config",
            "--replace-all",
            "remote.MyRemote.fetch",
            "+refs/heads/nope:refs/remotes/MyRemote/nope",
        ],
    );
    t10_ask(&mut t, " mMP", &["MyRemote", "a"]);
    assert!(
        repo.remotes().unwrap().contains(&"MyRemote".to_owned()),
        "AllStale [a] must keep remote"
    );
    t10_ask(&mut t, " mMP", &["MyRemote", "r"]);
    assert!(
        !repo.remotes().unwrap().contains(&"MyRemote".to_owned()),
        "AllStale [r] must remove remote"
    );
}
