//! magit-sequence.el rebase suffixes and git-rebase.el's todo editing.
//!
//! Interactive rebases run in two phases, since Git cannot wait on Fred as an
//! editor process: a capture run copies Git's own todo list and fails its
//! sequence editor (Git aborts cleanly, reapplying any autostash), Fred edits the
//! copy, and a replay run installs it with `cp` as the sequence editor.
use super::Question;
use super::branch::Next;
use super::repo::{GitInvocation, Repo};
use crate::editor::{Editor, Mode};
use crate::ex::ExEffect;
use crate::key::{Key, KeyCode};
use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    OntoPushRemote,
    /// Push-remote unset: answer sets `branch.<branch>.pushRemote`, then rebases onto it.
    SetPushRemote,
    OntoUpstream,
    /// Upstream unset: the answer sets it, then rebase onto it.
    SetUpstream,
    Elsewhere,
    /// Explicit `:Magit magit-rebase-branch` (never silently remaps to EditTodo).
    StrictElsewhere,
    /// s: read new base `onto`, then select start commit via `log-select`.
    Subset,
    /// Explicit `:Magit magit-rebase-subset` (never silently remaps to Skip).
    StrictSubset,
    /// After reading `onto`, `log-select` picks the starting commit.
    SubsetStart(String),
    Interactive,
    /// m / w / k: rewrite one commit's todo line non-interactively.
    EditCommit,
    RewordCommit,
    RemoveCommit,
    Autosquash,
    /// When no upstream is configured, `log-select` picks the autosquash base.
    AutosquashBase,
    /// Confirmations before an interactive rebase: action, commit.
    Published(Box<Op>, String),
    MergesInRange(Box<Op>, String),
    Continue,
    Skip,
    EditTodo,
    Abort,
}

/// Every interactive command in `git-rebase-mode` (bound in `rebase::key` and `:Magit git-rebase-*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TodoOp {
    Pick,
    Drop,
    Reword,
    Edit,
    Squash,
    Squish,
    Fixup,
    Alter,
    MoveDown,
    MoveUp,
    KillLine,
    Insert,
    Exec,
    Label,
    Reset,
    UpdateRef,
    Merge,
    MergeToggleEditmsg,
    Noop,
    Break,
    Undo,
    ShowCommit,
    ShowOrScrollUp,
    ShowOrScrollDown,
    BackwardLine,
}

/// An interactive rebase waiting for its edited todo list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub repo: Repo,
    /// `--root`, or the base commit.
    pub base: Vec<String>,
    pub args: Vec<String>,
    /// HEAD (commit and branch) when the todo was captured; replay refuses if
    /// either changed.
    pub head: String,
    pub branch: Option<String>,
    pub todo: PathBuf,
    /// True when Git itself launched Fred (`GIT_SEQUENCE_EDITOR=fred` or `git rebase --edit-todo`).
    pub external: bool,
}

impl Plan {
    pub fn external(repo: Repo, todo: PathBuf) -> Self {
        Self {
            repo,
            base: vec![],
            args: vec![],
            head: String::new(),
            branch: None,
            todo,
            external: true,
        }
    }
}

fn rev(v: &str) -> Result<&str, String> {
    if v.is_empty() || v.starts_with('-') || v.chars().any(char::is_control) {
        return Err(format!("invalid revision {v:?}"));
    }
    Ok(v)
}
/// `--root` is an option; a base commit follows --end-of-options.
fn base_args(base: &[String]) -> Vec<OsString> {
    match base {
        [root] if root == "--root" => vec!["--root".into()],
        [onto, new, root] if onto == "--onto" && root == "--root" => {
            vec!["--onto".into(), new.into(), "--root".into()]
        }
        [onto, new, upstream] if onto == "--onto" => vec![
            "--onto".into(),
            new.into(),
            "--end-of-options".into(),
            upstream.into(),
        ],
        _ => std::iter::once("--end-of-options".into())
            .chain(base.iter().map(Into::into))
            .collect(),
    }
}
/// A path for a shell command line (sequence.editor is run by a shell).
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

impl Repo {
    pub(super) fn git_path(&self, name: &str) -> Result<PathBuf, String> {
        let p = self.read(&["rev-parse", "--git-path", name])?;
        Ok(self.root.join(String::from_utf8_lossy(&p).trim()))
    }
    /// magit-rebase-in-progress-p.
    pub fn rebase_in_progress(&self) -> bool {
        self.git_path("rebase-merge").is_ok_and(|p| p.exists())
            || self.git_path("rebase-apply/onto").is_ok_and(|p| p.exists())
    }
    fn head(&self) -> Result<String, String> {
        Ok(String::from_utf8_lossy(&self.read(&["rev-parse", "HEAD"])?)
            .trim()
            .to_owned())
    }

    pub fn rebase_prompts(
        &self,
        op: &Op,
        at_point: Option<String>,
    ) -> Result<(Vec<String>, Vec<String>), String> {
        let d = at_point.unwrap_or_default();
        let upstream = self
            .read(&["rev-parse", "--abbrev-ref", "@{upstream}"])
            .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
            .unwrap_or_default();
        let ask = |label: &str, def: &str| {
            if def.is_empty() {
                format!("{label}: ")
            } else {
                format!("{label} (default {def}): ")
            }
        };
        Ok(match op {
            Op::Elsewhere | Op::StrictElsewhere => (vec![ask("Rebase onto", &d)], vec![d]),
            Op::Subset | Op::StrictSubset => {
                (vec![ask("Rebase subset onto", &upstream)], vec![upstream])
            }
            Op::Interactive => (vec![ask("Rebase interactively from commit", &d)], vec![d]),
            Op::EditCommit => (vec![ask("Edit commit", &d)], vec![d]),
            Op::RewordCommit => (vec![ask("Reword commit", &d)], vec![d]),
            Op::RemoveCommit => (vec![ask("Remove commit", &d)], vec![d]),
            Op::Abort => (
                vec!["Abort this rebase? (y or n) ".into()],
                vec![String::new()],
            ),
            _ => (vec![], vec![]),
        })
    }

