//! Structured, repository-anchored workflow commands.
use super::repo::{GitInvocation, Repo};
use std::ffi::OsString;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Stash,
    StashUntracked,
    StashStaged,
    StashKeepIndex,
    StashWorktree,
    SnapshotBoth,
    SnapshotIndex,
    SnapshotWorktree,
    StashApply,
    CreateBranch,
    CreateSwitch,
    RenameBranch,
    DeleteBranch,
    Tag,
    Amend,
    Fixup,
    Merge,
    Squash,
    MergeContinue,
    MergeAbort,
    Rebase,
    RebaseContinue,
    RebaseSkip,
    RebaseAbort,
    CherryPick,
    CherryContinue,
    CherrySkip,
    CherryAbort,
    Revert,
    RevertContinue,
    RevertSkip,
    RevertAbort,
}
impl Operation {
    pub fn prompt(self) -> Option<&'static str> {
        use Operation::*;
        match self {
            Stash | StashUntracked | StashStaged | StashKeepIndex | StashWorktree => {
                Some("Stash message (default: On…:…): ")
            }
            StashApply => Some("Stash reference: "),
            CreateBranch | CreateSwitch | RenameBranch | DeleteBranch => Some("Branch name: "),
            Tag => Some("Tag name: "),
            Fixup | Merge | Squash | Rebase | CherryPick | Revert => Some("Commit or revision: "),
            _ => None,
        }
    }
}
impl Repo {
    /// Magit's stash-create plumbing: construct saved trees in a private index,
    /// publish the recoverable object before changing any worktree files.
    pub fn save_stash(
        &self,
        operation: Operation,
        message: &str,
        args: &[String],
    ) -> Result<(), String> {
        use Operation::*;
        // magit-stash-save's INDEX, WORKTREE and KEEP for each command.
        let (index, worktree, keep) = match operation {
            Stash | StashUntracked => (true, true, ""),
            StashStaged => (true, false, "worktree"),
            StashKeepIndex => (true, true, "index"),
            StashWorktree => (false, true, "index"),
            SnapshotBoth => (true, true, "all"),
            SnapshotIndex => (true, false, "all"),
            SnapshotWorktree => (false, true, "all"),
            _ => return Err("invalid source stash operation".into()),
        };
        if args
            .iter()
            .any(|a| a != "--all" && a != "--include-untracked")
        {
            return Err("invalid stash argument".into());
        }
        if self.read(&["rev-parse", "--verify", "HEAD"]).is_err() {
            return Err("You do not have the initial commit yet".into());
        }
        let snapshot = self.status()?;
        let all = args.iter().any(|a| a == "--all");
        let untracked = worktree && (!args.is_empty() || operation == StashUntracked);
        let files = if untracked {
            if all {
                self.read(&["ls-files", "--others", "-z"])?
            } else {
                self.read(&["ls-files", "--others", "--exclude-standard", "-z"])?
            }
        } else {
            vec![]
        };
        if snapshot.entries.iter().any(|e| e.conflict) {
            return Err("Cannot save the current index state".into());
        }
        if !snapshot
            .entries
            .iter()
            .any(|e| (index && e.staged) || (worktree && e.unstaged))
            && files.is_empty()
        {
            return Err(format!(
                "No {} changes to save",
                match (index, worktree) {
                    (false, _) => "unstaged",
                    (_, false) => "staged",
                    _ => "local",
                }
            ));
        }
        let head = String::from_utf8_lossy(&self.read(&["rev-parse", "--verify", "HEAD"])?)
            .trim()
            .to_owned();
        let summary = String::from_utf8_lossy(&self.read(&["log", "-1", "--format=%h %s"])?)
            .trim()
            .to_owned();
        let branch = self.read(&["symbolic-ref", "--short", "-q", "HEAD"]);
        let branch = branch.map_or("(no branch)".into(), |b| {
            String::from_utf8_lossy(&b).trim().to_owned()
        });
        let summary = format!("{branch}: {summary}");
        let message = if keep == "all" {
            format!("WIP on {summary}")
        } else if message.is_empty() {
            format!("On {summary}")
        } else {
            message.to_owned()
        };
        let staged_tree = String::from_utf8_lossy(&self.read(&["write-tree"])?)
            .trim()
            .to_owned();
        let base = if index {
            head.clone()
        } else {
            self.stash_commit(&staged_tree, &[&head], "pre-stash index")?
        };
        let saved_index =
            self.stash_commit(&staged_tree, &[&base], &format!("index on {summary}"))?;
        let temporary = StashIndex::new()?;
        let run = |args: &[&str], input: Option<&[u8]>| {
            self.run_index(
                &args.iter().map(OsString::from).collect::<Vec<_>>(),
                input,
                Some(&temporary.0.join("index")),
            )
        };
        let mut parents = vec![base.as_str(), saved_index.as_str()];
        let untracked_commit;
        if !files.is_empty() {
            run(&["read-tree", "--empty"], None)?;
            run(
                &["update-index", "--add", "--remove", "-z", "--stdin"],
                Some(&files),
            )?;
            let tree = String::from_utf8_lossy(&run(&["write-tree"], None)?)
                .trim()
                .to_owned();
            untracked_commit =
                self.stash_commit(&tree, &[], &format!("untracked files on {summary}"))?;
            parents.push(&untracked_commit);
        }
        run(&["read-tree", &saved_index], None)?;
        if worktree {
            // Compare against the index we copied, including staged changes
            // reversed in the worktree (which a HEAD diff would omit).
            let files = self.read(&["diff", "--no-ext-diff", "--name-only", "-z", "--"])?;
            run(
                &["update-index", "--add", "--remove", "-z", "--stdin"],
                Some(&files),
            )?;
        }
        let tree = String::from_utf8_lossy(&run(&["write-tree"], None)?)
            .trim()
            .to_owned();
        let saved = self.stash_commit(&tree, &parents, &message)?;
        let old = self
            .read(&["rev-parse", "--verify", "-q", "refs/stash"])
            .ok()
            .map(|b| String::from_utf8_lossy(&b).trim().to_owned())
            .filter(|s| !s.is_empty());
        let mut update = vec![
            "update-ref",
            "--create-reflog",
            "-m",
            &message,
            "refs/stash",
            &saved,
        ];
        if let Some(old) = old.as_deref() {
            update.push(old);
        }
        self.read(&update)?;
        match keep {
            "all" => return Ok(()),
            // Take the staged changes back out of the index and the worktree.
            "worktree" => {
                let patch = self.read(&[
                    "diff",
                    "--cached",
                    "--src-prefix=a/",
                    "--dst-prefix=b/",
                    "--no-ext-diff",
                    "--binary",
                ])?;
                for cached in [&["--cached"][..], &[]] {
                    let mut args = vec!["apply", "--reverse"];
                    args.extend(cached);
                    args.extend(["--ignore-space-change", "-"]);
                    self.run(
                        &args.iter().map(OsString::from).collect::<Vec<_>>(),
                        Some(&patch),
                    )?;
                }
            }
            "index" => drop(self.read(&["checkout", "--", "."])?),
            _ => drop(self.read(&["reset", "--hard", "HEAD", "--"])?),
        }
        if untracked {
            if all {
                self.read(&["clean", "--force", "-d", "-x"])?;
            } else {
                self.read(&["clean", "--force", "-d"])?;
            }
        }
        Ok(())
    }
    fn stash_commit(&self, tree: &str, parents: &[&str], message: &str) -> Result<String, String> {
        let mut args: Vec<OsString> = ["-c", "commit.gpgsign=false", "commit-tree", tree]
            .into_iter()
            .map(OsString::from)
            .collect();
        for parent in parents {
            args.extend(["-p".into(), (*parent).into()]);
        }
        let id = self.run(&args, Some(message.as_bytes()))?;
        Ok(String::from_utf8_lossy(&id).trim().to_owned())
    }
    pub fn active_workflow(&self) -> Result<Option<&'static str>, String> {
        for (file, name) in [
            ("rebase-merge", "rebase"),
            ("rebase-apply", "rebase"),
            ("MERGE_HEAD", "merge"),
            ("CHERRY_PICK_HEAD", "cherry-pick"),
            ("REVERT_HEAD", "revert"),
        ] {
            let bytes = self.read(&["rev-parse", "--path-format=absolute", "--git-path", file])?;
            let path = std::path::PathBuf::from(OsString::from_vec(
                bytes.strip_suffix(b"\n").unwrap_or(&bytes).to_vec(),
            ));
            if path.exists() {
                return Ok(Some(name));
            }
        }
        let bytes = self.read(&[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "sequencer/todo",
        ])?;
        let path = std::path::PathBuf::from(OsString::from_vec(
            bytes.strip_suffix(b"\n").unwrap_or(&bytes).to_vec(),
        ));
        match std::fs::read(path) {
            Ok(todo) => {
                for line in todo.split(|b| *b == b'\n') {
                    if line.starts_with(b"pick ") {
                        return Ok(Some("cherry-pick"));
                    }
                    if line.starts_with(b"revert ") {
                        return Ok(Some("revert"));
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.to_string()),
        }
        Ok(None)
    }
    pub fn operation(&self, op: Operation, value: &str) -> Result<GitInvocation, String> {
        use Operation::*;
        let mut args: Vec<String> = vec!["-c".into(), "core.editor=true".into()];
        let mut add = |parts: &[&str]| args.extend(parts.iter().map(|s| s.to_string()));
        let revision = || -> Result<String, String> {
            if value.is_empty() || value.chars().any(char::is_control) {
                return Err("invalid revision".into());
            }
            let bytes = self.read(&[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{value}^{{commit}}"),
            ])?;
            Ok(String::from_utf8_lossy(&bytes).trim().to_string())
        };
        match op {
            Stash | StashUntracked | StashStaged | StashKeepIndex | StashWorktree
            | SnapshotBoth | SnapshotIndex | SnapshotWorktree => {
                return Err("use source stash creation for this operation".into());
            }
            StashApply => add(&["stash", "apply", &revision()?]),
            CreateBranch | CreateSwitch | RenameBranch | DeleteBranch | Tag => {
                if value.is_empty() || value.starts_with('-') || value.chars().any(char::is_control)
                {
                    return Err("invalid reference name".into());
                }
                self.read(&[
                    "check-ref-format",
                    &format!(
                        "refs/{}/{}",
                        if op == Tag { "tags" } else { "heads" },
                        value
                    ),
                ])?;
                match op {
                    CreateBranch => add(&["branch", value]),
                    CreateSwitch => add(&["switch", "-c", value]),
                    RenameBranch => add(&["branch", "-m", value]),
                    DeleteBranch => add(&["branch", "-d", value]),
                    _ => add(&["tag", value]),
                }
            }
            Amend => add(&["commit", "--amend", "--no-edit"]),
            Fixup => add(&["commit", &format!("--fixup={}", revision()?)]),
            Merge => add(&["merge", "--no-edit", &revision()?]),
            Squash => add(&["merge", "--squash", &revision()?]),
            Rebase => add(&["rebase", &revision()?]),
            CherryPick => add(&["cherry-pick", &revision()?]),
            Revert => add(&["revert", "--no-edit", &revision()?]),
            _ => {
                let (command, flag) = match op {
                    MergeContinue => ("merge", "--continue"),
                    MergeAbort => ("merge", "--abort"),
                    RebaseContinue => ("rebase", "--continue"),
                    RebaseSkip => ("rebase", "--skip"),
                    RebaseAbort => ("rebase", "--abort"),
                    CherryContinue => ("cherry-pick", "--continue"),
                    CherrySkip => ("cherry-pick", "--skip"),
                    CherryAbort => ("cherry-pick", "--abort"),
                    RevertContinue => ("revert", "--continue"),
                    RevertSkip => ("revert", "--skip"),
                    RevertAbort => ("revert", "--abort"),
                    _ => unreachable!(),
                };
                if self.active_workflow()? != Some(command) {
                    return Err(format!("no {command} operation in progress"));
                }
                add(&[command, flag]);
            }
        }
        Ok(GitInvocation {
            expected_head: None,
            repo: self.clone(),
            args: args.into_iter().map(OsString::from).collect(),
            input: None,
            draft: None,
            draft_stamp: None,
            editor: false,
            env: vec![],
            after: None,
        })
    }
}
use std::os::unix::ffi::OsStringExt;

pub(super) struct StashIndex(pub(super) std::path::PathBuf);
impl StashIndex {
    pub(super) fn new() -> Result<Self, String> {
        use std::os::unix::fs::DirBuilderExt;
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "fred-stash-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            }
        }
    }
}
impl Drop for StashIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stash {
    pub id: String,
    pub selector: String,
    pub subject: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StashAction {
    Apply,
    Pop,
    Drop,
}
impl Repo {
    pub fn stashes(&self) -> Result<Vec<Stash>, String> {
        let bytes = self.read(&["stash", "list", "--format=%H%x00%gd%x00%gs"])?;
        bytes
            .split(|b| *b == b'\n')
            .filter(|l| !l.is_empty())
            .map(|line| {
                let mut fields = line.splitn(3, |b| *b == 0);
                let id = String::from_utf8_lossy(fields.next().ok_or("invalid stash listing")?)
                    .into_owned();
                let selector =
                    String::from_utf8_lossy(fields.next().ok_or("invalid stash listing")?)
                        .into_owned();
                let subject =
                    String::from_utf8_lossy(fields.next().ok_or("invalid stash listing")?)
                        .into_owned();
                Ok(Stash {
                    id,
                    selector,
                    subject,
                })
            })
            .collect()
    }
    pub(super) fn check_stash(&self, stash: &Stash) -> Result<(), String> {
        if self
            .stashes()?
            .iter()
            .any(|s| s.selector == stash.selector && s.id == stash.id)
        {
            Ok(())
        } else {
            Err("stash list changed; refresh and select again".into())
        }
    }
    /// Rebase autostash commit, if a rebase with --autostash is in progress.
    pub fn autostash(&self) -> Option<Stash> {
        for name in ["rebase-merge/autostash", "rebase-apply/autostash"] {
            let Ok(bytes) = self.read(&["rev-parse", "--path-format=absolute", "--git-path", name])
            else {
                continue;
            };
            let path = std::path::PathBuf::from(OsString::from_vec(
                bytes.strip_suffix(b"\n").unwrap_or(&bytes).to_vec(),
            ));
            let Ok(raw) = std::fs::read_to_string(path) else {
                continue;
            };
            let id = raw.trim().to_owned();
            if id.is_empty() {
                continue;
            }
            let subject = self
                .read(&["show", "-q", "--format=%s", &id])
                .map(|b| String::from_utf8_lossy(&b).trim().to_owned())
                .unwrap_or_default();
            return Some(Stash {
                id,
                selector: "AUTOSTASH".into(),
                subject,
            });
        }
        None
    }
    pub fn stash_patch(&self, stash: &Stash, args: &[String]) -> Result<Vec<u8>, String> {
        // magit-stash-refresh-buffer header: "(capitalize magit-buffer-revision) subject".
        let mut chars = stash.selector.chars();
        let header_rev = match chars.next() {
            Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str().to_lowercase()),
            None => String::new(),
        };
        let mut patch = format!("{header_rev} {}\n", stash.subject).into_bytes();
        if let Ok(notes) = self.read(&["notes", "show", &stash.id]) {
            patch.extend_from_slice(b"\nNotes\n");
            patch.extend(notes);
        }
        let files: Vec<String> = args
            .iter()
            .filter_map(|a| a.strip_prefix("-- "))
            .flat_map(|s| super::status::split_filter_paths(&self.root, s))
            .collect();
        let flags: Vec<&str> = args
            .iter()
            .filter(|a| !a.starts_with("-- "))
            .filter(|a| *a != "--stat" && *a != "--show-signature" && *a != "--no-ext-diff")
            .map(String::as_str)
            .collect();
        for (heading, from, to) in [
            ("Unstaged", format!("{}^2", stash.id), stash.id.clone()),
            (
                "Staged",
                format!("{}^1", stash.id),
                format!("{}^2", stash.id),
            ),
        ] {
            let mut argv: Vec<OsString> = [
                "-c",
                "core.quotePath=false",
                "diff",
                "-p",
                "--src-prefix=a/",
                "--dst-prefix=b/",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
            ]
            .into_iter()
            .map(OsString::from)
            .collect();
            argv.extend(flags.iter().map(OsString::from));
            argv.push(from.into());
            argv.push(to.into());
            argv.push("--".into());
            for f in &files {
                argv.push(format!(":(literal){f}").into());
            }
            let body = self.run(&argv, None)?;
            if !body.is_empty() {
                patch.extend_from_slice(format!("\n{heading}\n").as_bytes());
                patch.extend(body);
            }
        }
        let untracked = format!("{}^3", stash.id);
        if self.read(&["rev-parse", "--verify", &untracked]).is_ok() {
            let mut argv: Vec<OsString> = [
                "-c",
                "core.quotePath=false",
                "show",
                "-p",
                "--src-prefix=a/",
                "--dst-prefix=b/",
                "--format=",
                "--root",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
            ]
            .into_iter()
            .map(OsString::from)
            .collect();
            argv.extend(flags.iter().map(OsString::from));
            argv.push(untracked.into());
            argv.push("--".into());
            for f in &files {
                argv.push(format!(":(literal){f}").into());
            }
            let body = self.run(&argv, None)?;
            if !body.is_empty() {
                patch.extend_from_slice(b"\nUntracked files\n");
                patch.extend(body);
            }
        }
        Ok(patch)
    }
    pub fn stash_action(&self, stash: &Stash, action: StashAction) -> Result<&'static str, String> {
        if action != StashAction::Apply {
            self.check_stash(stash)?;
        }
        if action != StashAction::Drop {
            // Restore the saved index as Magit's normal apply/pop path does.
            // Failed application retains the stash, including installed conflicts.
            if let Err(index_error) = self.read(&["stash", "apply", "--index", &stash.id]) {
                // An installed conflict is already a useful result. Do not apply again.
                if self.status()?.entries.iter().any(|e| e.conflict) {
                    return Err(index_error);
                }
                match self.read(&["stash", "apply", &stash.id]) {
                    Ok(_) => return Ok("Stash applied without its saved index; stash retained"),
                    Err(error) => return Err(format!("{index_error}\n{error}\nStash retained")),
                }
            }
        }
        if action != StashAction::Apply {
            // Applying may take time; verify the reflog position again before removing it.
            self.check_stash(stash)?;
            self.read(&["stash", "drop", &stash.selector])?;
        }
        Ok(match action {
            StashAction::Apply => "Stash applied; saved index restored",
            StashAction::Pop => "Stash popped; saved index restored",
            StashAction::Drop => "Stash dropped",
        })
    }
}
