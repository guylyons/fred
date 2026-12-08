//! magit-stash.el commands: apply, pop, drop, clear, branch, branch here, format patch.
use super::Question;
use super::branch::Next;
use super::options;
use super::repo::Repo;
use super::workflows::{Operation, Stash};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Apply,
    Pop,
    Drop,
    DropMany(Vec<Stash>),
    Branch,
    BranchHere,
    FormatPatch,
    Clear,
    ClearRef(String),
    MergeConfirm(Operation, Vec<String>),
    ApplyFallback {
        stash: Stash,
        conflicts: Vec<String>,
        prefix: Option<String>,
    },
}

/// Encode both selector and object id into a default answer so renumbering
/// between prompt and execution is rejected cleanly.
fn encode_default(stash: &Stash) -> String {
    format!("{}@{}", stash.selector, stash.id)
}

fn nul_paths(bytes: &[u8]) -> Vec<String> {
    bytes
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect()
}

fn starts_with_error(stdout: &[u8], stderr: &[u8]) -> bool {
    let out = String::from_utf8_lossy(stdout);
    let err = String::from_utf8_lossy(stderr);
    // Emacs's magit-process-git mixes stdout and stderr into one buffer and
    // checks (looking-at "\\`error: ").
    err.starts_with("error: ") || out.starts_with("error: ")
}

impl Repo {
    fn resolve_stash(&self, spec: &str, check_identity: bool) -> Result<Stash, String> {
        if let Some(auto) = self.autostash()
            && (spec == "AUTOSTASH" || spec == auto.id || spec == format!("AUTOSTASH@{}", auto.id))
        {
            return Ok(auto);
        }
        let list = self.stashes()?;
        if let Some((selector, id)) = spec.rsplit_once('@')
            && matches!(id.len(), 40 | 64)
            && id.bytes().all(|b| b.is_ascii_hexdigit())
            && selector.starts_with("stash@{")
        {
            if let Some(found) = list.iter().find(|s| s.selector == selector && s.id == id) {
                return Ok(found.clone());
            }
            if check_identity {
                return Err("stash list changed; refresh and select again".into());
            }
            if let Some(found) = list.iter().find(|s| s.id == id) {
                return Ok(found.clone());
            }
            return Err("stash list changed; refresh and select again".into());
        }
        list.into_iter()
            .find(|s| s.selector == spec || s.id == spec)
            .ok_or_else(|| format!("No stash {spec:?}"))
    }

    /// magit--run-git-stash: Ok(Some(true)) exit 0, Ok(Some(false)) exit 1
    /// with installed conflicts (not starting with "error: "), Ok(None) failed.
    fn run_git_stash(&self, args: &[&str]) -> Result<Option<bool>, String> {
        let (code, stdout, stderr) = self.run_status(args, None)?;
        match (code, starts_with_error(&stdout, &stderr)) {
            (0, _) => Ok(Some(true)),
            (1, false) => Ok(Some(false)),
            _ => Ok(None),
        }
    }

    /// magit-stash--apply-1: try --index, then plain apply, then --3way / --reject.
    fn apply_stash(
        &self,
        stash: &Stash,
        pop: bool,
        prefix: Option<String>,
    ) -> Result<Next, String> {
        let p = prefix.as_deref().unwrap_or("");
        if pop {
            if stash.selector == "AUTOSTASH" {
                return Err("Cannot pop rebase AUTOSTASH".into());
            }
            self.check_stash(stash)?;
        }
        // Step 1: git stash apply --index <id>
        if let Some(clean) = self.run_git_stash(&["stash", "apply", "--index", &stash.id])? {
            if clean {
                if pop {
                    self.check_stash(stash)?;
                    self.read(&["stash", "drop", &stash.selector])?;
                    return Ok(Next::Done(Ok(format!(
                        "{p}Stash popped; saved index restored"
                    ))));
                }
                return Ok(Next::Done(Ok(format!(
                    "{p}Stash applied; saved index restored"
                ))));
            }
            // Exit 1 without "error: " => conflict installed; always keep stash.
            return Ok(Next::Done(Ok(format!(
                "{p}Stash applied with conflicts; stash retained"
            ))));
        }
        // Step 2: git stash apply <id> (index could not be applied; always keep stash).
        if let Some(clean) = self.run_git_stash(&["stash", "apply", &stash.id])? {
            let msg = if clean {
                "Stash applied without its saved index; stash retained"
            } else {
                "Stash applied with conflicts; stash retained"
            };
            return Ok(Next::Done(Ok(format!("{p}{msg}"))));
        }
        // Step 3: fall back to git apply --3way or --reject.
        let range = format!("{}^..{}", stash.id, stash.id);
        let stashed = nul_paths(&self.read(&["diff", "-z", "--name-only", &range, "--"])?);
        let mut conflicts = Vec::new();
        if !stashed.is_empty() {
            let literal: Vec<String> = stashed.iter().map(|f| format!(":(literal){f}")).collect();
            let mut unstaged_args = vec!["diff", "-z", "--name-only", "--"];
            unstaged_args.extend(literal.iter().map(String::as_str));
            conflicts.extend(nul_paths(&self.read(&unstaged_args)?));
            // Upstream: (magit-untracked-files t stashed) includes ignored files.
            let mut untracked_args = vec!["ls-files", "-z", "--others", "--"];
            untracked_args.extend(literal.iter().map(String::as_str));
            conflicts.extend(nul_paths(&self.read(&untracked_args)?));
            conflicts.sort();
            conflicts.dedup();
        }
        if conflicts.is_empty() || !options::confirm("stash-apply-3way") {
            return self.apply_stash_fallback(stash, &conflicts, "--3way", prefix.as_deref());
        }
        let plural = if conflicts.len() > 1 { "s" } else { "" };
        let list = conflicts.join(", ");
        let prompt = format!(
            "Could not apply stash because of unstaged changes ({list}). [s] stage file{plural} and apply with \"git apply --3way\", [r] apply with \"git apply --reject\", [c] cancel: "
        );
        Ok(Next::Ask(
            Question::Stash(Op::ApplyFallback {
                stash: stash.clone(),
                conflicts,
                prefix,
            }),
            vec![prompt],
            vec![String::new()],
        ))
    }