    pub fn rebase_step(&self, op: Op, a: &[String], args: &[String]) -> Result<Next, String> {
        let at = |i: usize| a.get(i).map(String::as_str).unwrap_or("");
        let interactive = args.iter().any(|x| x == "--interactive");
        let plain: Vec<String> = args
            .iter()
            .filter(|x| *x != "--interactive")
            .cloned()
            .collect();
        let rebase_onto = |target: &str| -> Result<Next, String> {
            if interactive {
                return self.capture(vec![target.to_owned()], plain.clone());
            }
            let mut argv = vec!["rebase".to_owned()];
            argv.extend(plain.clone());
            argv.extend(["--end-of-options".into(), target.into()]);
            Ok(Next::GitEditor(argv))
        };
        let op = match op {
            Op::StrictElsewhere => Op::Elsewhere,
            Op::StrictSubset => Op::Subset,
            other => other,
        };
        match op {
            Op::OntoPushRemote => {
                let branch = self.current_branch()?;
                match self.push_remote(&branch)? {
                    Some(remote) => rebase_onto(&format!("{remote}/{branch}")),
                    None => {
                        let def = self
                            .remotes()
                            .ok()
                            .and_then(|r| r.into_iter().next())
                            .unwrap_or_default();
                        let prompt = if def.is_empty() {
                            format!("Set push-remote of {branch} and rebase onto that: ")
                        } else {
                            format!(
                                "Set push-remote of {branch} and rebase onto that (default {def}): "
                            )
                        };
                        Ok(Next::Ask(
                            Question::Rebase(Op::SetPushRemote),
                            vec![prompt],
                            vec![def],
                        ))
                    }
                }
            }
            Op::SetPushRemote => {
                let branch = self.current_branch()?;
                let remote = rev(at(0))?;
                if !self.remotes()?.iter().any(|r| r == remote) {
                    return Err(format!("Unknown remote {remote:?}"));
                }
                self.read(&[
                    "config",
                    "--",
                    &format!("branch.{branch}.pushRemote"),
                    remote,
                ])?;
                rebase_onto(&format!("{remote}/{branch}"))
            }
            Op::OntoUpstream => {
                let branch = self.current_branch()?;
                if self
                    .read(&["rev-parse", "--verify", "-q", "@{upstream}"])
                    .is_ok()
                {
                    return rebase_onto("@{upstream}");
                }
                Ok(Next::Ask(
                    Question::Rebase(Op::SetUpstream),
                    vec![format!("Set upstream of {branch} and rebase onto that: ")],
                    vec![String::new()],
                ))
            }
            Op::SetUpstream => {
                let branch = self.current_branch()?;
                let target = rev(at(0))?;
                self.read(&["branch", "--set-upstream-to", target, "--", &branch])?;
                rebase_onto(target)
            }
            Op::Elsewhere => rebase_onto(rev(at(0))?),
            Op::Subset => {
                let onto = rev(at(0))?;
                self.read(&[
                    "rev-parse",
                    "--verify",
                    "-q",
                    "--end-of-options",
                    &format!("{onto}^{{commit}}"),
                ])
                .map_err(|_| format!("unknown revision {onto:?}"))?;
                // If a second answer was already supplied (e.g. direct call), run directly;
                // otherwise ask/log-select for the starting commit.
                if !at(1).trim().is_empty() {
                    return self.rebase_step(
                        Op::SubsetStart(onto.to_owned()),
                        &[at(1).to_owned()],
                        args,
                    );
                }
                Ok(Next::Ask(
                    Question::Rebase(Op::SubsetStart(onto.to_owned())),
                    vec!["Starting with commit: ".into()],
                    vec![String::new()],
                ))
            }
            Op::SubsetStart(onto) => {
                let start = rev(at(0))?;
                let start_oid = String::from_utf8_lossy(
                    &self
                        .read(&[
                            "rev-parse",
                            "--verify",
                            "-q",
                            "--end-of-options",
                            &format!("{start}^{{commit}}"),
                        ])
                        .map_err(|_| format!("unknown commit {start:?}"))?,
                )
                .trim()
                .to_owned();
                if self
                    .read(&["merge-base", "--is-ancestor", &start_oid, "HEAD"])
                    .is_err()
                {
                    return Err(format!("{start} isn't an ancestor of HEAD"));
                }
                let parent = self.rebase_base(&start_oid)?;
                if interactive {
                    let base = match parent {
                        Some(p) => vec!["--onto".into(), onto, p],
                        None => vec!["--onto".into(), onto, "--root".into()],
                    };
                    return self.capture(base, plain.clone());
                }
                let mut argv = vec!["rebase".to_owned()];
                argv.extend(plain);
                argv.extend(["--onto".into(), onto]);
                match parent {
                    Some(p) => argv.extend(["--end-of-options".into(), p]),
                    None => argv.push("--root".into()),
                }
                Ok(Next::GitEditor(argv))
            }
            Op::Interactive | Op::EditCommit | Op::RewordCommit | Op::RemoveCommit => {
                self.interactive_from(op, rev(at(0))?, &plain, true)
            }
            Op::Published(op, commit) => {
                if !matches!(at(0), "y" | "yes") {
                    return Err("Abort".into());
                }
                if matches!(*op, Op::Autosquash | Op::AutosquashBase) {
                    return self.autosquash_run(&commit, matches!(*op, Op::AutosquashBase), &plain);
                }
                self.interactive_from(*op, &commit, &plain, false)
            }
            Op::MergesInRange(op, commit) => {
                if !matches!(at(0).trim(), "c" | "y" | "yes") {
                    return Err("Abort".into());
                }
                let base = self.rebase_base(&commit)?;
                self.rewrite(*op, &commit, base, &plain)
            }
            Op::Autosquash => {
                // magit-rebase-autosquash: squash into commits NOT on @{upstream} (`exact = t`).
                let base = self
                    .read(&["merge-base", "@{upstream}", "HEAD"])
                    .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                    .map_err(|_| "No upstream: select base commit".to_owned())?;
                let first_local = self
                    .read(&["rev-list", "--reverse", &format!("{base}..HEAD")])
                    .ok()
                    .and_then(|o| {
                        String::from_utf8_lossy(&o)
                            .lines()
                            .next()
                            .map(str::to_owned)
                    });
                if let Some(first) = first_local
                    && let Some(q) = self.rebase_published_confirm(&first, true, "rebase-published")
                {
                    return Ok(Next::Ask(
                        Question::Rebase(Op::Published(Box::new(Op::Autosquash), base)),
                        vec![q],
                        vec![String::new()],
                    ));
                }
                self.autosquash_run(&base, false, &plain)
            }
            Op::AutosquashBase => {
                let commit = rev(at(0))?;
                let id = String::from_utf8_lossy(
                    &self
                        .read(&[
                            "rev-parse",
                            "--verify",
                            "-q",
                            "--end-of-options",
                            &format!("{commit}^{{commit}}"),
                        ])
                        .map_err(|_| format!("unknown commit {commit:?}"))?,
                )
                .trim()
                .to_owned();
                if let Some(q) = self.rebase_published_confirm(&id, true, "rebase-published") {
                    return Ok(Next::Ask(
                        Question::Rebase(Op::Published(Box::new(Op::AutosquashBase), id)),
                        vec![q],
                        vec![String::new()],
                    ));
                }
                self.autosquash_run(&id, true, &plain)
            }
            Op::Continue => {
                if !self.rebase_in_progress() {
                    return Err("No rebase in progress".into());
                }
                if self
                    .read(&["ls-files", "--unmerged"])
                    .is_ok_and(|o| !o.is_empty())
                {
                    return Err("Cannot continue due to unresolved conflicts".into());
                }
                if self
                    .read(&["diff", "--quiet", "--ignore-submodules"])
                    .is_err()
                {
                    return Err("Cannot continue rebase with unstaged changes".into());
                }
                Ok(Next::GitEditor(vec!["rebase".into(), "--continue".into()]))
            }
            Op::Skip => {
                if !self.rebase_in_progress() {
                    return Err("No rebase in progress".into());
                }
                Ok(Next::GitEditor(vec!["rebase".into(), "--skip".into()]))
            }
            Op::EditTodo => {
                if !self.rebase_in_progress() {
                    return Err("No rebase in progress".into());
                }
                Ok(Next::GitEditor(vec!["rebase".into(), "--edit-todo".into()]))
            }
            Op::Abort => {
                if !self.rebase_in_progress() {
                    return Err("No rebase in progress".into());
                }
                if !matches!(at(0), "y" | "yes") {
                    return Err("Abort".into());
                }
                Ok(Next::Git(vec!["rebase".into(), "--abort".into()]))
            }
            Op::StrictElsewhere | Op::StrictSubset => unreachable!(),
        }
    }
    fn autosquash_run(
        &self,
        base: &str,
        include_base: bool,
        plain: &[String],
    ) -> Result<Next, String> {
        let mut argv = vec![
            "-c".to_owned(),
            "sequence.editor=true".into(),
            "rebase".into(),
            "-i".into(),
            "--autosquash".into(),
            "--keep-empty".into(),
        ];
        argv.extend(plain.iter().cloned());
        if include_base {
            match self.rebase_base(base)? {
                Some(p) => argv.extend(["--end-of-options".into(), p]),
                None => argv.push("--root".into()),
            }
        } else {
            argv.extend(["--end-of-options".into(), base.to_owned()]);
        }
        Ok(Next::GitEditor(argv))
    }
    /// magit-rebase-interactive-1 and magit-rebase-interactive-assert.
    fn interactive_from(
        &self,
        op: Op,
        commit: &str,
        args: &[String],
        confirm: bool,
    ) -> Result<Next, String> {
        let id = String::from_utf8_lossy(
            &self
                .read(&[
                    "rev-parse",
                    "--verify",
                    "-q",
                    "--end-of-options",
                    &format!("{commit}^{{commit}}"),
                ])
                .map_err(|_| format!("unknown commit {commit:?}"))?,
        )
        .trim()
        .to_owned();
        if self
            .read(&["merge-base", "--is-ancestor", &id, "HEAD"])
            .is_err()
        {
            return Err(format!("{commit} isn't an ancestor of HEAD"));
        }
        if confirm {
            let delay = matches!(op, Op::Interactive | Op::EditCommit);
            if let Some(q) = self.rebase_published_confirm(&id, delay, "rebase-published") {
                return Ok(Next::Ask(
                    Question::Rebase(Op::Published(Box::new(op), id)),
                    vec![q],
                    vec![String::new()],
                ));
            }
        }
        let base = self.rebase_base(&id)?;
        let merges = match &base {
            Some(b) => self.read(&["rev-list", "--merges", &format!("{b}..HEAD")]),
            None => self.read(&["rev-list", "--merges", "HEAD"]),
        }
        .is_ok_and(|o| !o.is_empty());
        if merges && !args.iter().any(|a| a.starts_with("--rebase-merges")) {
            return Ok(Next::Ask(
                Question::Rebase(Op::MergesInRange(Box::new(op), id)),
                vec![
                    "Proceed despite merge in rebase range? [c]ontinue, [s]elect other, [a]bort: "
                        .into(),
                ],
                vec![String::new()],
            ));
        }
        self.rewrite(op, &id, base, args)
    }
    /// The commit's parent, or None for a root commit (--root).
    fn rebase_base(&self, id: &str) -> Result<Option<String>, String> {
        Ok(self
            .read(&["rev-parse", "--verify", "-q", &format!("{id}^")])
            .ok()
            .map(|o| String::from_utf8_lossy(&o).trim().to_owned()))
    }
    fn rewrite(
        &self,
        op: Op,
        id: &str,
        base: Option<String>,
        args: &[String],
    ) -> Result<Next, String> {
        let base = match base {
            Some(b) => vec![b],
            None => vec!["--root".into()],
        };
        let next = self.capture(base, args.to_vec())?;
        let action = match op {
            Op::EditCommit => "edit",
            Op::RewordCommit => "reword",
            Op::RemoveCommit => "drop",
            _ => return Ok(next),
        };
        // magit-rebase--perl-editor: change the first pick of the commit.
        let Next::Todo(plan) = next else {
            return Ok(next);
        };
        let text = std::fs::read_to_string(&plan.todo).map_err(|e| e.to_string())?;
        let mut done = false;
        let edited: Vec<String> = text
            .lines()
            .map(|line| {
                let mut words = line.split_whitespace();
                if !done
                    && matches!(words.next(), Some("pick" | "p"))
                    && words.next().is_some_and(|h| id.starts_with(h))
                {
                    done = true;
                    let rest = line.split_once(' ').map_or("", |(_, r)| r);
                    return format!("{action} {rest}");
                }
                line.to_owned()
            })
            .collect();
        if !done {
            let _ = std::fs::remove_file(&plan.todo);
            return Err(format!(
                "{} is not in the rebase todo",
                &id[..id.len().min(8)]
            ));
        }
        std::fs::write(&plan.todo, edited.join("\n") + "\n").map_err(|e| e.to_string())?;
        Ok(Next::Replay(plan))
    }
    /// Phase one: let Git write its todo list into a private file, then abort.
    fn capture(&self, base: Vec<String>, args: Vec<String>) -> Result<Next, String> {
        // Resolve symbolic bases now, so a fetch or upstream change while the
        // list is open cannot retarget the replay.
        let base = base
            .into_iter()
            .map(|b| {
                if b.starts_with("--") {
                    return Ok(b);
                }
                self.read(&[
                    "rev-parse",
                    "--verify",
                    "-q",
                    "--end-of-options",
                    &format!("{b}^{{commit}}"),
                ])
                .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                .map_err(|_| format!("unknown revision {b:?}"))
            })
            .collect::<Result<Vec<_>, String>>()?;
        // A fresh file per capture: an open buffer of an older list is never reused.
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            "fred-rebase-todo-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let todo = self.git_path(&name)?;
        let _ = std::fs::remove_file(&todo);
        let save = shell_quote(&todo.to_string_lossy());
        // Git's autostash reapplies worktree changes but not the index: keep it.
        let index = self.read(&["write-tree"]).ok();
        let mut argv: Vec<OsString> = vec![
            "-c".into(),
            format!("sequence.editor=f() {{ cp \"$1\" {save}; exit 1; }}; f").into(),
            "rebase".into(),
            "-i".into(),
        ];
        argv.extend(args.iter().map(Into::into));
        argv.extend(base_args(&base));
        let out = self
            .command()
            .args(&argv)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env_remove("GIT_SEQUENCE_EDITOR")
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| e.to_string())?;
        if let Some(tree) = index {
            let tree = String::from_utf8_lossy(&tree).trim().to_owned();
            let _ = self.read(&["read-tree", &tree]);
        }
        if !todo.exists() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
        }
        Ok(Next::Todo(Plan {
            repo: self.clone(),
            base,
            args,
            head: self.head()?,
            branch: self.current_branch().ok(),
            todo,
            external: false,
        }))
    }
}

