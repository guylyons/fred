//! Magit acceptance scenarios, roadmap track 11 (docs/magit-roadmap.md).
#![allow(unused_imports)]
use super::*;
use std::process::Command;

struct T11OptionsGuard;
impl Drop for T11OptionsGuard {
    fn drop(&mut self) {
        crate::magit::options::set_for_test("");
        crate::magit::repo::set_test_global_config(None);
    }
}

fn t11_git(dir: &Path, args: &[&str]) -> String {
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

fn t11_setup(file: &str, body: &str) -> (T, crate::magit::repo::Repo, tempfile::TempDir) {
    let t = T::open(Some(file), Some(body));
    magit_repo(&t);
    let repo = crate::magit::repo::Repo::discover(t.dir.path()).unwrap();
    repo.read(&["config", "user.name", "Fred"]).unwrap();
    repo.read(&["config", "user.email", "fred@example.test"])
        .unwrap();
    repo.stage_file(Path::new(file)).unwrap();
    repo.read(&["commit", "-qm", "base commit"]).unwrap();
    let bare = tempfile::tempdir().unwrap();
    t11_git(bare.path(), &["init", "--bare", "-q", "-b", "main"]);
    t11_git(
        t.dir.path(),
        &["remote", "add", "origin", bare.path().to_str().unwrap()],
    );
    (t, repo, bare)
}

fn t11_ask(t: &mut T, cmd: &str, answers: &[&str]) {
    t.keys(cmd);
    magit_settle(t);
    for ans in answers {
        t.keys(&format!("{ans}<Enter>"));
        magit_settle(t);
    }
}

fn t11_is_err(t: &T) -> bool {
    t.s.ed.msg.as_ref().is_some_and(|m| m.1)
}

fn t11_menu_rows(t: &T) -> Vec<String> {
    match &t.s.ed.mode {
        Mode::Pick(p) => p.rows.iter().map(|r| r.text.clone()).collect(),
        other => panic!("expected Magit menu picker, got {other:?}"),
    }
}

/// Run `pending_git` via real `git`, assert success, then call `finish_git` and settle.
fn t11_run_pending_git(t: &mut T) -> Vec<Vec<String>> {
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

#[test]
fn magit_t11_tag_create_release_delete_and_prune() {
    let _opts = T11OptionsGuard;
    let (mut t, repo, bare) = t11_setup("f.txt", "base\n");
    let base_sha = t11_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    fs::write(t.dir.path().join("f.txt"), "second\n").unwrap();
    repo.stage_file(Path::new("f.txt")).unwrap();
    repo.read(&["commit", "-qm", "second commit"]).unwrap();
    t11_git(t.dir.path(), &["push", "-q", "-u", "origin", "main"]);

    // 1. Open `magit-tag` (`Space m t` -> `'t'`): verify `-u` is right after `-s` in Arguments,
    //    `magit-openpgp-default-signing-key` defaults `--local-user=`, and toggle all 5 infixes!
    crate::magit::options::set_for_test(r#"magit-openpgp-default-signing-key = "KEY123""#);
    t.keys(" mt");
    assert_eq!(t.s.ed.magit_menu, Some('t'));
    assert!(
        t.msg().contains("x delete") && t.msg().contains("-u"),
        "menu_help('t') must advertise x delete and -u: {}",
        t.msg()
    );
    let rows = t11_menu_rows(&t);
    let sign_idx = rows.iter().position(|r| r.contains(": -s  ")).unwrap();
    let user_idx = rows.iter().position(|r| r.contains(": -u  ")).unwrap();
    assert_eq!(
        user_idx,
        sign_idx + 1,
        "-u must immediately follow -s in Arguments: {rows:?}"
    );
    t.keys("-f-e-a-s-u");
    assert!(
        matches!(t.s.ed.mode, Mode::Command(ref cl) if cl.prompt.contains("default KEY123")),
        "--local-user= must show magit-openpgp-default-signing-key default: {:?}",
        t.s.ed.mode
    );
    t.keys("<Enter>");
    let t_args = crate::magit::menu_arguments(&t.s.ed, 't');
    for want in [
        "--force",
        "--edit",
        "--annotate",
        "--sign",
        "--local-user=KEY123",
    ] {
        assert!(
            t_args.contains(&want.to_owned()),
            "missing {want}: {t_args:?}"
        );
    }
    t.keys("<Esc>");
    crate::magit::options::set_for_test("");

    // 2. `magit-tag-create` (`t t`): contextual commit at point from Log buffer + `Next::GitEditor`!
    t.keys(" mll");
    magit_settle(&mut t);
    let base_short = &base_sha[..7];
    let base_line =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .position(|r| r.text.contains(base_short))
            .expect("base commit row in log");
    t.s.ed.set_cursor(base_line, 0);
    t.keys(" mtt");
    magit_settle(&mut t);
    t.keys("v0.1.0<Enter>");
    magit_settle(&mut t);
    assert!(
        matches!(t.s.ed.mode, Mode::Command(ref cl) if cl.prompt.contains(&base_sha) || cl.prompt.contains(base_short)),
        "Place tag on must default to commit at point: {:?}",
        t.s.ed.mode
    );
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert!(
        t.s.pending_git.as_ref().is_some_and(|inv| inv.editor),
        "tag create must run with editor: true"
    );
    let ran = t11_run_pending_git(&mut t);
    assert_eq!(ran[0][0], "tag");
    assert_eq!(ran[0][1], "--");
    assert_eq!(ran[0][2], "v0.1.0");
    assert_eq!(
        t11_git(t.dir.path(), &["rev-parse", "v0.1.0"]).trim(),
        base_sha
    );

    // 3. `C-u t` (`--annotate` prefix arg) + one-shot `-f` isolation!
    t11_ask(&mut t, " mt-f<C-u>t", &["v0.1.0", "HEAD"]);
    let inv = t.s.pending_git.take().expect("annotated tag invocation");
    assert!(inv.editor);
    let argv: Vec<String> = inv
        .args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert!(
        argv.contains(&"--annotate".to_owned()),
        "C-u must add --annotate: {argv:?}"
    );
    assert!(
        argv.contains(&"--force".to_owned()),
        "one-shot -f included: {argv:?}"
    );
    // Subsequent direct `:Magit magit-tag-create` must NOT inherit one-shot `--force`!
    t11_ask(
        &mut t,
        ":Magit magit-tag-create<Enter>",
        &["v0.2.0", "HEAD"],
    );
    let ran = t11_run_pending_git(&mut t);
    assert!(
        !ran[0].contains(&"--force".to_owned()),
        "no leaked --force: {ran:?}"
    );
    assert!(
        !ran[0].contains(&"--annotate".to_owned()),
        "no leaked --annotate: {ran:?}"
    );

    // Validation errors: invalid tag name & unknown revision.
    t11_ask(&mut t, " mtt", &["-bad", "HEAD"]);
    assert!(t11_is_err(&t), "leading - tag must error");
    t11_ask(&mut t, " mtt", &["oktag", "no-such-rev"]);
    assert!(t11_is_err(&t), "unknown revision must error");

    // 4. `magit-tag-release` (`t r`):
    //    First release (after deleting lightweight v0.1.0/v0.2.0) -> auto-adds `--edit`, no `-m` when lightweight,
    //    AND opens `Kind::Refs("HEAD", ...)` via `After::ShowRefs`!
    t11_git(t.dir.path(), &["tag", "-d", "v0.1.0", "v0.2.0"]);
    t11_ask(&mut t, " mtr", &["v1.0.0"]);
    let inv = t.s.pending_git.take().expect("first release invocation");
    assert!(inv.editor);
    let argv: Vec<String> = inv
        .args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(argv, ["tag", "--edit", "--", "v1.0.0"]);
    assert!(matches!(inv.after, Some(crate::magit::repo::After::ShowRefs(ref h)) if h == "HEAD"));
    // Run an annotated v1.0.0 directly to seed previous release message, then test derived annotated v1.1.0!
    t11_git(t.dir.path(), &["tag", "-a", "-m", "MyApp 1.0.0", "v1.0.0"]);
    t11_git(
        t.dir.path(),
        &[
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "Release version 1.1.0",
        ],
    );
    t.keys(" mt-ar");
    magit_settle(&mut t);
    assert!(
        t.s.pending_git.as_ref().is_some_and(|inv| inv.editor),
        "annotated release must set editor: true"
    );
    let ran = t11_run_pending_git(&mut t);
    assert_eq!(
        ran,
        vec![vec![
            "tag",
            "--annotate",
            "-m",
            "MyApp 1.1.0",
            "--",
            "v1.1.0"
        ]]
    );
    // `After::ShowRefs("HEAD")` must open a Refs buffer!
    assert!(
        matches!(
            t.s.ed.magit.as_ref().map(|v| &v.kind),
            Some(crate::magit::Kind::Refs(h, ..)) if h == "HEAD"
        ),
        "magit-tag-release must open Refs buffer afterwards, got {:?}",
        t.s.ed.magit.as_ref().map(|v| &v.kind)
    );
    assert_eq!(
        t11_git(t.dir.path(), &["tag", "-n1", "v1.1.0"]).trim(),
        "v1.1.0          MyApp 1.1.0"
    );

    // 5. `magit-tag-delete`:
    //    (a) Direct `x` on a tag row in `Kind::Refs` defaults prompt to THAT tag!
    let v110_row =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .refnames
            .iter()
            .find_map(|(&line, r)| (r == "refs/tags/v1.1.0").then_some(line))
            .expect("v1.1.0 row in Refs");
    t.s.ed.set_cursor(v110_row, 0);
    t.keys("x");
    magit_settle(&mut t);
    assert!(
        matches!(t.s.ed.mode, Mode::Command(ref cl) if cl.prompt.contains("default v1.1.0")),
        "x on tag in Refs must default to v1.1.0: {:?}",
        t.s.ed.mode
    );
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert!(
        repo.read(&["rev-parse", "--verify", "-q", "refs/tags/v1.1.0"])
            .is_err()
    );

    //    (b) `Kind::Tags` (`t l`): `x` single-tag delete + Visual `V j x` & Visual `V j t x` multi-tag delete!
    t11_git(t.dir.path(), &["tag", "alpha"]);
    t11_git(t.dir.path(), &["tag", "beta"]);
    t11_git(t.dir.path(), &["tag", "gamma"]);
    t.keys(" mtl");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.magit.as_ref().map(|v| &v.kind),
        Some(&crate::magit::Kind::Tags)
    );
    let alpha_row =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .refnames
            .iter()
            .find_map(|(&l, r)| (r == "refs/tags/alpha").then_some(l))
            .expect("alpha in Kind::Tags");
    // Visual select alpha + beta and press `x` -> confirms even if `magit-no-confirm = ["delete"]`!
    crate::magit::options::set_for_test(r#"magit-no-confirm = ["delete"]"#);
    t.s.ed.set_cursor(alpha_row, 0);
    t.keys("Vjx");
    magit_settle(&mut t);
    assert!(
        matches!(t.s.ed.mode, Mode::Command(ref cl) if cl.prompt.contains("Delete 2 tags") && cl.prompt.contains("alpha") && cl.prompt.contains("beta")),
        "Visual multi-tag delete must confirm with tag list: {:?}",
        t.s.ed.mode
    );
    // Abort on `n`:
    t.keys("n<Enter>");
    magit_settle(&mut t);
    assert!(
        repo.read(&["rev-parse", "--verify", "-q", "refs/tags/alpha"])
            .is_ok()
    );
    // Now Visual `V j t x` and confirm `y`:
    t.s.ed.set_cursor(alpha_row, 0);
    t.keys("Vjtx");
    magit_settle(&mut t);
    t.keys("y<Enter>");
    magit_settle(&mut t);
    assert!(
        repo.read(&["rev-parse", "--verify", "-q", "refs/tags/alpha"])
            .is_err()
    );
    assert!(
        repo.read(&["rev-parse", "--verify", "-q", "refs/tags/beta"])
            .is_err()
    );
    assert!(
        repo.read(&["rev-parse", "--verify", "-q", "refs/tags/gamma"])
            .is_ok()
    );
    crate::magit::options::set_for_test("");

    // 6. `magit-tag-prune` (`t p`): local-only & remote-only tags, preview prompt, decline remote keeps report, then delete remote!
    t11_git(t.dir.path(), &["push", "-q", "origin", "v1.0.0"]);
    let other = tempfile::tempdir().unwrap();
    t11_git(
        other.path(),
        &["clone", "-q", bare.path().to_str().unwrap(), "."],
    );
    t11_git(other.path(), &["tag", "rem-only"]);
    t11_git(other.path(), &["push", "-q", "origin", "rem-only"]);
    t11_git(t.dir.path(), &["tag", "loc-only-1"]);
    t11_git(t.dir.path(), &["tag", "loc-only-2"]);
    // Press `t p`, accept default `origin`, confirm deleting local tags, decline remote first:
    t.keys(" mtp");
    magit_settle(&mut t);
    assert!(
        matches!(t.s.ed.mode, Mode::Command(ref cl) if cl.prompt.contains("default origin")),
        "prune must default to current remote origin: {:?}",
        t.s.ed.mode
    );
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert!(
        matches!(t.s.ed.mode, Mode::Command(ref cl) if cl.prompt.contains("locally") && cl.prompt.contains("loc-only-1")),
        "local prune prompt must preview tags: {:?}",
        t.s.ed.mode
    );
    t.keys("y<Enter>");
    magit_settle(&mut t);
    assert!(
        matches!(t.s.ed.mode, Mode::Command(ref cl) if cl.prompt.contains("Delete rem-only from remote")),
        "remote prune prompt expected: {:?}",
        t.s.ed.mode
    );
    t.keys("n<Enter>");
    magit_settle(&mut t);
    assert!(
        t.msg().contains("Deleted 3 local tags; kept remote tags"),
        "must report local deletions when keeping remote tags: {}",
        t.msg()
    );
    // Run prune again and accept remote deletion!
    t11_ask(&mut t, " mtp", &["", "y"]);
    let ran = t11_run_pending_git(&mut t);
    assert_eq!(
        ran,
        vec![vec!["push", "--", "origin", ":refs/tags/rem-only"]]
    );
    assert!(
        !t11_git(bare.path(), &["tag"]).contains("rem-only"),
        "rem-only must be deleted on bare remote"
    );
    // Prune when synced -> clean message!
    t11_ask(&mut t, " mtp", &[""]);
    assert!(
        t.msg().contains("Same tags exist locally and remotely"),
        "synced prune msg: {}",
        t.msg()
    );
}

#[test]
fn magit_t11_notes_config_edit_merge_prune_and_display() {
    let _opts = T11OptionsGuard;
    let global_cfg = tempfile::NamedTempFile::new().unwrap();
    crate::magit::repo::set_test_global_config(Some(global_cfg.path().to_path_buf()));

    let (mut t, repo, _bare) = t11_setup("f.txt", "base\n");
    let head_sha = t11_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();

    // 1. Open `magit-notes` (`Space m T` -> `'N'`): verify non-merging layout, help, live labels, `-r` before `-s`, hidden `a`!
    t.keys(" mT");
    assert_eq!(t.s.ed.magit_menu, Some('N'));
    assert!(
        t.msg().contains("Notes:") && t.msg().contains("core.notesRef"),
        "menu_help('N') expected: {}",
        t.msg()
    );
    let rows = t11_menu_rows(&t);
    assert!(
        rows.iter()
            .any(|r| r.contains(": c  core.notesRef [unset]")),
        "c shows core.notesRef + live label: {rows:?}"
    );
    assert!(
        !rows.iter().any(|r| r.contains(": a  ")),
        "a (Abort merge) must be hidden when not merging: {rows:?}"
    );
    let ref_idx = rows.iter().position(|r| r.contains(": -r  ")).unwrap();
    let strat_idx = rows.iter().position(|r| r.contains(": -s  ")).unwrap();
    assert!(ref_idx < strat_idx, "-r must come before -s: {rows:?}");

    // 2. Toggle `-n`, `-r` (with normalization), `-s`, AND configure `c`, `d`, `C`, `D` with `:transient t` reopen!
    t.keys("-n-s");
    assert!(crate::magit::menu_arguments(&t.s.ed, 'N').contains(&"--dry-run".to_owned()));
    assert!(crate::magit::menu_arguments(&t.s.ed, 'N').contains(&"--strategy=manual".to_owned()));
    // Local `c` (`core.notesRef`) sets `--local`, reopens `'N'`, preserves `-n`/`-s`, updates live label!
    t.keys("c");
    magit_settle(&mut t);
    t.keys("review<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t.s.ed.magit_menu,
        Some('N'),
        "c must reopen 'N' (:transient t)"
    );
    assert!(
        crate::magit::menu_arguments(&t.s.ed, 'N').contains(&"--dry-run".to_owned()),
        ":transient t must preserve active -n"
    );
    assert!(
        t11_menu_rows(&t)
            .iter()
            .any(|r| r.contains(": c  core.notesRef [review]")),
        "live label updated to [review]: {:?}",
        t11_menu_rows(&t)
    );
    assert_eq!(
        t11_git(t.dir.path(), &["config", "--local", "core.notesRef"]).trim(),
        "refs/notes/review"
    );
    // Local `d` (`notes.displayRef`, comma-separated including glob) + live label!
    t.keys("d");
    magit_settle(&mut t);
    t.keys("commits, refs/notes/extra*<Enter>");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit_menu, Some('N'));
    assert_eq!(
        t11_git(
            t.dir.path(),
            &["config", "--local", "--get-all", "notes.displayRef"]
        )
        .lines()
        .collect::<Vec<_>>(),
        vec!["refs/notes/commits", "refs/notes/extra*"]
    );
    // Global `C` & `D` write ONLY to isolated `global_cfg` and stay separate from `--local`!
    t.keys("C");
    magit_settle(&mut t);
    t.keys("globalnotes<Enter>");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit_menu, Some('N'));
    assert!(
        t11_menu_rows(&t)
            .iter()
            .any(|r| r.contains(": C  core.notesRef [globalnotes]")),
        "global C label updated: {:?}",
        t11_menu_rows(&t)
    );
    t.keys("D");
    magit_settle(&mut t);
    t.keys("gdisp<Enter>");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit_menu, Some('N'));
    assert!(
        fs::read_to_string(global_cfg.path())
            .unwrap()
            .contains("refs/notes/globalnotes"),
        "global config written to temp file"
    );
    assert!(
        fs::read_to_string(global_cfg.path())
            .unwrap()
            .contains("refs/notes/gdisp")
    );
    // Unset local `c` (empty input -> "Unset core.notesRef"), verifying local label becomes `[unset]` even though global is set!
    t.keys("c");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    assert_eq!(t.s.ed.magit_menu, Some('N'));
    assert!(t.msg().contains("Unset core.notesRef"), "{}", t.msg());
    assert!(
        t11_menu_rows(&t)
            .iter()
            .any(|r| r.contains(": c  core.notesRef [unset]")),
        "local core.notesRef must NOT leak global value: {:?}",
        t11_menu_rows(&t)
    );
    // Unset global C & D cleanly too, and verify `-r` normalizes short name `custom` -> `--ref=refs/notes/custom`!
    t.keys("C");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    t.keys("D");
    magit_settle(&mut t);
    t.keys("<Enter>");
    magit_settle(&mut t);
    t.keys("-rcustom<Enter>");
    assert!(
        crate::magit::menu_arguments(&t.s.ed, 'N').contains(&"--ref=refs/notes/custom".to_owned()),
        "-r must normalize short name to refs/notes/custom: {:?}",
        crate::magit::menu_arguments(&t.s.ed, 'N')
    );

    // 3. `magit-notes-edit` (`T`) & `magit-notes-remove` (`r`) with `--ref=` + one-shot arg reset + contextual default!
    t.keys("T");
    magit_settle(&mut t);
    assert!(
        matches!(t.s.ed.mode, Mode::Command(ref cl) if cl.prompt.contains("default main")),
        "notes edit must default to current branch main: {:?}",
        t.s.ed.mode
    );
    t.keys("<Enter>");
    magit_settle(&mut t);
    let inv = t.s.pending_git.take().expect("notes edit invocation");
    assert!(inv.editor);
    let argv: Vec<String> = inv
        .args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        argv,
        [
            "notes",
            "--ref=refs/notes/custom",
            "edit",
            "--end-of-options",
            "main"
        ]
    );
    // Add real notes in `commits`, `review`, and `extra1`, then check revision buffer displays ALL active `notes.displayRef`!
    t11_git(
        t.dir.path(),
        &["notes", "add", "-m", "default note", "HEAD"],
    );
    t11_git(
        t.dir.path(),
        &[
            "notes",
            "--ref=refs/notes/extra1",
            "add",
            "-m",
            "extra note body",
            "HEAD",
        ],
    );
    t11_ask(&mut t, " mdc", &[&head_sha]);
    let patch_text: String =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .map(|r| r.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
    assert!(
        patch_text.contains("Notes:\n    default note"),
        "revision buffer must show default Notes:\n{patch_text}"
    );
    assert!(
        patch_text.contains("Notes (extra1):\n    extra note body"),
        "revision buffer must show notes.displayRef glob Notes (extra1):\n{patch_text}"
    );

    // Remove note in `extra1` via `T -r extra1 r` (and verify subsequent `T r` does NOT inherit `--ref=extra1`)!
    t11_ask(&mut t, " mT-rextra1<Enter>r", &[""]);
    let ran = t11_run_pending_git(&mut t);
    assert_eq!(
        ran,
        vec![vec![
            "notes",
            "--ref=refs/notes/extra1",
            "remove",
            "--end-of-options",
            &head_sha
        ]]
    );
    assert!(
        repo.read(&["notes", "--ref=refs/notes/extra1", "show", &head_sha])
            .is_err()
    );

    // 4. `magit-notes-prune` (`p`) with `-n` (`--dry-run`) and without!
    t.keys(" mT-np");
    magit_settle(&mut t);
    assert_eq!(
        t11_run_pending_git(&mut t),
        vec![vec!["notes", "prune", "--dry-run"]]
    );
    t.keys(" mTp");
    magit_settle(&mut t);
    assert_eq!(t11_run_pending_git(&mut t), vec![vec!["notes", "prune"]]);

    // 5. `magit-notes-merge` (`m`), dynamic merging menu (`c` Commit merge, `a` Abort merge, hiding `-n/-r/-s/T/r/m/p`),
    //    AND `:Magit magit-core.notesRef` NOT silently committing during a merge!
    t11_git(
        t.dir.path(),
        &[
            "notes",
            "--ref=refs/notes/other",
            "add",
            "-m",
            "conflicting note",
            "HEAD",
        ],
    );
    // Start a real conflicting notes merge (`--strategy=manual` -> leaves NOTES_MERGE_WORKTREE populated)!
    t11_ask(&mut t, " mT-sm", &["other"]);
    let inv = t.s.pending_git.take().expect("notes merge invocation");
    assert!(inv.editor);
    let argv: Vec<String> = inv
        .args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(argv, ["notes", "merge", "--strategy=manual", "other"]);
    // Execute git notes merge (expect exit 1 conflict so NOTES_MERGE_WORKTREE is populated).
    let merge_res = inv.repo.run(&inv.args, None);
    assert!(merge_res.is_err(), "manual conflict expected");
    assert!(repo.notes_merging(), "NOTES_MERGE_WORKTREE must be active");

    // Reopen `'N'` while merging: `c` is "Commit merge", `a` is shown, `-n/-r/-s/T/r/m/p` are hidden!
    t.keys(" mT");
    let m_rows = t11_menu_rows(&t);
    assert!(
        m_rows.iter().any(|r| r.contains(": c  Commit merge")),
        "merging menu c must be Commit merge: {m_rows:?}"
    );
    assert!(
        m_rows.iter().any(|r| r.contains(": a  Abort merge")),
        "merging menu must show a Abort merge: {m_rows:?}"
    );
    for hidden in [
        ": -n ", ": -r ", ": -s ", ": T  ", ": r  ", ": m  ", ": p  ",
    ] {
        assert!(
            !m_rows.iter().any(|r| r.contains(hidden)),
            "{hidden} must be hidden while merging: {m_rows:?}"
        );
    }
    t.keys("<Esc>");

    // Direct `:Magit magit-core.notesRef` while merging must prompt to configure core.notesRef, NOT commit the merge!
    t.keys(":Magit magit-core.notesRef<Enter>");
    magit_settle(&mut t);
    assert!(
        matches!(t.s.ed.mode, Mode::Command(ref cl) if cl.prompt.contains("core.notesRef")),
        ":Magit magit-core.notesRef during merge must NOT commit merge: {:?}",
        t.s.ed.mode
    );
    t.keys("<Esc>");

    // `m T c` while merging runs `git notes merge --commit`, and `m T a` runs `git notes merge --abort`!
    t.keys(" mTa");
    magit_settle(&mut t);
    assert_eq!(
        t11_run_pending_git(&mut t),
        vec![vec!["notes", "merge", "--abort"]]
    );
    assert!(!repo.notes_merging());

    // Start conflict again and resolve + commit via `m T c`!
    let _ = repo.read(&["notes", "merge", "--strategy=manual", "other"]);
    assert!(repo.notes_merging());
    t.keys(" mTc");
    magit_settle(&mut t);
    let inv = t.s.pending_git.take().expect("notes merge --commit");
    assert!(inv.editor);
    let argv: Vec<String> = inv
        .args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(argv, ["notes", "merge", "--commit"]);
    let res = inv.repo.run(&inv.args, None).map(|_| ());
    assert!(res.is_ok(), "notes merge --commit failed: {res:?}");
    t.s.finish_git(inv, res);
    magit_settle(&mut t);
    assert!(!repo.notes_merging());

    // 6. `C-u C-u` (`--worktree`) config scope on `core.notesRef` when `extensions.worktreeConfig = true`!
    t11_git(
        t.dir.path(),
        &["config", "--local", "extensions.worktreeConfig", "true"],
    );
    t11_ask(&mut t, " mT<C-u><C-u>c", &["wtnotes"]);
    assert_eq!(
        t11_git(t.dir.path(), &["config", "--worktree", "core.notesRef"]).trim(),
        "refs/notes/wtnotes"
    );
}

