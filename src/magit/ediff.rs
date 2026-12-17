//! magit-ediff.el, adapted: Fred has no Ediff, so comparisons run the user's
//! `git difftool` and conflicts their `git mergetool`, in the terminal.
use super::branch::Next;
use super::repo::{Repo, literal_pathspec};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// magit-ediff-resolve-rest / magit-git-mergetool: unresolved conflicts.
    ResolveRest,
    /// magit-ediff-resolve-all: all conflicts (including resolved hunks).
    ResolveAll,
    ShowUnstaged,
    ShowStaged,
    ShowWorktree,
    ShowCommit,
    /// magit-ediff-compare: two revisions or a range.
    Compare,
    /// Second step of `Compare` when first answer was a single revision.
    CompareWith(String),
    ShowStash,
}

fn rev_value(v: &str) -> Result<&str, String> {
    if v.is_empty() || v.starts_with('-') || v.chars().any(char::is_control) {
        return Err(format!("invalid revision {v:?}"));
    }
    Ok(v)
}

fn file_value(v: &str) -> Result<&str, String> {
    if v.is_empty() || v.chars().any(char::is_control) {
        return Err(format!("invalid file {v:?}"));
    }
    Ok(v)
}

impl Repo {
    pub fn unmerged_files(&self) -> Vec<String> {
        self.read(&["diff", "--name-only", "--diff-filter=U", "-z"])
            .map(|o| {
                o.split(|b| *b == 0)
                    .filter(|f| !f.is_empty())
                    .map(|f| String::from_utf8_lossy(f).into_owned())
                    .collect()
            })
            .unwrap_or_default()
    }
    pub fn ediff_prompts(
        &self,
        op: &Op,
        file: Option<String>,
        commit: Option<String>,
        stash: Option<String>,
    ) -> Result<(Vec<String>, Vec<String>), String> {
        let ask = |p: &str, d: &str| {
            if d.is_empty() {
                format!("{p}: ")
            } else {
                format!("{p} (default {d}): ")
            }
        };
        let file = file.unwrap_or_default();
        Ok(match op {
            Op::ResolveRest | Op::ResolveAll => {
                let unmerged = self.unmerged_files();
                if unmerged.is_empty() {
                    return Err("There are no unresolved conflicts".into());
                }
                let d = if unmerged.contains(&file) {
                    file
                } else {
                    unmerged.into_iter().next().unwrap_or_default()
                };
                (vec![ask("Resolve", &d)], vec![d])
            }
            Op::ShowUnstaged => (
                vec![ask("Show unstaged changes in file", &file)],
                vec![file],
            ),
            Op::ShowStaged => (vec![ask("Show staged changes in file", &file)], vec![file]),
            Op::ShowWorktree => (
                vec![ask("Show working tree changes in file", &file)],
                vec![file],
            ),
            Op::ShowCommit => {
                let d = commit.unwrap_or_else(|| "HEAD".into());
                (vec![ask("Show commit", &d)], vec![d])
            }
            Op::Compare => {
                let a = commit.unwrap_or_default();
                (vec![ask("Compare revision (or A..B)", &a)], vec![a])
            }
            Op::CompareWith(_) => (
                vec!["With revision (B, default worktree): ".into()],
                vec![String::new()],
            ),
            Op::ShowStash => {
                let stashes = self.stashes().unwrap_or_default();
                if stashes.is_empty() && stash.is_none() {
                    return Err("No stashes".into());
                }
                let d = stash.unwrap_or_else(|| {
                    stashes
                        .first()
                        .map(|s| s.selector.clone())
                        .unwrap_or_else(|| "stash@{0}".into())
                });
                (vec![ask("Show stash", &d)], vec![d])
            }
        })
    }
    pub fn ediff_step(&self, op: Op, a: &[String], args: &[String]) -> Result<Next, String> {
        let at = |i: usize| a.get(i).map(String::as_str).unwrap_or("").trim();
        // magit-git-mergetool:--tool applies ONLY to mergetool, never leaks into difftool.
        let mergetool_args: Vec<String> = args
            .iter()
            .filter(|x| x.starts_with("--tool="))
            .cloned()
            .collect();
        let difftool = |mut flags: Vec<String>,
                        mut revs: Vec<String>,
                        file: Option<&str>|
         -> Result<Next, String> {
            let mut argv = vec!["difftool".to_owned(), "-y".into()];
            argv.append(&mut flags);
            if !revs.is_empty() {
                argv.push("--end-of-options".into());
                argv.append(&mut revs);
            }
            argv.push("--".into());
            if let Some(f) = file {
                let f = file_value(f)?;
                argv.push(
                    literal_pathspec(Path::new(f))
                        .to_string_lossy()
                        .into_owned(),
                );
            }
            Ok(Next::Git(argv))
        };
        let verify_rev = |r: &str| -> Result<(), String> {
            self.read(&[
                "rev-parse",
                "--verify",
                "-q",
                "--end-of-options",
                &format!("{r}^{{commit}}"),
            ])
            .map(|_| ())
            .map_err(|_| format!("unknown revision {r:?}"))
        };
        match op {
            Op::ResolveRest | Op::ResolveAll => {
                let f = file_value(at(0))?;
                if !self.unmerged_files().iter().any(|u| u == f) {
                    return Err(format!("{f} has no conflicts"));
                }
                let mut argv = vec![];
                if op == Op::ResolveAll {
                    argv.extend(["-c".into(), "mergetool.hideResolved=false".into()]);
                }
                argv.push("mergetool".into());
                argv.extend(mergetool_args);
                argv.extend([
                    "--".into(),
                    literal_pathspec(Path::new(f))
                        .to_string_lossy()
                        .into_owned(),
                ]);
                Ok(Next::Git(argv))
            }
            Op::ShowUnstaged => difftool(vec![], vec![], Some(at(0))),
            Op::ShowStaged => difftool(vec!["--cached".into()], vec![], Some(at(0))),
            Op::ShowWorktree => difftool(vec![], vec!["HEAD".into()], Some(at(0))),
            Op::ShowCommit => {
                let c = rev_value(at(0))?;
                verify_rev(c)?;
                let has_parent = self
                    .read(&[
                        "rev-parse",
                        "--verify",
                        "-q",
                        "--end-of-options",
                        &format!("{c}^"),
                    ])
                    .is_ok();
                let base = if has_parent {
                    format!("{c}^")
                } else {
                    self.run(
                        &[
                            "hash-object".into(),
                            "-t".into(),
                            "tree".into(),
                            "--stdin".into(),
                        ],
                        Some(b""),
                    )
                    .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                    .unwrap_or_else(|_| "4b825dc642cb6eb9a060e54bf8d69288fbee4904".into())
                };
                difftool(vec![], vec![base, c.into()], None)
            }
            Op::Compare => {
                let first = rev_value(at(0))?;
                if first.contains("..") {
                    self.read(&["rev-parse", "--revs-only", "--end-of-options", first])
                        .ok()
                        .filter(|o| !o.is_empty())
                        .ok_or_else(|| format!("unknown range {first:?}"))?;
                    return difftool(vec![], vec![first.to_owned()], None);
                }
                verify_rev(first)?;
                if a.len() >= 2 {
                    let mut revs = vec![first.to_owned()];
                    if !at(1).is_empty() {
                        let b = rev_value(at(1))?;
                        verify_rev(b)?;
                        revs.push(b.into());
                    }
                    return difftool(vec![], revs, None);
                }
                Ok(Next::Ask(
                    super::Question::Ediff(Op::CompareWith(first.to_owned())),
                    vec!["With revision (B, default worktree): ".into()],
                    vec![String::new()],
                ))
            }
            Op::CompareWith(first) => {
                let mut revs = vec![first];
                if !at(0).is_empty() {
                    let b = rev_value(at(0))?;
                    verify_rev(b)?;
                    revs.push(b.into());
                }
                difftool(vec![], revs, None)
            }
            Op::ShowStash => {
                let s = rev_value(at(0))?;
                verify_rev(s).map_err(|_| format!("unknown stash {s:?}"))?;
                difftool(vec![], vec![format!("{s}^"), s.into()], None)
            }
        }
    }
}