/// Apply `git-rebase-show-instructions`: when false, strip `# Rebase ...` /
/// `# Commands:` instructions; when true, rewrite the commands hint block for
/// Fred's `git-rebase-mode` keys.
pub fn format_todo_instructions(repo: &Repo, text: &str) -> String {
    let cc = super::message::comment_char(Some(repo));
    let show = super::options::flag("git-rebase-show-instructions", true);
    let lines: Vec<&str> = text.lines().collect();
    let rebase_hdr = format!("{cc} Rebase ");
    let cmds_hdr = format!("{cc} Commands:");
    let instr_start = lines
        .iter()
        .position(|l| l.starts_with(&rebase_hdr) || l.starts_with(&cmds_hdr));
    let Some(start) = instr_start else {
        return text.to_owned();
    };
    if !show {
        let mut keep = start;
        while keep > 0 && lines[keep - 1].trim().is_empty() {
            keep -= 1;
        }
        let mut out = lines[..keep].join("\n");
        if !out.is_empty() {
            out.push('\n');
        }
        return out;
    }
    let Some(cmds_pos) = lines[start..].iter().position(|l| l.starts_with(&cmds_hdr)) else {
        return text.to_owned();
    };
    let abs_cmds = start + cmds_pos;
    let mut out: Vec<String> = lines[..abs_cmds].iter().map(|l| (*l).to_owned()).collect();
    out.extend([
        format!("{cc} Commands:"),
        format!("{cc} p, c = use commit (pick)          r, w = reword commit message"),
        format!("{cc} e, m = edit commit                s = squash into previous commit"),
        format!("{cc} f = fixup (discard message)      S = fixup -c (edit)   F, A = fixup -C"),
        format!("{cc} d = drop commit                   C-k = comment/uncomment line"),
        format!("{cc} x = exec command                  b = break   z = noop"),
        format!(
            "{cc} l = label   t = reset   M M = merge   M t = toggle merge -c/-C   M u = update-ref"
        ),
        format!("{cc} y = insert commit                 M-j / M-k = move line down / up"),
        format!(
            "{cc} RET = show commit                 ZZ / C-c C-c = finish   ZQ / C-c C-k = cancel"
        ),
        format!("{cc} C-t / \\ = toggle Vim text mode"),
    ]);
    out.join("\n") + "\n"
}