#[test]
fn magit_t11_review_regressions() {
    let _opts = T11OptionsGuard;
    let global_cfg = tempfile::NamedTempFile::new().unwrap();
    crate::magit::repo::set_test_global_config(Some(global_cfg.path().to_path_buf()));

    let (mut t, repo, _bare) = t11_setup("f.txt", "base\n");
    let head_sha = t11_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    t11_git(t.dir.path(), &["tag", "t1"]);
    t11_git(t.dir.path(), &["tag", "t2"]);

    // 1. C1: `magit_visual_tags` must NOT leak across non-tag actions (`V j t l` then `t x`)!
    t.keys(" mtl");
    magit_settle(&mut t);
    let t1_row =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .refnames
            .iter()
            .find_map(|(&l, r)| (r == "refs/tags/t1").then_some(l))
            .expect("t1 row");
    t.s.ed.set_cursor(t1_row, 0);
    // Select t1+t2, open `'t'`, press `l` (Action::Tags, NOT Action::Tag) -> clears magit_visual_tags!
    t.keys("Vjtl");
    magit_settle(&mut t);
    assert!(
        t.s.ed.magit_visual_tags.is_none(),
        "C1: non-Action::Tag must clear magit_visual_tags"
    );
    // Visual mixed selection (heading row 0 + tag row 1) must NOT trigger multi-tag delete!
    t.s.ed.set_cursor(0, 0);
    t.keys("Vjx<Esc>");
    magit_settle(&mut t);
    assert!(
        repo.read(&["rev-parse", "--verify", "-q", "refs/tags/t1"])
            .is_ok(),
        "T5: mixed heading+tag Visual selection must not delete tags"
    );

    // 2. S1 & T4: `-u` (`--local-user=`) ignores empty & whitespace-only input when default signing key is unset!
    t.keys(" mt-u<Enter>-u   <Enter>");
    assert!(
        !crate::magit::menu_arguments(&t.s.ed, 't')
            .iter()
            .any(|a| a.starts_with("--local-user=")),
        "S1: empty or whitespace --local-user= must not be stored"
    );
    t.keys("<Esc>");

    // 3. T3: `magit-tag-release` branches:
    //    - `"Release version "` (empty version) treated as non-release commit
    //    - First release with `-a` auto-adds `--edit` AND derives `-m "<Repo> 1.0.0"`
    //    - Failed `git tag` does NOT open `Kind::Refs`!
    t11_git(
        t.dir.path(),
        &["commit", "-q", "--allow-empty", "-m", "Release version "],
    );
    t.keys(" mt-ar");
    magit_settle(&mut t);
    assert!(
        matches!(t.s.ed.mode, Mode::Command(ref cl) if cl.prompt == "Create first release tag: "),
        "T3: empty 'Release version ' must not produce bogus default: {:?}",
        t.s.ed.mode
    );
    t.keys("v1.0.0<Enter>");
    magit_settle(&mut t);
    let inv = t.s.pending_git.take().expect("first annotated release");
    let argv: Vec<String> = inv
        .args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert!(argv.contains(&"--annotate".to_owned()), "{argv:?}");
    assert!(argv.contains(&"--edit".to_owned()), "{argv:?}");
    assert!(argv.contains(&"-m".to_owned()), "{argv:?}");
    // Simulate failed `git tag` -> finish_git with Err must NOT open Kind::Refs!
    t.s.finish_git(inv, Err("simulated tag failure".into()));
    magit_settle(&mut t);
    assert!(
        !matches!(
            t.s.ed.magit.as_ref().map(|v| &v.kind),
            Some(crate::magit::Kind::Refs(..))
        ),
        "T3: failed git tag must not open Kind::Refs"
    );

    // 4. T5: `t x` in `Kind::Patch` defaults to exact tag on that commit via `describe --exact-match`!
    t.s.ed.set_cursor(0, 0);
    t11_ask(&mut t, " mdc", &[&head_sha]);
    assert!(
        matches!(
            t.s.ed.magit.as_ref().map(|v| &v.kind),
            Some(crate::magit::Kind::Patch(id)) if id == &head_sha
        ),
        "expected Patch buffer for head_sha, got {:?}",
        t.s.ed.magit.as_ref().map(|v| &v.kind)
    );
    t.keys(" mtx");
    magit_settle(&mut t);
    assert!(
        matches!(t.s.ed.mode, Mode::Command(ref cl) if cl.prompt.contains("default t1") || cl.prompt.contains("default t2")),
        "T5: t x in Patch buffer must default to tag on commit: {:?}",
        t.s.ed.mode
    );
    t.keys("<Esc>");

    // 5. C2 & T6: One-shot `'N'` menu arg leak on prompt cancel (`m T -n c <Esc>`) and invalid input (`m T -n c -bad<Enter>`)!
    t.keys(" mT-nc");
    magit_settle(&mut t);
    t.keys("<Esc>");
    t.keys(":Magit magit-notes-prune<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t11_run_pending_git(&mut t),
        vec![vec!["notes", "prune"]],
        "C2: cancelling config prompt must reset one-shot -n in 'N'"
    );
    t11_ask(&mut t, " mT-nc", &["-bad"]);
    assert!(t11_is_err(&t), "invalid notes ref must error");
    t.keys(":Magit magit-notes-prune<Enter>");
    magit_settle(&mut t);
    assert_eq!(
        t11_run_pending_git(&mut t),
        vec![vec!["notes", "prune"]],
        "C2: failed config prompt must reset one-shot -n in 'N'"
    );

    // 6. T1: One-shot `--ref=` reset after `m T -r custom r`!
    t11_git(
        t.dir.path(),
        &[
            "notes",
            "--ref=refs/notes/custom",
            "add",
            "-m",
            "c-note",
            "HEAD",
        ],
    );
    t11_ask(&mut t, " mT-rcustom<Enter>r", &["HEAD"]);
    let ran1 = t11_run_pending_git(&mut t);
    assert_eq!(
        ran1,
        vec![vec![
            "notes",
            "--ref=refs/notes/custom",
            "remove",
            "--end-of-options",
            "HEAD"
        ]]
    );
    t11_ask(&mut t, ":Magit magit-notes-remove<Enter>", &["HEAD"]);
    let inv2 = t.s.pending_git.take().expect("second notes remove");
    let argv2: Vec<String> = inv2
        .args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert!(
        !argv2.iter().any(|a| a.starts_with("--ref=")),
        "T1: one-shot --ref= must not leak into subsequent magit-notes-remove: {argv2:?}"
    );

    // 7. I3: Prefix-style `notes.displayRef = refs/notes/` expands all notes in revision buffer!
    t11_git(
        t.dir.path(),
        &[
            "notes",
            "--ref=refs/notes/team",
            "add",
            "-m",
            "team note",
            "HEAD",
        ],
    );
    t11_git(
        t.dir.path(),
        &["config", "--local", "notes.displayRef", "refs/notes/"],
    );
    let rev_head = t11_git(t.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();
    t.keys(" ms");
    magit_settle(&mut t);
    t11_ask(&mut t, " mdc", &[&rev_head]);
    let patch_text: String =
        t.s.ed
            .magit
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .map(|r| r.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
    assert!(
        patch_text.contains("Notes (team):\n    team note"),
        "I3: namespace-prefix notes.displayRef must render Notes (team):\n{patch_text}"
    );

    // 8. C3, I1 & T2: Direct `:Magit magit-notes-merge-commit` / `-abort` idle errors,
    //    merging menu group `"Actions (merging): c  Commit merge"` (no `[...]`),
    //    blocked edit/remove/merge/prune while merging, and direct `:Magit magit-notes-merge-commit`!
    t.keys(":Magit magit-notes-merge-commit<Enter>");
    magit_settle(&mut t);
    assert!(t11_is_err(&t) && t.msg().contains("No notes merge in progress"));
    t.keys(":Magit magit-notes-merge-abort<Enter>");
    magit_settle(&mut t);
    assert!(t11_is_err(&t) && t.msg().contains("No notes merge in progress"));

    t11_git(t.dir.path(), &["notes", "add", "-m", "main note", "HEAD"]);
    t11_git(
        t.dir.path(),
        &[
            "notes",
            "--ref=refs/notes/alt",
            "add",
            "-m",
            "alt note",
            "HEAD",
        ],
    );
    let _ = repo.read(&["notes", "merge", "--strategy=manual", "alt"]);
    assert!(repo.notes_merging());
    t.keys(" mT");
    let m_rows = t11_menu_rows(&t);
    assert!(
        m_rows
            .iter()
            .any(|r| r == "Actions (merging): c  Commit merge"),
        "I1: merging c must render in Actions (merging) without config label: {m_rows:?}"
    );
    t.keys("<Esc>");
    t.keys(":Magit magit-notes-edit<Enter>");
    magit_settle(&mut t);
    assert!(t11_is_err(&t) && t.msg().contains("A notes merge is in progress"));
    t.keys(":Magit magit-notes-merge-commit<Enter>");
    magit_settle(&mut t);
    let ran_mc = t11_run_pending_git(&mut t);
    assert_eq!(ran_mc, vec![vec!["notes", "merge", "--commit"]]);
    assert!(!repo.notes_merging());

    // 9. T6 & M1: `C-u C-u c` without `extensions.worktreeConfig = true` errors cleanly!
    t.keys(" mT<C-u><C-u>c");
    magit_settle(&mut t);
    assert!(
        t11_is_err(&t) && t.msg().contains("extensions.worktreeConfig"),
        "M1: C-u C-u c without worktreeConfig must error: {:?}",
        t.s.ed.msg
    );

    // 10. I5: `magit_config_labels` cleared on `<Esc>` so stale labels never leak!
    t.keys(" mT<Esc>");
    assert!(
        t.s.ed.magit_config_labels.is_empty(),
        "I5: Esc must clear magit_config_labels"
    );
}
