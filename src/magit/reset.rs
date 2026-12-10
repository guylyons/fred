//! magit-reset.el: reset HEAD, index and/or worktree.
use super::branch::Next;
use super::repo::Repo;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Mixed,
    Soft,
    Hard,
    Keep,
    Index,
    Worktree,
}

impl Repo {
    pub fn reset_prompt(&self, op: Op, at_point: Option<String>) -> (Vec<String>, Vec<String>) {
        let here = self
            .current_branch()
            .unwrap_or_else(|_| "detached head".into());
        // magit-read-branch-or-commit: thing at point, else the current branch.
        let d = at_point
            .or_else(|| self.current_branch().ok())
            .unwrap_or_else(|| "HEAD".into());
        let prompt = match op {
            Op::Mixed | Op::Keep => format!("Reset {here} to"),
            Op::Soft => format!("Soft reset {here} to"),
            Op::Hard => format!("Hard reset {here} to"),
            Op::Index => "Reset index to".into(),
            Op::Worktree => "Reset worktree to".into(),
        };
        (vec![format!("{prompt} (default {d}): ")], vec![d])
    }

    /// magit-reset-internal: when soft/mixed/keep resetting to HEAD~, save
    /// HEAD's commit message onto the commit-message history ring.
    pub fn save_head_message_if_reset_to_parent(&self, commit: &str) {
        let rev = |r: &str| {
            self.read(&[
                "rev-parse",
                "--verify",
                "-q",
                "--end-of-options",
                &format!("{r}^{{commit}}"),
            ])
            .ok()
            .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
        };
        if let (Some(target), Some(parent)) = (rev(commit), rev("HEAD~"))
            && target == parent
            && let Ok(msg) = self.read(&["show", "-s", "--format=%B", "HEAD"])
        {
            let _ = super::message::push_saved_message(self, &String::from_utf8_lossy(&msg));
        }
    }

    pub fn reset_step(&self, op: Op, a: &[String]) -> Result<Next, String> {
        let commit = a.first().map(String::as_str).unwrap_or("");
        if commit.is_empty() || commit.starts_with('-') || commit.chars().any(char::is_control) {
            return Err(format!("invalid revision {commit:?}"));
        }
        self.read(&[
            "rev-parse",
            "--verify",
            "-q",
            "--end-of-options",
            &format!("{commit}^{{commit}}"),
        ])
        .map_err(|_| format!("unknown revision {commit:?}"))?;
        let done = |m: String| Ok(Next::Done(Ok(m)));
        match op {
            Op::Worktree => {
                use std::sync::atomic::{AtomicU64, Ordering};
                static NEXT_ID: AtomicU64 = AtomicU64::new(0);
                struct TempIndex(std::path::PathBuf);
                impl Drop for TempIndex {
                    fn drop(&mut self) {
                        let _ = std::fs::remove_file(&self.0);
                    }
                }
                // magit-reset-worktree: check out every file of COMMIT through a
                // temporary index, leaving HEAD and the real index alone.
                self.untracked_clobbered(commit)?;
                // Like magit-with-temp-index: a private index inside the git dir.
                let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);
                let name = format!("index.fred-reset-{}-{seq}", std::process::id());
                let index = self.read(&["rev-parse", "--git-path", &name])?;
                let index = TempIndex(self.root.join(String::from_utf8_lossy(&index).trim()));
                let read_tree: Vec<std::ffi::OsString> = ["read-tree", "--end-of-options", commit]
                    .map(Into::into)
                    .into();
                self.run_index(&read_tree, None, Some(&index.0))?;
                let checkout: Vec<std::ffi::OsString> = ["checkout-index", "--all", "--force"]
                    .map(Into::into)
                    .into();
                self.run_index(&checkout, None, Some(&index.0))?;
                done(format!("Reset worktree to {commit}"))
            }
            Op::Index => {
                // magit-reset-internal with a path: git reset COMMIT -- .
                self.read(&["reset", "-q", commit, "--", "."])?;
                if commit == "HEAD" {
                    super::options::run_hook("magit-post-unstage-hook", &self.root);
                }
                done(format!("Reset index to {commit}"))
            }
            _ => {
                let mode = match op {
                    Op::Mixed => "--mixed",
                    Op::Soft => "--soft",
                    Op::Hard => "--hard",
                    _ => "--keep",
                };
                if op == Op::Hard {
                    self.untracked_clobbered(commit)?;
                } else {
                    self.save_head_message_if_reset_to_parent(commit);
                }
                self.read(&["reset", "-q", mode, commit, "--"])?;
                done(format!("Reset to {commit}"))
            }
        }
    }
}