impl Plan {
    /// Phase two: run the rebase with the edited todo installed by `cp`.
    pub fn replay(&self) -> Result<GitInvocation, String> {
        if self.repo.head()? != self.head || self.repo.current_branch().ok() != self.branch {
            return Err(
                "HEAD moved since the todo list was created; start the rebase again".into(),
            );
        }
        let mut args: Vec<OsString> = vec![
            "-c".into(),
            format!(
                "sequence.editor=cp {}",
                shell_quote(&self.todo.to_string_lossy())
            )
            .into(),
            "rebase".into(),
            "-i".into(),
        ];
        args.extend(self.args.iter().map(Into::into));
        args.extend(base_args(&self.base));
        Ok(GitInvocation {
            expected_head: Some(self.head.clone()),
            repo: self.repo.clone(),
            args,
            input: None,
            draft: None,
            draft_stamp: None,
            editor: true,
            env: vec![],
            after: Some(super::repo::After::RemoveFile(self.todo.clone())),
        })
    }
}

/// git-rebase-mode keys (evil-collection): p r e s f d change the action,
/// x adds an exec line, M-k/M-j move a line, ZZ / C-c C-c runs the rebase,
/// ZQ / C-c C-k cancels. Supports Visual line selections.
pub fn key(ed: &mut Editor, k: Key) -> bool {
    if ed.rebase_todo.is_none()
        || !matches!(
            ed.mode,
            Mode::Normal | Mode::Visual { .. } | Mode::VisualLine { .. }
        )
        || ed.zap.is_some()
    {
        return false;
    }
    // evil-collection-magit-toggle-text-mode: C-t or \ switches between the
    // todo keys and plain Vim editing.
    if ed.vim.pending.is_empty() && (k == Key::ctrl('t') || k == Key::ch('\\')) {
        ed.rebase_text = !ed.rebase_text;
        ed.set_msg(if ed.rebase_text {
            "Text mode: Vim keys (C-t or \\ for todo keys)"
        } else {
            "Todo keys (C-t or \\ for text mode)"
        });
        return true;
    }
    // C-c C-c / C-c C-k work in both todo mode and text mode (like ZZ / ZQ).
    if ed.vim.pending == [Key::ctrl('c')] {
        ed.vim.pending.clear();
        if k == Key::ctrl('c') {
            ed.mode = Mode::Normal;
            ed.pending_effect = Some(ExEffect::Magit(super::Action::RebaseFinish));
            return true;
        }
        if k == Key::ctrl('k') {
            ed.mode = Mode::Normal;
            ed.pending_effect = Some(ExEffect::Magit(super::Action::RebaseCancel));
            return true;
        }
        return false;
    }
    if ed.vim.pending.is_empty() && k == Key::ctrl('c') {
        ed.vim.pending = vec![k];
        return true;
    }
    if ed.rebase_text && ed.vim.pending != [Key::ch('Z')] && k != Key::ch('Z') {
        return false;
    }
    if ed.vim.pending == [Key::ch('Z')] {
        ed.vim.pending.clear();
        let action = match k.char() {
            Some('Z') => super::Action::RebaseFinish,
            Some('Q') => super::Action::RebaseCancel,
            _ => return true,
        };
        ed.mode = Mode::Normal;
        ed.pending_effect = Some(ExEffect::Magit(action));
        return true;
    }
    // git-rebase-merge (M M), -merge-toggle-editmsg (M t), -update-ref (M u).
    if ed.vim.pending == [Key::ch('M')] {
        ed.vim.pending.clear();
        match k.char() {
            Some('M') => run_todo_op(ed, TodoOp::Merge),
            Some('t') => run_todo_op(ed, TodoOp::MergeToggleEditmsg),
            Some('u') => run_todo_op(ed, TodoOp::UpdateRef),
            _ => {}
        }
        return true;
    }
    if !ed.vim.pending.is_empty() {
        return false;
    }
    if k.ctrl {
        if k == Key::ctrl('k') {
            run_todo_op(ed, TodoOp::KillLine);
            return true;
        }
        return false;
    }
    if k.alt {
        let op = match k.code {
            KeyCode::Char('k' | 'p') | KeyCode::Up => TodoOp::MoveUp,
            KeyCode::Char('j' | 'n') | KeyCode::Down => TodoOp::MoveDown,
            KeyCode::Char('u') => TodoOp::UpdateRef,
            _ => return false,
        };
        run_todo_op(ed, op);
        return true;
    }
    // evil-collection makes git-rebase-mode-map overriding: upstream's keys
    // apply except u (undo) and j/k (motion).
    let op = match k.code {
        KeyCode::Char('p' | 'c') => TodoOp::Pick,
        KeyCode::Char('r' | 'w') => TodoOp::Reword,
        KeyCode::Char('e' | 'm') => TodoOp::Edit,
        KeyCode::Char('s') => TodoOp::Squash,
        KeyCode::Char('S') => TodoOp::Squish,
        KeyCode::Char('F' | 'A') => TodoOp::Alter,
        KeyCode::Char('f') => TodoOp::Fixup,
        KeyCode::Char('d') => TodoOp::Drop,
        KeyCode::Char('x') => TodoOp::Exec,
        KeyCode::Char('l') => TodoOp::Label,
        KeyCode::Char('t') => TodoOp::Reset,
        KeyCode::Char('y') => TodoOp::Insert,
        KeyCode::Char('b') => TodoOp::Break,
        KeyCode::Char('z') => TodoOp::Noop,
        // Space stays the leader (Space m ...).
        KeyCode::Enter => TodoOp::ShowCommit,
        KeyCode::Backspace => TodoOp::ShowOrScrollDown,
        KeyCode::Char('Z' | 'M') => {
            ed.vim.pending = vec![k];
            return true;
        }
        _ => return false,
    };
    run_todo_op(ed, op);
    true
}

