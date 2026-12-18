//! Magit acceptance scenarios, roadmap track 9 (docs/magit-roadmap.md).
#![allow(unused_imports)]
use super::*;
use std::process::Command;

struct T09OptionsGuard;
impl Drop for T09OptionsGuard {
    fn drop(&mut self) {
        crate::magit::options::set_for_test("");
    }
}

fn t09_git(dir: &Path, args: &[&str]) -> String {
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

fn t09_setup(file: &str, body: &str) -> (T, crate::magit::repo::Repo) {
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

fn t09_ask(t: &mut T, cmd: &str, answers: &[&str]) {
    t.keys(cmd);
    magit_settle(t);
    for ans in answers {
        t.keys(&format!("{ans}<Enter>"));
        magit_settle(t);
    }
}

#[test]
fn magit_t09_create_checkout_upstream_and_orphan() {
    let _opts = T09OptionsGuard;
    let (mut t, repo) = t09_setup("f.txt", "base\n");
    let base_sha = t09_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    let bare = tempfile::tempdir().unwrap();
    t09_git(bare.path(), &["init", "--bare", "-q"]);
    t09_git(
        t.dir.path(),
        &["remote", "add", "origin", bare.path().to_str().unwrap()],
    );
    t09_git(t.dir.path(), &["push", "-q", "-u", "origin", "main"]);
    t09_git(t.dir.path(), &["tag", "v1.0"]);

    // Create remote branches `origin/feat` and `origin/hotfix/bug1`, plus local `maintain` (not `main`!).
    t09_git(t.dir.path(), &["checkout", "-qb", "feat"]);
    fs::write(t.dir.path().join("f.txt"), "feat\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "feat commit"]).unwrap();
    let feat_sha = t09_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    t09_git(t.dir.path(), &["push", "-q", "origin", "feat"]);
    t09_git(t.dir.path(), &["push", "-q", "origin", "feat:hotfix/bug1"]);
    t09_git(t.dir.path(), &["checkout", "-q", "main"]);
    t09_git(t.dir.path(), &["branch", "-D", "feat"]);
    t09_git(t.dir.path(), &["fetch", "-q", "origin"]);
    t09_git(t.dir.path(), &["branch", "maintain", "main"]);
    t09_git(t.dir.path(), &["push", "-q", "-u", "origin", "maintain"]);

    // 1. Menu `'b'` infixes `-m` (lvl 6) & `-r` (lvl 7) + `<C-x>s` session set passed to checkout!
    t.keys(" mb");
    assert_eq!(t.s.ed.magit_menu, Some('b'));
    t.keys("<C-x>l7<Enter>-m-r");
    let b_args = crate::magit::menu_arguments(&t.s.ed, 'b');
    assert!(b_args.contains(&"--merge".to_owned()), "{b_args:?}");
    assert!(
        b_args.contains(&"--recurse-submodules".to_owned()),
        "{b_args:?}"
    );
    // Save for this session via `C-x s`, close, and verify `effective_menu_arguments` retains them.
    t.keys("<C-x>s<Esc>");
    assert!(crate::magit::effective_menu_arguments(&t.s.ed, 'b').contains(&"--merge".to_owned()));
    assert!(
        crate::magit::effective_menu_arguments(&t.s.ed, 'b')
            .contains(&"--recurse-submodules".to_owned())
    );

    // 2. `magit-checkout` (`b b`): excludes current branch `main`, includes tag `v1.0`,
    //    and passes session-set `-m`/`-r`!
    t.keys(" mbb");
    magit_settle(&mut t);
    if let Mode::Pick(ref p) = t.s.ed.mode {
        let names: Vec<&str> = p.rows.iter().map(|r| r.text.as_str()).collect();
        assert!(
            !names.contains(&"main"),
            "current branch excluded: {names:?}"
        );
        assert!(names.contains(&"v1.0"), "tags included: {names:?}");
        assert!(names.contains(&"origin/feat"), "{names:?}");
    } else {
        panic!("expected branch picker");
    }
    t.keys("maintain<Enter>");
    let inv = t.s.pending_git.take().expect("checkout invocation");
    assert!(inv.args.iter().any(|a| a == "--merge"), "{:?}", inv.args);
    assert!(
        inv.args.iter().any(|a| a == "--recurse-submodules"),
        "{:?}",
        inv.args
    );
    assert!(inv.args.iter().any(|a| a == "maintain"), "{:?}", inv.args);
    // Clear session-set `-m`/`-r` cleanly through menu `'b'` (`-m -r C-x s`).
    t.keys(" mb-m-r<C-x>s<Esc>");
    assert!(crate::magit::effective_menu_arguments(&t.s.ed, 'b').is_empty());

    // 3. `magit-branch-read-upstream-first`:
    //    (a) `true` (default): rejects invalid start point immediately BEFORE asking name,
    //        and suggests stripped remote branch name (`feat`) when starting at `origin/feat`!
    t09_ask(&mut t, " mbn", &["no-such-rev-xyz"]);
    assert!(
        t.msg().contains("Not a valid starting-point"),
        "must reject invalid start immediately: {}",
        t.msg()
    );
    assert!(t.s.ed.magit_prompt.is_none());
    // Starting at `origin/feat` defaults name to `feat` (pressing Enter accepts `feat`)!
    t09_ask(&mut t, " mbn", &["origin/feat", ""]);
    assert!(
        t09_git(t.dir.path(), &["branch", "--list", "feat"]).contains("feat"),
        "default remote branch name `feat` should be created"
    );
    t09_git(t.dir.path(), &["branch", "-D", "feat"]);

    //    (b) `"fallback"`: non-rev first answer is validated as branch name, then prompts start point!
    crate::magit::options::set_for_test("magit-branch-read-upstream-first = \"fallback\"\n");
    t09_ask(&mut t, " mbn", &["fb-branch", &feat_sha]);
    assert_eq!(
        t09_git(t.dir.path(), &["rev-parse", "refs/heads/fb-branch"]).trim(),
        feat_sha,
        "fallback mode must let user enter non-default starting point in prompt 2"
    );
    t09_git(t.dir.path(), &["branch", "-D", "fb-branch"]);

    //    (c) `false` + `magit-branch-name-suggestions`: asks name first, filters out existing `main`!
    crate::magit::options::set_for_test(
        "magit-branch-read-upstream-first = false\n\
         magit-branch-name-suggestions = [\"main\", \"wip-idea\"]\n",
    );
    t.keys(" mbn");
    magit_settle(&mut t);
    let prompt_txt = match &t.s.ed.mode {
        Mode::Command(cl) => cl.prompt.clone(),
        other => panic!("expected command prompt, got {other:?}"),
    };
    assert!(
        prompt_txt.contains("wip-idea") && !prompt_txt.contains("suggestions: main"),
        "suggestions must include wip-idea and filter out existing main: {prompt_txt:?}"
    );
    t.keys("wip-idea<Enter>main<Enter>");
    magit_settle(&mut t);
    assert!(t09_git(t.dir.path(), &["branch", "--list", "wip-idea"]).contains("wip-idea"));
    t09_git(t.dir.path(), &["branch", "-D", "wip-idea"]);
    crate::magit::options::set_for_test("");

    // 4. `magit-branch-prefer-remote-upstream`: exact `"main"` matches `main` (tracks `origin/main`),
    //    does NOT falsely match `maintain`; regexp `"^rel/"` matches `rel/1`!
    t09_git(t.dir.path(), &["branch", "rel/1", "main"]);
    t09_git(t.dir.path(), &["push", "-q", "-u", "origin", "rel/1"]);
    t09_git(t.dir.path(), &["config", "branch.autoSetupMerge", "always"]);
    crate::magit::options::set_for_test(
        "magit-branch-prefer-remote-upstream = [\"main\", \"^rel/\"]\n",
    );
    t09_ask(&mut t, " mbn", &["main", "from-main"]);
    assert_eq!(
        t09_git(
            t.dir.path(),
            &["rev-parse", "--abbrev-ref", "from-main@{upstream}"]
        )
        .trim(),
        "origin/main",
        "exact main must prefer remote upstream origin/main"
    );
    t09_ask(&mut t, " mbn", &["maintain", "from-maintain"]);
    assert_eq!(
        t09_git(
            t.dir.path(),
            &["rev-parse", "--abbrev-ref", "from-maintain@{upstream}"]
        )
        .trim(),
        "maintain",
        "exact \"main\" must NOT act as unanchored regex matching \"maintain\""
    );
    t09_ask(&mut t, " mbn", &["rel/1", "from-rel1"]);
    assert_eq!(
        t09_git(
            t.dir.path(),
            &["rev-parse", "--abbrev-ref", "from-rel1@{upstream}"]
        )
        .trim(),
        "origin/rel/1",
        "regexp ^rel/ must match rel/1 and track origin/rel/1"
    );
    t09_git(
        t.dir.path(),
        &[
            "branch",
            "-D",
            "from-main",
            "from-maintain",
            "from-rel1",
            "rel/1",
        ],
    );

    // 5. `magit-branch-adjust-remote-upstream-alist`: remote upstream `origin/main` + Emacs regexp `\`hotfix/`
    //    AND exclude-list rule form `["origin/main", ["main", "master"]]`!
    crate::magit::options::set_for_test(
        "magit-branch-adjust-remote-upstream-alist = [[\"origin/main\", \"\\\\`hotfix/\"]]\n",
    );
    t09_ask(&mut t, " mbc", &["origin/hotfix/bug1", "fix-bug1"]);
    assert_eq!(
        t09_git(
            t.dir.path(),
            &["rev-parse", "--abbrev-ref", "fix-bug1@{upstream}"]
        )
        .trim(),
        "origin/main",
        "adjust-remote-upstream-alist must accept remote upstream origin/main and Emacs \\` regexp"
    );
    t09_git(t.dir.path(), &["checkout", "-q", "main"]);
    t09_git(t.dir.path(), &["branch", "-D", "fix-bug1"]);
    crate::magit::options::set_for_test(
        "magit-branch-adjust-remote-upstream-alist = [[\"origin/main\", [\"main\", \"master\"]]]\n",
    );
    t09_ask(&mut t, " mbn", &["origin/feat", "from-excl"]);
    assert_eq!(
        t09_git(
            t.dir.path(),
            &["rev-parse", "--abbrev-ref", "from-excl@{upstream}"]
        )
        .trim(),
        "origin/main",
        "exclude-list rule must rewrite non-excluded origin/feat to origin/main"
    );
    t09_git(t.dir.path(), &["branch", "-D", "from-excl"]);
    crate::magit::options::set_for_test(
        "magit-branch-adjust-remote-upstream-alist = [[\"origin/main\", \"\\\\`hotfix/\"]]\n",
    );

    // 6. `magit-branch-checkout` (`b l`):
    //    - remote branch `origin/hotfix/bug1` creates local `hotfix/bug1`, sets pushRemote, AND adjusts upstream!
    t09_ask(&mut t, " mbl", &["origin/hotfix/bug1"]);
    assert_eq!(
        t09_git(t.dir.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "hotfix/bug1"
    );
    assert_eq!(
        t09_git(t.dir.path(), &["config", "branch.hotfix/bug1.pushRemote"]).trim(),
        "origin"
    );
    assert_eq!(
        t09_git(
            t.dir.path(),
            &["rev-parse", "--abbrev-ref", "hotfix/bug1@{upstream}"]
        )
        .trim(),
        "origin/main",
        "b l must call adjust_upstream"
    );
    //    - typing `origin/main` when local `main` already exists checks out `main` (never creates literal `origin/main`)!
    t09_ask(&mut t, " mbl", &["origin/main"]);
    assert_eq!(
        t09_git(t.dir.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "main"
    );
    assert!(
        t09_git(t.dir.path(), &["branch", "--list", "origin/main"])
            .trim()
            .is_empty(),
        "must not create local branch literally named origin/main"
    );
    //    - dirty tree blocks `b l` new branch, but `-m` (`--merge`) lifts the block!
    fs::write(t.dir.path().join("f.txt"), "dirty\n").unwrap();
    t09_ask(&mut t, " mbl", &["dirty-new", "main"]);
    assert!(t.msg().contains("uncommitted changes"), "msg={}", t.msg());
    t09_ask(&mut t, " mb<C-x>l7<Enter>-ml", &["dirty-new", "main"]);
    assert_eq!(
        t09_git(t.dir.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "dirty-new",
        "-m must lift dirty-tree block in b l"
    );
    t09_git(t.dir.path(), &["checkout", "-qf", "main"]);
    t09_git(t.dir.path(), &["branch", "-D", "hotfix/bug1", "dirty-new"]);

    // 7. `magit-branch-or-checkout`: existing rev checks out, new name creates with `adjust_upstream`
    //    even with dirty worktree, AND `stash@{0}` runs `git stash branch` (while `stash@{}` is rejected)!
    //    Also test contextual stash-at-point in Status (`b c` defaults start point to `stash@{0}`)!
    fs::write(t.dir.path().join("f.txt"), "stash me\n").unwrap();
    t09_git(t.dir.path(), &["stash", "push", "-qm", "wip"]);
    // Contextual stash-at-point in Stashes buffer (`b c` defaults start point to `stash@{0}`)!
    t.keys(":Magit magit-stash-list<Enter>");
    magit_settle(&mut t);
    let stash_line =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .position(|r| matches!(r.action, Some(crate::magit::RowAction::Stash(_))))
            .expect("stash row in stashes list");
    t.s.ed.set_cursor(stash_line, 0);
    t.keys("bc");
    magit_settle(&mut t);
    let sprompt = match &t.s.ed.mode {
        Mode::Command(cl) => cl.prompt.clone(),
        other => panic!("expected stash start prompt, got {other:?}"),
    };
    assert!(
        sprompt.contains("stash@{0}"),
        "b c on stash row must default to stash@{{0}}: {sprompt:?}"
    );
    t.keys("<Esc>");
    t09_ask(&mut t, " mbc", &["stash@{}"]);
    assert!(
        t.msg().contains("Not a valid starting-point"),
        "stash@{{}} must be rejected: {}",
        t.msg()
    );
    t09_ask(
        &mut t,
        ":Magit magit-branch-or-checkout<Enter>",
        &["from-stash", "stash@{0}"],
    );
    assert_eq!(
        t09_git(t.dir.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "from-stash",
        "magit-branch-or-checkout must support stash@{{0}}"
    );
    t09_git(t.dir.path(), &["checkout", "-qf", "main"]);
    t09_git(t.dir.path(), &["branch", "-D", "from-stash"]);
    // Existing rev checks out via magit-branch-or-checkout!
    t09_ask(
        &mut t,
        ":Magit magit-branch-or-checkout<Enter>",
        &["maintain"],
    );
    assert_eq!(
        t09_git(t.dir.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "maintain"
    );
    t09_git(t.dir.path(), &["checkout", "-q", "main"]);
    crate::magit::options::set_for_test("");

    // 8. `magit-branch-orphan` (`b o`): honors `magit-branch-read-upstream-first`, rejects bad start & existing branch!
    t09_ask(&mut t, " mb<C-x>l7<Enter>o", &["no-such-start"]);
    assert!(
        t.msg().contains("Not a valid starting-point"),
        "orphan must validate start: {}",
        t.msg()
    );
    t09_ask(&mut t, " mb<C-x>l7<Enter>o", &[&base_sha, "main"]);
    assert!(
        t.msg().contains("already exists"),
        "orphan must reject existing branch: {}",
        t.msg()
    );
    t09_ask(&mut t, " mb<C-x>l7<Enter>o", &[&base_sha, "orphan-br"]);
    assert_eq!(
        t09_git(t.dir.path(), &["symbolic-ref", "--short", "HEAD"]).trim(),
        "orphan-br"
    );
    t09_git(t.dir.path(), &["checkout", "-qf", "main"]);

    // 9. `magit-checkout-remote-ref`: single remote skips remote prompt, offers ls-remote ref, queues fetch+checkout!
    t.keys(":Magit magit-checkout-remote-ref<Enter>");
    magit_settle(&mut t);
    let rprompt = match &t.s.ed.mode {
        Mode::Command(cl) => cl.prompt.clone(),
        other => panic!("expected remote-ref prompt, got {other:?}"),
    };
    assert!(
        rprompt.contains("refs/heads/") || rprompt.contains("refs/tags/"),
        "single-remote CheckoutRemoteRef should jump straight to ref prompt with ls-remote hints: {rprompt:?}"
    );
    t.keys("refs/heads/feat<Enter>");
    magit_settle(&mut t);
    let inv = t.s.pending_git.take().expect("fetch invocation");
    assert_eq!(inv.args, ["fetch", "--", "origin", "refs/heads/feat"]);
    assert!(
        matches!(inv.after, Some(crate::magit::repo::After::Git(ref a)) if a == &["checkout", "FETCH_HEAD"])
    );
}

#[test]
fn magit_t09_spinoff_reset_rename_delete_shelve_and_published() {
    let _opts = T09OptionsGuard;
    let (mut t, repo) = t09_setup("a.txt", "v1\n");
    let bare = tempfile::tempdir().unwrap();
    t09_git(bare.path(), &["init", "--bare", "-q"]);
    t09_git(
        t.dir.path(),
        &["remote", "add", "origin", bare.path().to_str().unwrap()],
    );
    t09_git(t.dir.path(), &["push", "-q", "-u", "origin", "main"]);
    let c1 = t09_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();

    // Add 2 unpushed commits on `main`.
    fs::write(t.dir.path().join("a.txt"), "v2\n").unwrap();
    repo.stage_file(Path::new("a.txt")).unwrap();
    repo.read(&["commit", "-qm", "commit two"]).unwrap();
    let c2 = t09_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    fs::write(t.dir.path().join("a.txt"), "v3\n").unwrap();
    repo.stage_file(Path::new("a.txt")).unwrap();
    repo.read(&["commit", "-qm", "commit three"]).unwrap();
    let c3 = t09_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();

    // 1. Visual-region spinoff (`Vjbs` in Log) resets `main` back to `FROM^` (c2^ = c1)!
    t.keys(":Magit magit-log-current<Enter>");
    magit_settle(&mut t);
    t.keys("ggVjbs");
    magit_settle(&mut t);
    t.keys("vis-spin<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t09_git(t.dir.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "vis-spin"
    );
    assert_eq!(
        t09_git(t.dir.path(), &["rev-parse", "refs/heads/main"]).trim(),
        c1,
        "Visual-region spinoff must reset main to FROM^ (c1)"
    );
    assert_eq!(
        t09_git(t.dir.path(), &["rev-parse", "refs/heads/vis-spin"]).trim(),
        c3
    );

    // 2. Spinout (`b S`) under DEFAULT Git `branch.autoSetupMerge` (C6 regression!)
    //    says "Spun out", sets indirect upstream, and on dirty tree says "Staying on HEAD due to uncommitted changes"!
    t09_git(t.dir.path(), &["checkout", "-q", "main"]);
    t09_git(t.dir.path(), &["reset", "--hard", "-q", &c3]);
    crate::magit::options::set_for_test("magit-branch-prefer-remote-upstream = [\"main\"]\n");
    t09_ask(&mut t, " mbS", &["clean-out"]);
    assert!(t.msg().contains("Spun out"), "msg={}", t.msg());
    assert_eq!(
        t09_git(t.dir.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "main"
    );
    assert_eq!(
        t09_git(t.dir.path(), &["rev-parse", "refs/heads/main"]).trim(),
        c1
    );
    assert_eq!(
        t09_git(
            t.dir.path(),
            &["rev-parse", "--abbrev-ref", "clean-out@{upstream}"]
        )
        .trim(),
        "origin/main",
        "spinoff/spinout must honor magit-branch-prefer-remote-upstream"
    );
    // Dirty spinout:
    t09_git(t.dir.path(), &["reset", "--hard", "-q", &c2]);
    fs::write(t.dir.path().join("a.txt"), "dirty-spinout\n").unwrap();
    t09_ask(&mut t, " mbS", &["dirty-out"]);
    assert!(
        t.msg()
            .contains("Staying on HEAD due to uncommitted changes"),
        "dirty spinout must notify user: {}",
        t.msg()
    );
    assert_eq!(
        t09_git(t.dir.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "dirty-out"
    );
    t09_git(t.dir.path(), &["checkout", "-qf", "main"]);
    crate::magit::options::set_for_test("");

    // 3. `magit-branch-reset` (`b X`):
    //    - dirty current branch keeps `(yes or no)`, `y` aborts, `"yes"` succeeds!
    fs::write(t.dir.path().join("a.txt"), "unsaved\n").unwrap();
    t.keys(" mbX");
    magit_settle(&mut t);
    t.keys("main<Enter>");
    magit_settle(&mut t);
    t.keys(&format!("{c2}<Enter>"));
    magit_settle(&mut t);
    let confirm_prompt = match &t.s.ed.mode {
        Mode::Command(cl) => cl.prompt.clone(),
        other => panic!("expected yes/no prompt, got {other:?}"),
    };
    assert!(
        confirm_prompt.contains("(yes or no)"),
        "dirty reset must preserve (yes or no): {confirm_prompt:?}"
    );
    t.keys("y<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t09_git(t.dir.path(), &["rev-parse", "HEAD"]).trim(),
        c1,
        "typing `y` on dirty reset must abort"
    );
    t09_ask(&mut t, " mbX", &["main", &c2, "yes"]);
    assert_eq!(
        t09_git(t.dir.path(), &["rev-parse", "HEAD"]).trim(),
        c2,
        "typing `yes` on dirty reset must succeed"
    );
    //    - `C-u` (`b <C-u> X`): resets AND sets upstream to target branch!
    t09_ask(&mut t, " mb<C-u>X", &["clean-out", "origin/main"]);
    assert_eq!(
        t09_git(t.dir.path(), &["rev-parse", "refs/heads/clean-out"]).trim(),
        c1
    );
    assert_eq!(
        t09_git(
            t.dir.path(),
            &["rev-parse", "--abbrev-ref", "clean-out@{upstream}"]
        )
        .trim(),
        "origin/main",
        "C-u b X must set upstream to target"
    );

    // 4. `magit-branch-rename` (`b m` / `b <C-u> m` / `magit-branch-rename-push-target`):
    //    - rejects invalid branch name via `check-ref-format`; `C-u` force-renames onto existing branch!
    t09_ask(&mut t, " mbm", &["dirty-out", "bad..name"]);
    assert!(
        t.msg().contains("not a valid branch name"),
        "invalid rename target rejected: {}",
        t.msg()
    );
    t09_ask(&mut t, " mb<C-u>m", &["dirty-out", "clean-out"]);
    assert!(
        t09_git(t.dir.path(), &["branch", "--list", "dirty-out"])
            .trim()
            .is_empty(),
        "C-u b m (-M) must overwrite existing target"
    );
    //    - `magit-branch-rename-push-target = "local-only"` does NOT prompt for remote rename!
    t09_git(t.dir.path(), &["push", "-q", "origin", "vis-spin"]);
    t09_git(
        t.dir.path(),
        &["config", "branch.vis-spin.pushRemote", "origin"],
    );
    crate::magit::options::set_for_test("magit-branch-rename-push-target = \"local-only\"\n");
    t09_ask(&mut t, " mbm", &["vis-spin", "vis-renamed"]);
    assert!(t.s.ed.magit_prompt.is_none());
    assert_eq!(
        t09_git(t.dir.path(), &["config", "branch.vis-renamed.pushRemote"]).trim(),
        "origin"
    );
    crate::magit::options::set_for_test("");

    // 5. `magit-branch-shelve` (`b h`) & `magit-branch-unshelve` (`b H`) with contextual defaults!
    t09_ask(&mut t, " mb<C-x>l7<Enter>h", &["clean-out"]);
    assert!(
        t09_git(t.dir.path(), &["for-each-ref", "refs/shelved/"]).contains("clean-out"),
        "clean-out must be shelved"
    );
    // `b H` defaults to the first shelved branch — pressing Enter unshelves it!
    t09_ask(&mut t, " mb<C-x>l7<Enter>H", &[""]);
    assert!(
        t09_git(t.dir.path(), &["branch", "--list", "clean-out"]).contains("clean-out"),
        "b H default must unshelve clean-out"
    );

    // 6. `magit-branch-delete`:
    //    (a) Remote branch delete: unmerged check + custom fetch refspec + DeleteRemoteFallback sentinel!
    t09_git(t.dir.path(), &["checkout", "-q", "main"]);
    t09_git(t.dir.path(), &["reset", "--hard", "-q", &c1]);
    // `origin/vis-spin` is at `c3` (unmerged into `main` which is at `c1`).
    t.keys(" mbx");
    magit_settle(&mut t);
    t.keys("origin/vis-spin<Enter>");
    magit_settle(&mut t);
    let um_prompt = match &t.s.ed.mode {
        Mode::Command(cl) => cl.prompt.clone(),
        other => panic!("expected unmerged prompt for remote branch, got {other:?}"),
    };
    assert!(
        um_prompt.contains("unmerged"),
        "unmerged remote branch must confirm first: {um_prompt:?}"
    );
    t.keys("y<Enter>");
    magit_settle(&mut t);
    t.keys("y<Enter>");
    magit_settle(&mut t);
    let del_inv = t.s.pending_git.take().expect("push --delete invocation");
    assert!(
        matches!(
            del_inv.after,
            Some(crate::magit::repo::After::DeleteRemoteFallback(..))
        ),
        "must attach DeleteRemoteFallback sentinel"
    );
    // Simulate branch already deleted on the bare remote before `push --delete` fails!
    t09_git(bare.path(), &["branch", "-D", "vis-spin"]);
    t.s.finish_git(del_inv, Err("remote ref does not exist".into()));
    magit_settle(&mut t);
    assert!(
        t09_git(
            t.dir.path(),
            &["for-each-ref", "refs/remotes/origin/vis-spin"]
        )
        .trim()
        .is_empty(),
        "DeleteRemoteFallback sentinel must prune stale local tracking ref"
    );

    //    (b) `magit-branch-maybe-delete-pr-remote`: deleting branch with pullRequestRemote offers remote rm!
    let pr_bare = tempfile::tempdir().unwrap();
    t09_git(pr_bare.path(), &["init", "--bare", "-q"]);
    t09_git(
        t.dir.path(),
        &["remote", "add", "pr-fork", pr_bare.path().to_str().unwrap()],
    );
    t09_git(
        t.dir.path(),
        &[
            "config",
            "--replace-all",
            "remote.pr-fork.fetch",
            "+refs/heads/pr-br:refs/remotes/pr-fork/pr-br",
        ],
    );
    t09_git(t.dir.path(), &["branch", "pr-br", "main"]);
    t09_git(
        t.dir.path(),
        &["config", "branch.pr-br.pullRequestRemote", "pr-fork"],
    );
    t09_git(
        t.dir.path(),
        &["config", "branch.pr-br.pushRemote", "pr-fork"],
    );
    t09_ask(&mut t, " mbx", &["pr-br", "y"]);
    assert!(
        !t09_git(t.dir.path(), &["remote"]).contains("pr-fork"),
        "confirming DeletePrRemote must remove remote pr-fork"
    );

    //    (c) Visual-region multi-branch delete in `Refs` (`Vjx`) confirms before deleting!
    t09_git(t.dir.path(), &["branch", "del-a", "main"]);
    t09_git(t.dir.path(), &["branch", "del-b", "main"]);
    t.keys(":Magit magit-show-refs-head<Enter>");
    magit_settle(&mut t);
    let del_a_line =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .refnames
            .iter()
            .find(|(_, r)| r.as_str() == "refs/heads/del-a")
            .map(|(l, _)| *l)
            .expect("del-a row");
    t.s.ed.set_cursor(del_a_line, 0);
    t.keys("Vjx");
    magit_settle(&mut t);
    t.keys("y<Enter>");
    magit_settle(&mut t);
    assert!(
        t09_git(t.dir.path(), &["branch", "--list", "del-a", "del-b"])
            .trim()
            .is_empty(),
        "Visual Vjx in Refs must delete both del-a and del-b after confirmation"
    );

    //    (d) `C-u` force delete (`b <C-u> x`) deletes unmerged branch without asking!
    t09_ask(&mut t, " mb<C-u>x", &["vis-renamed"]);
    assert!(
        t09_git(t.dir.path(), &["branch", "--list", "vis-renamed"])
            .trim()
            .is_empty(),
        "C-u b x must force-delete unmerged vis-renamed without confirmation"
    );

    // 7. `magit-published-branches` (full ref `refs/remotes/origin/main`) + `edit-published` on `magit-edit-line-commit`!
    crate::magit::options::set_for_test(
        "magit-published-branches = [\"refs/remotes/origin/main\"]\n",
    );
    t.keys(&format!(
        ":e {}<Enter>gg",
        t.dir.path().join("a.txt").display()
    ));
    t.keys(":Magit magit-edit-line-commit<Enter>");
    magit_settle(&mut t);
    let pub_prompt = match &t.s.ed.mode {
        Mode::Command(cl) => cl.prompt.clone(),
        other => panic!("expected edit-published prompt, got {other:?}"),
    };
    assert!(
        pub_prompt.contains("already been published"),
        "magit-edit-line-commit must check edit-published against magit-published-branches: {pub_prompt:?}"
    );
    t.keys("n<Enter>");
    magit_settle(&mut t);
    assert!(t.msg().contains("Abort"));
}

#[test]
fn magit_t09_configure_scope_live_values_and_local_config() {
    let _opts = T09OptionsGuard;
    let (mut t, _repo) = t09_setup("c.txt", "cfg\n");
    let bare = tempfile::tempdir().unwrap();
    t09_git(bare.path(), &["init", "--bare", "-q"]);
    t09_git(
        t.dir.path(),
        &["remote", "add", "origin", bare.path().to_str().unwrap()],
    );
    t09_git(t.dir.path(), &["push", "-q", "-u", "origin", "main"]);
    t09_git(t.dir.path(), &["branch", "topic", "main"]);

    // 1. `magit-branch-direct-configure = true` (default): `'b'` shows `d u r p R P B` with live values,
    //    and pressing `C` from `'b'` prompts for branch scope (letting us configure `topic`)!
    t.keys(" mb");
    assert_eq!(t.s.ed.magit_menu, Some('b'));
    let entries_on_branch = crate::magit::shown_entries(&t.s.ed, 'b');
    assert!(entries_on_branch.iter().any(|e| e.0 == "r"));
    assert!(entries_on_branch.iter().any(|e| e.0 == "B"));
    assert!(
        t.s.ed.magit_config_labels.contains_key(&('b', "r")),
        "live config labels populated for b"
    );
    // Pressing `C` from `b` with direct-configure=true prompts for branch scope -> pick `topic`!
    t.keys("C");
    magit_settle(&mut t);
    t.keys("topic<Enter>");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit_menu, Some('c'));
    assert_eq!(t.s.ed.magit_branch_scope.as_deref(), Some("topic"));

    // 2. Variable infixes in `'c'` stay open (`:transient t`), cycle `--local` config, and update live labels!
    //    Test `r`, `p`, `R`, `P`, `am`, `ar`, `u` (set + toggle-unset!), `d` (description editor)!
    t.keys("r");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.magit_menu,
        Some('c'),
        "r must stay in transient menu"
    );
    assert_eq!(
        t09_git(t.dir.path(), &["config", "--local", "branch.topic.rebase"]).trim(),
        "true"
    );
    assert!(
        t.s.ed
            .magit_config_labels
            .get(&('c', "r"))
            .is_some_and(|v| v.contains("*true*")),
        "live label should highlight *true*: {:?}",
        t.s.ed.magit_config_labels.get(&('c', "r"))
    );
    // `C-u r` reads a value directly instead of cycling!
    t.keys("<C-u>r");
    magit_settle(&mut t);
    t.keys("merges<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t09_git(t.dir.path(), &["config", "--local", "branch.topic.rebase"]).trim(),
        "merges"
    );
    assert_eq!(t.s.ed.magit_menu, Some('c'));

    // `p` (`branch.topic.pushRemote`), `R` (`pull.rebase`), `P` (`remote.pushDefault`), `am`, `ar`!
    for seq in ["p", "R", "P", "am", "ar"] {
        t.keys(seq);
        magit_settle(&mut t);
        assert_eq!(t.s.ed.magit_menu, Some('c'), "{seq} must stay in menu c");
    }
    assert_eq!(
        t09_git(
            t.dir.path(),
            &["config", "--local", "branch.topic.pushRemote"]
        )
        .trim(),
        "origin"
    );
    assert_eq!(
        t09_git(t.dir.path(), &["config", "--local", "pull.rebase"]).trim(),
        "true"
    );
    assert_eq!(
        t09_git(t.dir.path(), &["config", "--local", "remote.pushDefault"]).trim(),
        "origin"
    );
    assert_eq!(
        t09_git(
            t.dir.path(),
            &["config", "--local", "branch.autoSetupMerge"]
        )
        .trim(),
        "always"
    );
    assert_eq!(
        t09_git(
            t.dir.path(),
            &["config", "--local", "branch.autoSetupRebase"]
        )
        .trim(),
        "always"
    );

    // `u` (`branch.topic.merge/remote`): sets upstream when unset, then pressing `u` again IMMEDIATELY unsets!
    t.keys("u");
    magit_settle(&mut t);
    t.keys("origin/main<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t09_git(
            t.dir.path(),
            &["rev-parse", "--abbrev-ref", "topic@{upstream}"]
        )
        .trim(),
        "origin/main"
    );
    assert_eq!(t.s.ed.magit_menu, Some('c'));
    t.keys("u");
    magit_settle(&mut t);
    assert!(
        Command::new("git")
            .current_dir(t.dir.path())
            .args(["rev-parse", "--abbrev-ref", "topic@{upstream}"])
            .output()
            .unwrap()
            .status
            .code()
            != Some(0),
        "second press of u must immediately unset upstream"
    );
    assert_eq!(t.s.ed.magit_menu, Some('c'));

    // `d` (`branch.topic.description`): closes menu and spawns `git branch --edit-description -- topic`!
    t.keys("d");
    magit_settle(&mut t);
    let desc_inv = t.s.pending_git.take().expect("edit-description invocation");
    assert!(desc_inv.editor);
    assert_eq!(
        desc_inv.args,
        ["branch", "--edit-description", "--", "topic"]
    );

    // 3. Detached HEAD: `'b'` hides `Configure branch` (`d u r p`), keeps `R P B`,
    //    and `:Magit magit-branch-configure` prompts for a branch scope!
    t09_git(t.dir.path(), &["checkout", "--detach", "-q", "HEAD"]);
    t.keys(" mb");
    assert_eq!(t.s.ed.magit_menu, Some('b'));
    let detached_entries = crate::magit::shown_entries(&t.s.ed, 'b');
    assert!(
        !detached_entries.iter().any(|e| e.1 == "Configure branch"),
        "detached HEAD must hide Configure branch group (d u r p)"
    );
    assert!(
        detached_entries.iter().any(|e| e.0 == "R") && detached_entries.iter().any(|e| e.0 == "B"),
        "detached HEAD must still show repo defaults (R P B)"
    );
    t.keys("<Esc>");
    t09_ask(&mut t, ":Magit magit-branch-configure<Enter>", &["main"]);
    assert_eq!(t.s.ed.magit_menu, Some('c'));
    assert_eq!(t.s.ed.magit_branch_scope.as_deref(), Some("main"));
    t.keys("<Esc>");

    // 4. `magit-branch-direct-configure = false`: hides `d u r p R P B` (including `B`!) from `'b'`!
    t09_git(t.dir.path(), &["checkout", "-q", "main"]);
    crate::magit::options::set_for_test("magit-branch-direct-configure = false\n");
    t.keys(" mb");
    let no_direct = crate::magit::shown_entries(&t.s.ed, 'b');
    assert!(
        !no_direct
            .iter()
            .any(|e| matches!(e.0, "d" | "u" | "r" | "p" | "R" | "P" | "B")),
        "magit-branch-direct-configure=false must hide d u r p R P B from b"
    );
    t.keys("<Esc>");

    // 5. `:Magit! magit-branch-configure` (C-u prefix) prompts for scope even on a branch!
    t09_ask(&mut t, ":Magit! magit-branch-configure<Enter>", &["topic"]);
    assert_eq!(t.s.ed.magit_menu, Some('c'));
    assert_eq!(t.s.ed.magit_branch_scope.as_deref(), Some("topic"));
    t.keys("<Esc>");
}

#[test]
fn magit_t09_review_regressions() {
    let _opts = T09OptionsGuard;
    let (mut t, repo) = t09_setup("r.txt", "line1\n");
    let bare = tempfile::tempdir().unwrap();
    t09_git(bare.path(), &["init", "--bare", "-q"]);
    t09_git(
        t.dir.path(),
        &["remote", "add", "origin", bare.path().to_str().unwrap()],
    );
    let c1 = t09_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    fs::write(t.dir.path().join("r.txt"), "line1\nline2\n").unwrap();
    repo.stage_file(Path::new("r.txt")).unwrap();
    repo.read(&["commit", "-qm", "commit two"]).unwrap();
    let c2 = t09_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    t09_git(t.dir.path(), &["push", "-q", "-u", "origin", "main"]);
    t09_git(t.dir.path(), &["branch", "topic", "main"]);

    // C1: Multi-byte UTF-8 branch description > 24 bytes does NOT panic when opening `'b'` or `'c'`!
    t09_git(
        t.dir.path(),
        &[
            "config",
            "--local",
            "--",
            "branch.main.description",
            "🚀 café résumé — naïve日本語テスト説明文",
        ],
    );
    t.keys(" mb");
    assert_eq!(t.s.ed.magit_menu, Some('b'));
    assert!(
        t.s.ed
            .magit_config_labels
            .get(&('b', "d"))
            .is_some_and(|v| v.ends_with("…]")),
        "C1: UTF-8 description must truncate safely on char boundary: {:?}",
        t.s.ed.magit_config_labels.get(&('b', "d"))
    );
    t.keys("<Esc>");

    // C2: Rapid `:transient t` variable cycling inside an open Magit Status buffer
    //     never hits "Git operation in progress" and keeps menu `'c'` open!
    t.keys(" ms");
    magit_settle(&mut t);
    t.keys(":Magit magit-branch-configure<Enter>");
    assert_eq!(t.s.ed.magit_menu, Some('c'));
    for seq in ["r", "p", "R"] {
        t.keys(seq);
        magit_settle(&mut t);
        assert_eq!(
            t.s.ed.magit_menu,
            Some('c'),
            "C2: {seq} must keep menu c open in Status"
        );
        assert!(
            !t.msg().contains("in progress"),
            "C2: rapid transient press must not fail busy: {}",
            t.msg()
        );
    }
    t.keys("<Esc>");

    // C3: `DeleteRemoteFallback` with a custom fetch refspec (`+refs/heads/rel/*:refs/remotes/origin/release/*`):
    //     does NOT prune live remote ref on unrelated push failure, DOES prune when gone on remote!
    t09_git(
        t.dir.path(),
        &["push", "-q", "origin", "main:refs/heads/rel/v1"],
    );
    t09_git(
        t.dir.path(),
        &[
            "config",
            "--add",
            "--",
            "remote.origin.fetch",
            "+refs/heads/rel/*:refs/remotes/origin/release/*",
        ],
    );
    t09_git(t.dir.path(), &["fetch", "-q", "origin"]);
    t09_ask(&mut t, " mbx", &["origin/release/v1", "y"]);
    let inv =
        t.s.pending_git
            .take()
            .expect("push --delete custom refspec");
    assert_eq!(
        inv.args,
        ["push", "--delete", "--", "origin", "refs/heads/rel/v1"]
    );
    // Remote ref STILL exists on bare remote -> push error must NOT prune local tracking ref!
    t.s.finish_git(inv.clone(), Err("hook rejected".into()));
    magit_settle(&mut t);
    assert!(
        t09_git(
            t.dir.path(),
            &["for-each-ref", "refs/remotes/origin/release/v1"]
        )
        .contains("origin/release/v1"),
        "C3: live custom-refspec remote branch must NOT be pruned on push failure"
    );
    // Now delete on bare remote -> fallback MUST prune local tracking ref in background worker!
    t09_git(bare.path(), &["branch", "-D", "rel/v1"]);
    t.s.finish_git(inv, Err("remote ref gone".into()));
    magit_settle(&mut t);
    assert!(
        t09_git(
            t.dir.path(),
            &["for-each-ref", "refs/remotes/origin/release/v1"]
        )
        .trim()
        .is_empty(),
        "C3: gone custom-refspec remote branch must be pruned by fallback"
    );

    // C4: State leaks — `C-u` on non-branch/configure suffix must NOT escalate later `b x` to force!
    t09_git(t.dir.path(), &["checkout", "-qb", "unmerged-br"]);
    fs::write(t.dir.path().join("u.txt"), "unmerged\n").unwrap();
    repo.stage_file(Path::new("u.txt")).unwrap();
    repo.read(&["commit", "-qm", "unmerged work"]).unwrap();
    t09_git(t.dir.path(), &["checkout", "-q", "main"]);
    t.keys(" mb<C-u>b");
    magit_settle(&mut t);
    t.keys("<Esc>");
    assert_eq!(t.s.ed.magit_prefix, 0, "C4: prefix must be cleared");
    t.keys(" mbx");
    magit_settle(&mut t);
    t.keys("unmerged-br<Enter>");
    magit_settle(&mut t);
    assert!(
        matches!(&t.s.ed.mode, Mode::Command(cl) if cl.prompt.contains("unmerged")),
        "C4: plain b x must still prompt for unmerged branch after earlier C-u b"
    );
    t.keys("n<Enter>");
    magit_settle(&mut t);
    // C4: cancelling `C-u r` prompt clears `magit_reopen_menu` and `<Esc>` clears `magit_branch_scope`!
    t09_ask(&mut t, ":Magit! magit-branch-configure<Enter>", &["topic"]);
    assert_eq!(t.s.ed.magit_branch_scope.as_deref(), Some("topic"));
    t.keys("<C-u>r");
    magit_settle(&mut t);
    t.keys("<Esc>");
    assert_eq!(
        t.s.ed.magit_reopen_menu, None,
        "C4: prompt cancel must clear reopen_menu"
    );
    assert_eq!(t.s.ed.magit_menu, None);

    // C5: `magit-edit-line-commit` on older published commit `c1`:
    //     1) prompts ONCE under `edit-published`, answering `y` produces todo (NO duplicate `rebase-published`!)
    //     2) `magit-no-confirm = ["edit-published"]` skips ALL published prompts!
    //     3) non-ancestor commit on another branch checks out directly WITHOUT `edit-published` prompt!
    crate::magit::options::set_for_test("magit-published-branches = [\"origin/main\"]\n");
    t.keys(&format!(
        ":e {}<Enter>gg",
        t.dir.path().join("r.txt").display()
    ));
    t.keys(":Magit magit-edit-line-commit<Enter>");
    magit_settle(&mut t);
    assert!(
        matches!(&t.s.ed.mode, Mode::Command(cl) if cl.prompt.contains("already been published")),
        "C5: older published commit must prompt edit-published"
    );
    t.keys("y<Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.ed.magit_prompt.is_none(),
        "C5: confirming edit-published must NOT prompt rebase-published a second time"
    );
    assert!(
        t.s.ed.rebase_todo.is_some() || t.s.pending_git.is_some(),
        "C5: confirming edit-published must start edit rebase immediately"
    );
    t.s.pending_git = None;
    if t.s.ed.rebase_todo.is_some() {
        t.keys("ZQ");
        magit_settle(&mut t);
    }
    // With `magit-no-confirm = ["edit-published"]`, zero prompts!
    crate::magit::options::set_for_test(
        "magit-published-branches = [\"origin/main\"]\n\
         magit-no-confirm = [\"edit-published\"]\n",
    );
    t.keys(&format!(
        ":e {}<Enter>gg",
        t.dir.path().join("r.txt").display()
    ));
    t.keys(":Magit magit-edit-line-commit<Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.ed.magit_prompt.is_none(),
        "C5: magit-no-confirm=[edit-published] must not prompt rebase-published"
    );
    t.s.pending_git = None;
    if t.s.ed.rebase_todo.is_some() {
        t.keys("ZQ");
        magit_settle(&mut t);
    }
    crate::magit::options::set_for_test("");

    // C6 + I10: spinoff with `from` ancestor of upstream `origin/main` is REFUSED!
    let _ = &c2;
    let err_anc = repo.branch_step(
        crate::magit::branch::Op::SpinoffFrom(c1.clone()),
        &["bad-spin".into()],
        &[],
    );
    assert!(
        matches!(err_anc, crate::magit::branch::Next::Done(Err(ref e)) if e.contains("ancestor of upstream")),
        "C6: spinoff FROM ancestor of upstream must be refused: {err_anc:?}"
    );
    // I10: spinoff on untracked branch with Visual `from` does NOT rewind the untracked branch!
    t09_git(t.dir.path(), &["checkout", "-q", "unmerged-br"]);
    let unmerged_tip = t09_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    let ok_untracked = repo.branch_step(
        crate::magit::branch::Op::SpinoffFrom(unmerged_tip.clone()),
        &["spun-untracked".into()],
        &[],
    );
    assert!(matches!(
        ok_untracked,
        crate::magit::branch::Next::Done(Ok(_))
    ));
    assert_eq!(
        t09_git(t.dir.path(), &["rev-parse", "refs/heads/unmerged-br"]).trim(),
        unmerged_tip,
        "I10: untracked branch must not be rewound by spinoff"
    );
    t09_git(t.dir.path(), &["checkout", "-q", "main"]);
    t09_git(t.dir.path(), &["branch", "-D", "spun-untracked"]);

    // C7 + I4: `Op::RemoteTagopt` (`--no-tags`/`--tags`) succeeds with `--`, `ReadVar` validates choices,
    //          `C-u C-u` checks `extensions.worktreeConfig`!
    let tagopt = repo.configure_step(crate::magit::configure::Op::RemoteTagopt, &[]);
    assert!(
        matches!(tagopt, Ok(crate::magit::branch::Next::Done(Ok(ref m))) if m.contains("--no-tags")),
        "C7: RemoteTagopt must succeed with `--`: {tagopt:?}"
    );
    let bad_var = repo.configure_step(
        crate::magit::configure::Op::ReadVar(
            Box::new(crate::magit::configure::Op::PullRebase),
            false,
        ),
        &["not-a-valid-choice".into()],
    );
    assert!(bad_var.is_err(), "I4: ReadVar must reject invalid choice");
    let no_wt =
        repo.configure_step_with(crate::magit::configure::Op::PullRebase, &[], &[], None, 2);
    assert!(
        no_wt.is_err(),
        "I4: --worktree must fail clearly when extensions.worktreeConfig is off"
    );
    t09_git(
        t.dir.path(),
        &["config", "--local", "extensions.worktreeConfig", "true"],
    );
    let ok_wt =
        repo.configure_step_with(crate::magit::configure::Op::PullRebase, &[], &[], None, 2);
    assert!(
        matches!(ok_wt, Ok(crate::magit::branch::Next::Done(Ok(_)))),
        "I4: --worktree must succeed when extensions.worktreeConfig=true: {ok_wt:?}"
    );
    let wt_labels = repo.live_branch_config_labels('c', Some("main"));
    assert!(
        wt_labels
            .get(&('c', "R"))
            .is_some_and(|v| v.contains("*true*")),
        "I4: live labels must show --worktree value: {:?}",
        wt_labels.get(&('c', "R"))
    );

    // I1 + I2 + M8: `DeleteCurrentForce` skips unmerged prompt; `DeleteMany` excludes current branch;
    //               ambiguous local+remote branch requires `heads/` or `remotes/`!
    t09_git(t.dir.path(), &["checkout", "-q", "unmerged-br"]);
    t09_ask(&mut t, " mb<C-u>x", &["unmerged-br", "c"]);
    assert_eq!(
        t09_git(t.dir.path(), &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "main",
        "I1: C-u b x on unmerged current branch + c must checkout main & delete without unmerged confirm"
    );
    assert!(
        t09_git(t.dir.path(), &["branch", "--list", "unmerged-br"])
            .trim()
            .is_empty()
    );
    let only_cur = repo.branch_step(
        crate::magit::branch::Op::DeleteMany(vec!["refs/heads/main".into()], false),
        &[],
        &[],
    );
    assert!(
        matches!(only_cur, crate::magit::branch::Next::Done(Err(ref e)) if e.contains("current branch")),
        "I2: DeleteMany must exclude current branch: {only_cur:?}"
    );
    // M8: ambiguous local `origin/main` + remote `origin/main` requires prefix!
    t09_git(t.dir.path(), &["branch", "origin/main", "main"]);
    let ambig = repo.branch_step(
        crate::magit::branch::Op::Delete,
        &["origin/main".into()],
        &[],
    );
    assert!(
        matches!(ambig, crate::magit::branch::Next::Done(Err(ref e)) if e.contains("Ambiguous")),
        "M8: ambiguous branch must require heads/ or remotes/: {ambig:?}"
    );
    t09_git(t.dir.path(), &["branch", "-D", "origin/main"]);

    // I3: Pressing `C` from Fetch (`f`) on detached HEAD prompts for branch scope!
    t09_git(t.dir.path(), &["checkout", "--detach", "-q", "HEAD"]);
    t.keys(" mfC");
    magit_settle(&mut t);
    assert!(
        matches!(&t.s.ed.mode, Mode::Command(cl) if cl.prompt.contains("Configure branch")),
        "I3: f C on detached HEAD must prompt for branch scope, got {:?}",
        t.s.ed.mode
    );
    t.keys("<Esc>");
    t09_git(t.dir.path(), &["checkout", "-q", "main"]);

    // I9: `ls-remote` includes custom PR refs (`refs/pull/1/head`)!
    t09_git(bare.path(), &["update-ref", "refs/pull/1/head", &c1]);
    let next_rr = repo.branch_step(crate::magit::branch::Op::RemoteRef, &["".into()], &[]);
    assert!(
        matches!(next_rr, crate::magit::branch::Next::Ask(_, ref ps, _) if ps[0].contains("refs/pull/1/head")),
        "I9: RemoteRef must include custom refs/pull/1/head: {next_rr:?}"
    );
}