    fn apply_stash_fallback(
        &self,
        stash: &Stash,
        stage: &[String],
        arg: &str,
        prefix: Option<&str>,
    ) -> Result<Next, String> {
        let p = prefix.unwrap_or("");
        if arg == "--3way" && !stage.is_empty() {
            let literal: Vec<String> = stage.iter().map(|f| format!(":(literal){f}")).collect();
            let mut add = vec!["add", "--"];
            add.extend(literal.iter().map(String::as_str));
            self.read(&add)?;
        }
        let range = format!("{}^..{}", stash.id, stash.id);
        let patch = self.read(&[
            "diff",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "--no-ext-diff",
            "--binary",
            &range,
        ])?;
        let (code, _stdout, stderr) = self.run_status(&["apply", arg, "-"], Some(&patch))?;
        if code == 0 {
            return Ok(Next::Done(Ok(format!(
                "{p}Stash applied with git apply {arg}; stash retained"
            ))));
        }
        let err = String::from_utf8_lossy(&stderr);
        let installed = code == 1
            && ((arg == "--3way"
                && (err.contains("with conflicts")
                    || self.status()?.entries.iter().any(|e| e.conflict)))
                || (arg == "--reject"
                    && (err.contains("Rejected hunk")
                        || (err.contains("with ") && err.contains("reject")))));
        if installed {
            Ok(Next::Done(Ok(format!(
                "{p}Stash applied with git apply {arg}; stash retained"
            ))))
        } else {
            Err(format!("git apply {arg}: {}", err.trim()))
        }
    }

    fn drop_one(&self, stash: &Stash) -> Result<String, String> {
        if stash.selector == "AUTOSTASH" {
            return Err("Cannot drop rebase AUTOSTASH".into());
        }
        self.check_stash(stash)?;
        let short = String::from_utf8_lossy(&self.read(&["rev-parse", "--short", &stash.id])?)
            .trim()
            .to_owned();
        self.read(&["rev-parse", &stash.selector])?;
        self.read(&["stash", "drop", &stash.selector])?;
        Ok(format!("Deleted refs/{} (was {short})", stash.selector))
    }

    pub fn stash_prompts(&self, op: &Op, at_point: Option<Stash>) -> (Vec<String>, Vec<String>) {
        let default_stash = at_point
            .or_else(|| {
                self.stashes().ok().and_then(|mut v| {
                    if v.is_empty() {
                        None
                    } else {
                        Some(v.remove(0))
                    }
                })
            })
            .or_else(|| self.autostash());
        let (label, def) = match &default_stash {
            Some(s) => (s.selector.clone(), encode_default(s)),
            None => ("stash@{0}".into(), "stash@{0}".into()),
        };
        match op {
            Op::Apply => (vec![format!("Apply stash (default {label}): ")], vec![def]),
            Op::Pop => (vec![format!("Pop stash (default {label}): ")], vec![def]),
            Op::Drop => (vec![format!("Drop stash (default {label}): ")], vec![def]),
            Op::DropMany(stashes) => (
                vec![format!("Drop {} stashes? (y or n) ", stashes.len())],
                vec![String::new()],
            ),
            Op::Branch | Op::BranchHere => (
                vec![
                    format!("Branch stash (default {label}): "),
                    "Branch name: ".into(),
                ],
                vec![def, String::new()],
            ),
            Op::FormatPatch => (
                vec![format!("Create patch from stash (default {label}): ")],
                vec![def],
            ),
            Op::Clear => (
                vec!["Drop all stashes in refs/stash? (y or n) ".into()],
                vec![String::new()],
            ),
            Op::ClearRef(refname) => (
                vec![format!("Drop all stashes in {refname}? (y or n) ")],
                vec![String::new()],
            ),
            Op::MergeConfirm(..) | Op::ApplyFallback { .. } => (vec![], vec![]),
        }
    }