/// Dispatch any `git-rebase-*` command (from keys or `:Magit git-rebase-*`).
pub fn run_todo_op(ed: &mut Editor, op: TodoOp) {
    if ed.rebase_todo.is_none() {
        return ed.set_err("Not in a rebase todo buffer");
    }
    match op {
        TodoOp::Pick => set_action(ed, "pick"),
        TodoOp::Drop => set_action(ed, "drop"),
        TodoOp::Reword => set_action(ed, "reword"),
        TodoOp::Edit => set_action(ed, "edit"),
        TodoOp::Squash => set_action(ed, "squash"),
        TodoOp::Squish => set_action(ed, "fixup -c"),
        TodoOp::Fixup => set_action(ed, "fixup"),
        TodoOp::Alter => set_action(ed, "fixup -C"),
        TodoOp::MoveUp => move_line(ed, -1),
        TodoOp::MoveDown => move_line(ed, 1),
        TodoOp::KillLine => kill_line(ed),
        TodoOp::Insert => {
            ed.mode = Mode::Normal;
            ask_line(ed, "pick", "Insert commit: ", false);
        }
        TodoOp::Exec => {
            ed.mode = Mode::Normal;
            ask_line(ed, "exec", "Execute: ", true);
        }
        TodoOp::Label => {
            ed.mode = Mode::Normal;
            ask_line(ed, "label", "Label: ", true);
        }
        TodoOp::Reset => {
            ed.mode = Mode::Normal;
            ask_line(ed, "reset", "Reset to (label or commit): ", true);
        }
        TodoOp::UpdateRef => {
            ed.mode = Mode::Normal;
            ask_line(ed, "update-ref", "Ref: ", true);
        }
        TodoOp::Merge => {
            ed.mode = Mode::Normal;
            ask_line(ed, "merge", "Merge (label or -C commit label): ", true);
        }
        TodoOp::MergeToggleEditmsg => toggle_merge_editmsg(ed),
        TodoOp::Break => set_bare_action(ed, "break"),
        TodoOp::Noop => set_bare_action(ed, "noop"),
        TodoOp::Undo => {
            ed.mode = Mode::Normal;
            if let Some((line, byte)) = ed.undo.undo(&mut ed.buf) {
                ed.set_cursor(line, byte);
            } else {
                ed.set_msg("Already at oldest change");
            }
        }
        TodoOp::ShowCommit => {
            ed.mode = Mode::Normal;
            ed.pending_effect = Some(ExEffect::Magit(super::Action::RebaseShowCommit));
        }
        TodoOp::ShowOrScrollUp => {
            ed.mode = Mode::Normal;
            ed.pending_effect = Some(ExEffect::Magit(super::Action::RebaseScrollCommit(false)));
        }
        TodoOp::ShowOrScrollDown => {
            ed.mode = Mode::Normal;
            ed.pending_effect = Some(ExEffect::Magit(super::Action::RebaseScrollCommit(true)));
        }
        TodoOp::BackwardLine => {
            ed.mode = Mode::Normal;
            ed.set_cursor(ed.cur.line.saturating_sub(1), 0);
        }
    }
}

fn todo_comment_char(ed: &Editor) -> char {
    super::message::comment_char(ed.rebase_todo.as_ref().map(|p| &p.repo))
}

fn todo_end(ed: &Editor, cc: char) -> usize {
    let rebase_hdr = format!("{cc} Rebase ");
    let cmds_hdr = format!("{cc} Commands:");
    let raw_end = (0..ed.buf.len_lines())
        .find(|&i| {
            let l = ed.buf.line(i);
            l.starts_with(&rebase_hdr) || l.starts_with(&cmds_hdr)
        })
        .unwrap_or(ed.buf.len_lines());
    let mut end = raw_end;
    while end > 0 && ed.buf.line(end - 1).trim().is_empty() {
        end -= 1;
    }
    end
}

fn splice(ed: &mut Editor, at: usize, remove: usize, insert: &[String]) {
    let pos = (ed.cur.line, ed.cur.byte);
    ed.undo.begin(pos);
    if let Some((edit, _)) = ed.buf.splice_edit(at, remove, insert) {
        let inverse = ed.buf.apply(edit);
        ed.undo.record(inverse);
    }
    ed.undo.end(pos);
}

/// git-rebase-set-action: only commit lines ("pick <hash> ...", including commented
/// ones) change; supports Visual line ranges.
fn set_action(ed: &mut Editor, action: &str) {
    let cc = todo_comment_char(ed);
    let (lo, hi) = ed.visual_lines().unwrap_or((ed.cur.line, ed.cur.line));
    let is_visual = ed.visual_lines().is_some();
    ed.mode = Mode::Normal;
    let commit_verbs = [
        "pick", "p", "reword", "r", "edit", "e", "squash", "s", "fixup", "f", "drop", "d",
    ];
    let mut replacements = vec![];
    let mut changed = false;
    for line in lo..=hi {
        let text = ed.buf.line(line);
        let stripped = text.strip_prefix(cc).map(str::trim_start).unwrap_or(&text);
        let mut words = stripped.splitn(2, ' ');
        if let (Some(verb), Some(mut rest)) = (words.next(), words.next())
            && commit_verbs.contains(&verb)
        {
            if let Some(r) = rest
                .strip_prefix("-C ")
                .or_else(|| rest.strip_prefix("-c "))
            {
                rest = r;
            }
            replacements.push(format!("{action} {rest}"));
            changed = true;
        } else {
            replacements.push(text);
        }
    }
    if !changed {
        return;
    }
    splice(ed, lo, hi - lo + 1, &replacements);
    // git-rebase-auto-advance (for both single line and Visual region).
    let advance = super::options::flag("git-rebase-auto-advance", true);
    let next = if advance && hi + 1 < ed.buf.len_lines() {
        hi + 1
    } else if is_visual {
        hi.min(ed.buf.len_lines().saturating_sub(1))
    } else {
        lo
    };
    ed.set_cursor(next, 0);
}

fn is_rebase_action_line(text: &str, cc: char) -> bool {
    let stripped = text
        .strip_prefix(cc)
        .map(str::trim_start)
        .unwrap_or(text.trim_start());
    let Some(verb) = stripped.split_whitespace().next() else {
        return false;
    };
    matches!(
        verb,
        "pick"
            | "p"
            | "reword"
            | "r"
            | "edit"
            | "e"
            | "squash"
            | "s"
            | "fixup"
            | "f"
            | "drop"
            | "d"
            | "exec"
            | "x"
            | "break"
            | "b"
            | "noop"
            | "label"
            | "l"
            | "reset"
            | "t"
            | "merge"
            | "m"
            | "update-ref"
            | "u"
    )
}