    pub fn stash_step(&self, op: Op, a: &[String]) -> Result<Next, String> {
        let at = |i: usize| a.get(i).map(String::as_str).unwrap_or("");
        let done = |m: String| Ok(Next::Done(Ok(m)));
        match op {
            Op::Clear => {
                if !matches!(at(0).trim(), "y" | "yes") {
                    return Err("Abort".into());
                }
                self.read(&["update-ref", "-d", "refs/stash"])?;
                done("Dropped all stashes in refs/stash".into())
            }
            Op::ClearRef(refname) => {
                if !matches!(at(0).trim(), "y" | "yes") {
                    return Err("Abort".into());
                }
                self.read(&["update-ref", "-d", &refname])?;
                done(format!("Dropped all stashes in {refname}"))
            }
            Op::DropMany(stashes) => {
                if !matches!(at(0).trim(), "y" | "yes") {
                    return Err("Abort".into());
                }
                for stash in &stashes {
                    if stash.selector == "AUTOSTASH" {
                        return Err("Cannot drop rebase AUTOSTASH".into());
                    }
                    self.check_stash(stash)?;
                }
                // Drop highest index first (reverse of listing order) so earlier
                // selectors don't shift before they are dropped.
                let mut last = String::new();
                for stash in stashes.iter().rev() {
                    last = self.drop_one(stash)?;
                }
                done(last)
            }
            Op::ApplyFallback {
                stash,
                conflicts,
                prefix,
            } => match at(0).trim() {
                "s" => self.apply_stash_fallback(&stash, &conflicts, "--3way", prefix.as_deref()),
                "r" => self.apply_stash_fallback(&stash, &[], "--reject", prefix.as_deref()),
                _ => Err("Abort".into()),
            },
            Op::MergeConfirm(..) => Err("Abort".into()),
            Op::Apply => {
                let stash = self.resolve_stash(at(0), false)?;
                self.apply_stash(&stash, false, None)
            }
            Op::Pop => {
                let stash = self.resolve_stash(at(0), true)?;
                self.apply_stash(&stash, true, None)
            }
            Op::Drop => {
                let stash = self.resolve_stash(at(0), true)?;
                done(self.drop_one(&stash)?)
            }
            Op::Branch | Op::BranchHere => {
                let stash = self.resolve_stash(at(0), op == Op::Branch)?;
                let branch = at(1);
                if branch.is_empty() || branch.starts_with('-') {
                    return Err(format!("invalid branch name {branch:?}"));
                }
                self.read(&["check-ref-format", "--branch", branch])
                    .map_err(|_| format!("{branch:?} is not a valid branch name"))?;
                if op == Op::Branch {
                    // magit-stash-branch: start where the stash was made.
                    let target = if stash.selector == "AUTOSTASH" {
                        &stash.id
                    } else {
                        &stash.selector
                    };
                    self.read(&["stash", "branch", branch, target])?;
                    return done(format!("Created {branch} from {}", stash.selector));
                }
                // magit-stash-branch-here: start here, adjust upstream, then
                // magit-stash-apply (which keeps the stash, as upstream code).
                let start = self.current_branch().unwrap_or_else(|_| "HEAD".into());
                self.read(&["checkout", "-b", branch, &start, "--"])?;
                self.adjust_upstream(branch, &start);
                self.apply_stash(&stash, false, Some(format!("Created {branch}; ")))
            }
            Op::FormatPatch => {
                let stash = self.resolve_stash(at(0), false)?;
                let name = String::from_utf8_lossy(&self.read(&[
                    "log",
                    "-1",
                    "--format=0001-%f.patch",
                    &stash.id,
                    "--",
                ])?)
                .trim()
                .to_owned();
                let patch = self.read(&["stash", "show", "-p", &stash.id])?;
                let path = self.root.join(&name);
                // create_new: never follow a symlink or replace an existing file.
                use std::io::Write;
                let mut file = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)
                    .map_err(|e| format!("{name}: {e}"))?;
                file.write_all(&patch).map_err(|e| e.to_string())?;
                done(format!("Wrote {name}"))
            }
        }
    }
}