/// git-rebase-kill-line: toggle `<cc> ` comment prefix on recognized rebase action lines
/// (never uncommenting `# Branch ...` or arbitrary comments in `--rebase-merges` todos).
fn kill_line(ed: &mut Editor) {
    let cc = todo_comment_char(ed);
    let end = todo_end(ed, cc);
    let (lo, hi) = ed.visual_lines().unwrap_or((ed.cur.line, ed.cur.line));
    let is_visual = ed.visual_lines().is_some();
    ed.mode = Mode::Normal;
    let mut replacements = vec![];
    let mut changed = false;
    for line in lo..=hi {
        let text = ed.buf.line(line);
        if line >= end || text.trim().is_empty() || !is_rebase_action_line(&text, cc) {
            replacements.push(text);
            continue;
        }
        if let Some(rest) = text.strip_prefix(cc) {
            let uncommented = rest.strip_prefix(' ').unwrap_or(rest).to_owned();
            replacements.push(uncommented);
        } else {
            replacements.push(format!("{cc} {text}"));
        }
        changed = true;
    }
    if !changed {
        return;
    }
    splice(ed, lo, hi - lo + 1, &replacements);
    let advance = super::options::flag("git-rebase-auto-advance", true);
    let next = if advance && hi + 1 < ed.buf.len_lines() {
        hi + 1
    } else if is_visual {
        hi.min(ed.buf.len_lines().saturating_sub(1))
    } else {
        lo
    };
    ed.set_cursor(next, 0);
}

fn move_line(ed: &mut Editor, delta: isize) {
    let cc = todo_comment_char(ed);
    let end = todo_end(ed, cc);
    let was_char_visual = matches!(ed.mode, Mode::Visual { .. });
    let (lo, hi) = ed.visual_lines().unwrap_or((ed.cur.line, ed.cur.line));
    let is_visual = ed.visual_lines().is_some();
    if hi >= end {
        return;
    }
    if delta < 0 {
        if lo == 0 {
            return;
        }
        let above = lo - 1;
        let mut lines: Vec<String> = (lo..=hi).map(|i| ed.buf.line(i)).collect();
        lines.push(ed.buf.line(above));
        splice(ed, above, hi - above + 1, &lines);
        if is_visual {
            ed.mode = if was_char_visual {
                Mode::Visual { anchor: (above, 0) }
            } else {
                Mode::VisualLine { anchor: above }
            };
            ed.set_cursor(hi - 1, 0);
        } else {
            ed.set_cursor(above, 0);
        }
    } else if delta > 0 {
        let below = hi + 1;
        if below >= end {
            return;
        }
        let mut lines = vec![ed.buf.line(below)];
        lines.extend((lo..=hi).map(|i| ed.buf.line(i)));
        splice(ed, lo, below - lo + 1, &lines);
        if is_visual {
            ed.mode = if was_char_visual {
                Mode::Visual {
                    anchor: (lo + 1, 0),
                }
            } else {
                Mode::VisualLine { anchor: lo + 1 }
            };
            ed.set_cursor(below, 0);
        } else {
            ed.set_cursor(lo + 1, 0);
        }
    }
}

/// Extract the existing argument if `line` already uses `verb` (or its abbreviation).
/// For `label`, strips any trailing `<cc> <subject>` comment so editing doesn't fail
/// the whitespace check.
fn existing_noncommit_arg(line: &str, verb: &str, cc: char) -> Option<String> {
    let stripped = line.strip_prefix(cc).map(str::trim_start).unwrap_or(line);
    let abbrev = match verb {
        "exec" => Some("x"),
        "label" => Some("l"),
        "reset" => Some("t"),
        "merge" => Some("m"),
        "update-ref" => Some("u"),
        _ => None,
    };
    let mut parts = stripped.splitn(2, ' ');
    let w = parts.next()?;
    if w == verb || abbrev == Some(w) {
        let raw = parts.next().unwrap_or("").trim();
        let arg = if verb == "label" {
            raw.split_once(cc).map_or(raw, |(lhs, _)| lhs).trim()
        } else {
            raw
        };
        Some(arg.to_owned())
    } else {
        None
    }
}

/// Open a cmdline prompt for `exec` / `label` / `reset` / `merge` / `update-ref` / `pick`.
/// When `allow_in_place` is true and the current line already has `verb`, prefill its argument
/// to edit or delete in-place (upstream `git-rebase-set-noncommit-action`).
fn ask_line(ed: &mut Editor, verb: &'static str, prompt: &'static str, allow_in_place: bool) {
    let cc = todo_comment_char(ed);
    let cur = ed.buf.line(ed.cur.line);
    let existing = allow_in_place
        .then(|| existing_noncommit_arg(&cur, verb, cc))
        .flatten();
    let in_place = existing.is_some();
    let initial = existing.unwrap_or_default();
    ed.magit_prompt = Some(super::Prompt::RebaseLine(verb, prompt, in_place));
    ed.open_cmdline('=', &initial);
    if let Mode::Command(cl) = &mut ed.mode {
        cl.prompt = prompt.into();
    }
}

/// git-rebase-set-bare-action (`break` / `noop`): insert AT point (clamped to `todo_end`),
/// uncommenting if commented (recognizing `b` for `break`) or leaving unchanged if already present;
/// honors `git-rebase-auto-advance`.
fn set_bare_action(ed: &mut Editor, action: &str) {
    let cc = todo_comment_char(ed);
    let end = todo_end(ed, cc);
    ed.mode = Mode::Normal;
    let line = ed.cur.line.min(end);
    let matches_action = |s: &str| s == action || (action == "break" && s == "b");
    if line < ed.buf.len_lines() {
        let text = ed.buf.line(line);
        let trimmed = text.trim();
        if matches_action(trimmed) {
            if trimmed != action {
                splice(ed, line, 1, &[action.to_owned()]);
            }
            return;
        }
        let commented = text
            .strip_prefix(cc)
            .is_some_and(|r| matches_action(r.trim()));
        if commented {
            splice(ed, line, 1, &[action.to_owned()]);
        } else {
            splice(ed, line, 0, &[action.to_owned()]);
        }
    } else {
        let at = ed.buf.len_lines().saturating_sub(1);
        let last = ed.buf.line(at);
        splice(ed, at, 1, &[last, action.to_owned()]);
    }
    let advance = super::options::flag("git-rebase-auto-advance", true);
    let next = if advance && line + 1 < ed.buf.len_lines() {
        line + 1
    } else {
        line
    };
    ed.set_cursor(next, 0);
}

/// git-rebase-merge-toggle-editmsg: merge/m -C <commit> <-> merge/m -c <commit>
/// (preserving any leading comment prefix).
fn toggle_merge_editmsg(ed: &mut Editor) {
    let cc = todo_comment_char(ed);
    ed.mode = Mode::Normal;
    let line = ed.cur.line;
    let text = ed.buf.line(line);
    let (prefix, body) = if let Some(rest) = text.strip_prefix(cc) {
        let trimmed = rest.trim_start();
        let ws = &rest[..rest.len() - trimmed.len()];
        (format!("{cc}{ws}"), trimmed)
    } else {
        (String::new(), text.as_str())
    };
    let new = if let Some(r) = body
        .strip_prefix("merge -C ")
        .or_else(|| body.strip_prefix("m -C "))
    {
        format!("{prefix}merge -c {r}")
    } else if let Some(r) = body
        .strip_prefix("merge -c ")
        .or_else(|| body.strip_prefix("m -c "))
    {
        format!("{prefix}merge -C {r}")
    } else {
        return;
    };
    splice(ed, line, 1, &[new]);
}

/// The commit named on a todo line (pick/fixup -C/merge -C ...), if any.
pub fn line_commit(text: &str) -> Option<&str> {
    line_commit_with_cc(text, None)
}

/// Like `line_commit`, optionally stripping a leading `core.commentChar` so
/// `git-rebase-show-commit` (`RET`) works on commented commit lines too.
pub fn line_commit_with_cc(text: &str, cc: Option<char>) -> Option<&str> {
    let stripped = match cc {
        Some(c) => text.strip_prefix(c).map(str::trim_start).unwrap_or(text),
        None => text,
    };
    let mut words = stripped.split_whitespace();
    let verb = words.next()?;
    let mut next = words.next()?;
    let has_msg_flag = matches!(next, "-C" | "-c");
    if has_msg_flag {
        next = words.next()?;
    }
    // `merge <label>` without `-C`/`-c` names a label, NOT a commit hash (even if hex like `dead`).
    if matches!(verb, "merge" | "m") && !has_msg_flag {
        return None;
    }
    let commit_verbs = [
        "pick", "p", "reword", "r", "edit", "e", "squash", "s", "fixup", "f", "drop", "d", "merge",
        "m",
    ];
    (commit_verbs.contains(&verb) && next.bytes().all(|b| b.is_ascii_hexdigit())).then_some(next)
}

/// Complete a `Prompt::RebaseLine` answer: edit/delete in-place, validate `git-rebase-insert`
/// (`pick`) via `rev-parse --verify <rev>^{commit}` + `git log -1 --format=%h %s`, or insert
/// below current line (clamped to `todo_end`), honoring `git-rebase-auto-advance`.
pub fn insert_line(ed: &mut Editor, verb: &str, text: &str, in_place: bool) {
    let cc = todo_comment_char(ed);
    let text = text.trim();
    if verb == "label" && text.split_whitespace().count() > 1 {
        return ed.set_err("Label cannot contain whitespace");
    }
    if in_place {
        let line = ed.cur.line;
        if text.is_empty() {
            if ed.buf.len_lines() > 1 {
                splice(ed, line, 1, &[]);
                ed.set_cursor(line.min(ed.buf.len_lines().saturating_sub(1)), 0);
            } else {
                splice(ed, line, 1, &[String::new()]);
                ed.set_cursor(0, 0);
            }
            return;
        }
        // Preserve any existing `# subject` comment trailer on `label` lines when unchanged.
        let replacement = if verb == "label" {
            let cur = ed.buf.line(line);
            let stripped = cur.strip_prefix(cc).map(str::trim_start).unwrap_or(&cur);
            let trailer = stripped
                .split_once(' ')
                .map(|(_, r)| r)
                .and_then(|rest| rest.split_once(cc))
                .map(|(_, t)| format!(" {cc}{t}"));
            format!("{verb} {text}{}", trailer.unwrap_or_default())
        } else {
            format!("{verb} {text}")
        };
        splice(ed, line, 1, &[replacement]);
        let next = if super::options::flag("git-rebase-auto-advance", true)
            && line + 1 < ed.buf.len_lines()
        {
            line + 1
        } else {
            line
        };
        ed.set_cursor(next, 0);
        return;
    }
    if text.is_empty() && !matches!(verb, "break" | "noop") {
        return;
    }
    let line_str = if verb == "pick" {
        if text.starts_with('-') || text.contains("..") || text.chars().any(char::is_control) {
            return ed.set_err("Unknown revision");
        }
        let Some(plan) = ed.rebase_todo.as_ref() else {
            return ed.set_err("Not in a rebase todo buffer");
        };
        let Ok(oid) = plan.repo.read(&[
            "rev-parse",
            "--verify",
            "-q",
            "--end-of-options",
            &format!("{text}^{{commit}}"),
        ]) else {
            return ed.set_err("Unknown revision");
        };
        let oid = String::from_utf8_lossy(&oid).trim().to_owned();
        if oid.is_empty() {
            return ed.set_err("Unknown revision");
        }
        let Ok(out) = plan.repo.read(&[
            "log",
            "-1",
            "--format=%h %s",
            "--end-of-options",
            &oid,
            "--",
        ]) else {
            return ed.set_err("Unknown revision");
        };
        let info = String::from_utf8_lossy(&out).trim().to_owned();
        if info.is_empty() {
            return ed.set_err("Unknown revision");
        }
        format!("pick {info}")
    } else if text.is_empty() {
        verb.to_owned()
    } else {
        format!("{verb} {text}")
    };
    let end = todo_end(ed, cc);
    let at = (ed.cur.line + 1).min(end);
    if at < ed.buf.len_lines() {
        splice(ed, at, 0, &[line_str]);
    } else {
        let last = ed.buf.line(at - 1);
        splice(ed, at - 1, 1, &[last, line_str]);
    }
    let next = if verb == "pick" {
        at
    } else if super::options::flag("git-rebase-auto-advance", true) && at + 1 < ed.buf.len_lines() {
        at + 1
    } else {
        at
    };
    ed.set_cursor(next, 0);
}
