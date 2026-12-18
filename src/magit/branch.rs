//! magit-branch.el suffixes.
use super::repo::{Repo, label};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// l: existing local, remote-tracking (create + pushRemote) or new name.
    CheckoutLocal,
    /// l with a new name: read the starting point.
    CheckoutNew(String),
    /// n
    Create,
    /// c
    CreateCheckout,
    /// s / S (optionally with Visual-region FROM commit)
    Spinoff,
    Spinout,
    SpinoffFrom(String),
    SpinoutFrom(String),
    /// m (single-step for direct calls/tests; two-step RenameAsk/RenameTo for interactive)
    Rename,
    RenameAsk {
        force: bool,
    },
    RenameTo {
        old: String,
        force: bool,
    },
    /// X, and its confirmation for a dirty current branch (`ResetSetUpstream` for C-u).
    Reset,
    ResetSetUpstream,
    /// X after the branch: read the target, defaulting to that branch's upstream.
    ResetTo(String),
    ResetToUpstream(String),
    ResetConfirmed(String, String),
    ResetConfirmedUpstream(String, String),
    /// x, and its follow-up questions (`DeleteForce` for C-u).
    Delete,
    DeleteForce,
    DeleteRemote(String),
    DeleteRemoteForce(String),
    DeleteRemoteUnmerged(String),
    DeleteCurrent(String),
    DeleteCurrentForce(String),
    /// Current branch, checkout target (None detaches): confirm unmerged deletion.
    DeleteCurrentUnmerged(String, Option<String>),
    DeleteUnmerged(String),
    /// magit-branch-maybe-delete-pr-remote: (remote, fetch_refspec).
    DeletePrRemote(String, String),
    /// Visual-region multi-branch deletion: (branches, force).
    DeleteMany(Vec<String>, bool),
    DeleteManyConfirm(Vec<String>, bool, DeleteManyKind),
    /// magit-branch-read-upstream-first: two-prompt (unit-test compat) and two-step interactive.
    StartFirst(Box<Op>),
    StartFirstAsk(Box<Op>),
    StartFirstName(Box<Op>, String),
    StartFirstStart(Box<Op>, String),
    /// Rename: also rename the push target (remote, old, new)?
    RenameRemote(String, String, String),
    /// magit-branch-or-checkout: a revision, or a new branch's name.
    OrCheckout,
    OrCheckoutNew(String),
    /// magit-checkout-remote-ref: the remote, then one of its refs.
    RemoteRef,
    RemoteRefFetch(String),
    /// magit-branch-configure scope prompt (when detached, C-u, or from direct-configure `b C`).
    ConfigureScope,
    /// magit-edit-line-commit / magit-diff-edit-hunk-commit `edit-published` confirmation.
    EditPublished(String),
    /// magit-update-default-branch and its follow-up questions.
    UpdateDefault,
    /// The default is unchanged: replace upstreams named the answer with it.
    UpdateDefaultReplace(String),
    /// Read the old name, then confirm.
    UpdateDefaultOld(String, String),
    UpdateDefaultConfirm(String, String, String),
}

/// What the session should do after a branch step.
#[derive(Debug)]
pub enum Next {
    Done(Result<String, String>),
    Ask(super::Question, Vec<String>, Vec<String>),
    /// A network command for the terminal (delete on a remote).
    Git(Vec<String>),
    /// Open Fred's commit draft with this message and commit args (merge --edit).
    Draft(Vec<u8>, Vec<String>),
    /// Show a diff (merge preview).
    Show(super::diff::Target),
    /// A terminal Git command that may open an editor (Fred, like with-editor).
    GitEditor(Vec<String>),
    /// An interactive rebase's captured todo list to edit.
    Todo(super::rebase::Plan),
    /// Run an interactive rebase with its prepared todo list.
    Replay(super::rebase::Plan),
    /// Show the status of another worktree.
    Status(std::path::PathBuf),
    /// Show a log, shortlog or cherry buffer.
    View(super::Kind),
    /// A prepared terminal Git invocation (clone, with follow-up work).
    Invoke(super::repo::GitInvocation),
    /// Visit a file (a cover letter).
    Visit(std::path::PathBuf),
    /// A shell command for the terminal (magit-shell-command).
    Shell(String),
    /// Open `magit-branch-configure` (`c`) scoped to this local branch.
    ConfigureBranch(String),
    /// Open `magit-remote-configure` (`e`) scoped to this remote.
    ConfigureRemote(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteManyKind {
    Local,
    LocalUnmerged,
    RemoteUnmerged,
    Remote,
}

pub(crate) fn is_stash_ref(s: &str) -> bool {
    s.starts_with("stash@{")
        && s.ends_with('}')
        && s.len() > 8
        && s[7..s.len() - 1].bytes().all(|b| b.is_ascii_digit())
}

fn name(v: &str) -> Result<&str, String> {
    if v.is_empty() || v.starts_with('-') || v.chars().any(char::is_control) {
        return Err(format!("invalid name {v:?}"));
    }
    Ok(v)
}

impl Repo {
    pub(super) fn ok(&self, args: &[&str]) -> bool {
        self.read(args).is_ok()
    }
    fn git(&self, args: &[&str]) -> Result<(), String> {
        self.read(args).map(|_| ())
    }
    pub(super) fn local_branch(&self, b: &str) -> bool {
        self.ok(&["show-ref", "--verify", "-q", &format!("refs/heads/{b}")])
    }
    pub(super) fn remote_branch(&self, b: &str) -> bool {
        self.ok(&["show-ref", "--verify", "-q", &format!("refs/remotes/{b}")])
    }
    pub(super) fn branch_exists(&self, b: &str) -> bool {
        self.local_branch(b) || self.remote_branch(b)
    }
    pub(super) fn commitish(&self, rev: &str) -> Result<String, String> {
        let rev = name(rev)?;
        self.read(&[
            "rev-parse",
            "--verify",
            "-q",
            "--end-of-options",
            &format!("{rev}^{{commit}}"),
        ])
        .map(|_| rev.to_owned())
        .map_err(|_| format!("Not a valid starting-point: {rev}"))
    }
    /// magit-branch--read-name: valid and not taken.
    pub(super) fn new_branch(&self, b: &str) -> Result<String, String> {
        let b = name(b)?;
        if self.local_branch(b) {
            return Err(format!("Cannot create {b}; it already exists"));
        }
        self.git(&["check-ref-format", "--branch", b])
            .map_err(|_| format!("{b:?} is not a valid branch name"))?;
        Ok(b.to_owned())
    }
    /// magit-anything-modified-p t (ignore submodules).
    fn modified(&self) -> bool {
        !self.ok(&["diff", "--quiet", "--ignore-submodules"])
            || !self.ok(&["diff", "--cached", "--quiet", "--ignore-submodules"])
    }
    /// magit-get-tracked: resolve the remote ref for `refs/remotes/<remote>/<short>`
    /// using the most specific matching `remote.<remote>.fetch` refspec, falling back
    /// to `refs/heads/<short>`.
    pub(super) fn tracked_remote_ref(&self, remote: &str, short: &str) -> String {
        let safe =
            |s: &str| !s.is_empty() && !s.starts_with('-') && !s.chars().any(char::is_control);
        let target = format!("refs/remotes/{remote}/{short}");
        let mut best: Option<(usize, String)> = None;
        if let Ok(out) = self.read(&[
            "config",
            "--get-all",
            "--",
            &format!("remote.{remote}.fetch"),
        ]) {
            for raw in String::from_utf8_lossy(&out).lines() {
                let spec = raw.trim().strip_prefix('+').unwrap_or(raw.trim());
                let Some((src, dst)) = spec.split_once(':') else {
                    continue;
                };
                if dst == target && safe(src) {
                    return src.to_owned();
                }
                if let Some((dp, ds)) = dst.split_once('*')
                    && let Some(mid) = target.strip_prefix(dp).and_then(|s| s.strip_suffix(ds))
                    && let Some((sp, ss)) = src.split_once('*')
                {
                    let resolved = format!("{sp}{mid}{ss}");
                    let specificity = dp.len() + ds.len();
                    if safe(&resolved) && best.as_ref().is_none_or(|(b, _)| specificity > *b) {
                        best = Some((specificity, resolved));
                    }
                }
            }
        }
        best.map(|(_, r)| r)
            .unwrap_or_else(|| format!("refs/heads/{short}"))
    }
    /// Short SHA for a ref (for recovery messages when deleting refs).
    fn short_oid(&self, reference: &str) -> Option<String> {
        self.read(&[
            "rev-parse",
            "--short",
            "--verify",
            "-q",
            "--end-of-options",
            reference,
        ])
        .ok()
        .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
        .filter(|s| !s.is_empty())
    }
    pub(super) fn upstream_of(&self, b: &str) -> Option<String> {
        let out = self
            .read(&["rev-parse", "--abbrev-ref", &format!("{b}@{{upstream}}")])
            .ok()?;
        Some(String::from_utf8_lossy(&out).trim().to_owned()).filter(|s| !s.is_empty())
    }
    /// magit-split-branch-name for remote-tracking names: the longest known remote.
    pub(crate) fn remote_split(&self, name: &str) -> Option<(String, String)> {
        let mut remotes = self.remotes().ok()?;
        remotes.sort_by_key(|r| std::cmp::Reverse(r.len()));
        remotes.into_iter().find_map(|r| {
            let rest = name.strip_prefix(&r)?.strip_prefix('/')?;
            (!rest.is_empty()).then(|| (r.clone(), rest.to_owned()))
        })
    }
    /// magit-branch-merged-p for a local or remote ref: merged into its upstream
    /// (for local branches) and into TARGET (`None` -> current branch/HEAD, `Some("")` -> any other local).
    fn merged_ref(&self, reference: &str, local_name: Option<&str>, target: Option<&str>) -> bool {
        if let Some(branch) = local_name
            && let Some(u) = self.upstream_of(branch)
            && !self.ok(&["merge-base", "--is-ancestor", reference, &u])
        {
            return false;
        }
        match target {
            Some("") => self
                .read(&[
                    "for-each-ref",
                    "--format=%(refname:short)",
                    "--contains",
                    reference,
                    "refs/heads/",
                ])
                .is_ok_and(|o| {
                    String::from_utf8_lossy(&o)
                        .lines()
                        .any(|b| Some(b) != local_name)
                }),
            Some(t) => self.ok(&["merge-base", "--is-ancestor", reference, t]),
            None => match self.current_branch() {
                Ok(c) => self.ok(&[
                    "merge-base",
                    "--is-ancestor",
                    reference,
                    &format!("refs/heads/{c}"),
                ]),
                Err(_) if local_name.is_none() => {
                    self.ok(&["merge-base", "--is-ancestor", reference, "HEAD"])
                }
                Err(_) => false,
            },
        }
    }
    fn merged(&self, branch: &str, target: Option<&str>) -> bool {
        self.merged_ref(&format!("refs/heads/{branch}"), Some(branch), target)
    }
    /// magit-get-indirect-upstream-branch with FORCE, else magit-main-branch.
    fn delete_target(&self, branch: &str) -> Option<String> {
        let indirect = self.upstream_of(branch).filter(|u| {
            self.config(&format!("branch.{branch}.remote"))
                .is_some_and(|r| r != "." && u.strip_prefix(&format!("{r}/")) == Some(branch))
                && self.ok(&[
                    "merge-base",
                    "--is-ancestor",
                    u,
                    &format!("refs/heads/{branch}"),
                ])
        });
        let main = || {
            self.config("init.defaultBranch")
                .into_iter()
                .chain(["main", "master", "trunk", "development"].map(String::from))
                .find(|b| self.local_branch(b))
        };
        indirect.or_else(main).filter(|t| t != branch)
    }
    /// git reset --hard silently replaces untracked files the target tracks.
    pub(super) fn untracked_clobbered(&self, to: &str) -> Result<(), String> {
        use std::os::unix::ffi::OsStrExt;
        let index = self.read(&["ls-files", "-z"])?;
        let index: std::collections::HashSet<&[u8]> = index.split(|b| *b == 0).collect();
        let target = self.read(&["ls-tree", "-r", "-z", "--name-only", "--end-of-options", to])?;
        let refuse = |p: &[u8]| {
            Err(format!(
                "Untracked {} would be overwritten; move it first",
                label(Path::new(&String::from_utf8_lossy(p).into_owned()))
            ))
        };
        for t in target.split(|b| *b == 0).filter(|t| !t.is_empty()) {
            let path = self.root.join(std::ffi::OsStr::from_bytes(t));
            // The target's file replaces an untracked file, or a directory that
            // holds untracked files.
            if let Ok(meta) = path.symlink_metadata() {
                if meta.is_dir() {
                    let mut args: Vec<std::ffi::OsString> = vec![
                        "ls-files".into(),
                        "--others".into(),
                        "-z".into(),
                        "--".into(),
                    ];
                    args.push(std::ffi::OsStr::from_bytes(t).to_owned());
                    if !self.run(&args, None)?.is_empty() {
                        return refuse(t);
                    }
                } else if !index.contains(t) {
                    return refuse(t);
                }
            }
            // The target's directory replaces an untracked file.
            for (n, _) in t.iter().enumerate().filter(|(_, b)| **b == b'/') {
                let ancestor = &t[..n];
                let p = self.root.join(std::ffi::OsStr::from_bytes(ancestor));
                if p.symlink_metadata().is_ok_and(|m| !m.is_dir()) && !index.contains(ancestor) {
                    return refuse(ancestor);
                }
            }
        }
        Ok(())
    }
    /// magit-get-indirect-upstream-branch: if local `start` matches
    /// `magit-branch-prefer-remote-upstream` (exact name if valid branch ref, else
    /// Emacs regexp), tracks `<remote>/<start>` (`remote != "."`), and that remote
    /// branch is an ancestor of `start`, return `<remote>/<start>`.
    fn indirect_upstream(&self, start: &str) -> Option<String> {
        if !self.local_branch(start) {
            return None;
        }
        let preferred = super::options::strings("magit-branch-prefer-remote-upstream", &[]);
        let listed = preferred.iter().any(|p| {
            if !p.starts_with('-') && self.ok(&["check-ref-format", "--branch", p]) {
                p == start
            } else {
                regex::Regex::new(&super::options::emacs_regex(p))
                    .is_ok_and(|re| re.is_match(start))
            }
        });
        if !listed {
            return None;
        }
        let remote = self
            .config(&format!("branch.{start}.remote"))
            .filter(|r| !r.is_empty() && r != ".")?;
        let u = self.upstream_of(start)?;
        if u.strip_prefix(&format!("{remote}/")) == Some(start)
            && self.ok(&[
                "merge-base",
                "--is-ancestor",
                &u,
                &format!("refs/heads/{start}"),
            ])
        {
            Some(u)
        } else {
            None
        }
    }
    /// magit-branch-maybe-adjust-upstream: magit-branch-prefer-remote-upstream
    /// and magit-branch-adjust-remote-upstream-alist.
    pub(super) fn adjust_upstream(&self, branch: &str, start: &str) {
        use super::options;
        let indirect = if self.upstream_of(branch).is_some() {
            self.indirect_upstream(start)
        } else {
            None
        };
        let rule = || -> Option<String> {
            if !self.remote_branch(start) {
                return None;
            }
            let (_, short) = self.remote_split(start)?;
            let Some(toml::Value::Array(rules)) =
                options::value("magit-branch-adjust-remote-upstream-alist")
            else {
                return None;
            };
            rules.iter().filter_map(|r| r.as_array()).find_map(|r| {
                let upstream = r.first()?.as_str()?;
                let applies = match r.get(1)? {
                    toml::Value::Array(names) => {
                        !names.iter().any(|n| n.as_str() == Some(short.as_str()))
                    }
                    toml::Value::String(re) => regex::Regex::new(&options::emacs_regex(re))
                        .is_ok_and(|re| re.is_match(&short)),
                    _ => false,
                };
                (applies && self.branch_exists(upstream)).then(|| upstream.to_owned())
            })
        };
        if let Some(u) = indirect.or_else(rule) {
            let _ = self.git(&["branch", &format!("--set-upstream-to={u}"), "--", branch]);
        }
    }
    /// Filtered `magit-branch-name-suggestions` (omitting already-existing local branches,
    /// plus stripped remote branch name when `start` is a remote branch).
    pub(super) fn suggestions_for(&self, start: Option<&str>) -> (Option<String>, String) {
        let mut items: Vec<String> = vec![];
        let mut default_name: Option<String> = None;
        if let Some(s) = start
            && self.remote_branch(s)
            && let Some((_, short)) = self.remote_split(s)
            && !self.local_branch(&short)
        {
            default_name = Some(short.clone());
            items.push(short);
        }
        for s in super::options::strings("magit-branch-name-suggestions", &[]) {
            if !s.is_empty() && !self.local_branch(&s) && !items.contains(&s) {
                items.push(s);
            }
        }
        let hint = if items.is_empty() {
            String::new()
        } else {
            format!(" (suggestions: {})", items.join(" "))
        };
        (default_name, hint)
    }
    /// magit-branch-maybe-delete-pr-remote: after deleting a local branch, check if
    /// `branch.<b >.pullRequestRemote` points to a single-PR remote whose fetch refspec
    /// matches this branch. Returns `Some((remote, refspec))` when the user should confirm
    /// deleting the remote; silently unsets the refspec if other fetch refspecs remain.
    fn check_pr_remote(&self, branch: &str) -> Option<(String, String)> {
        let remote = self
            .config(&format!("branch.{branch}.pullRequestRemote"))
            .filter(|r| !r.is_empty())?;
        let variable = format!("remote.{remote}.fetch");
        let out = self.read(&["config", "--get-all", "--", &variable]).ok()?;
        let refspecs: Vec<String> = String::from_utf8_lossy(&out)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect();
        let wildcard = format!("+refs/heads/*:refs/remotes/{remote}/*");
        if refspecs.iter().any(|s| s == &wildcard) {
            return None;
        }
        let refspec = if self
            .config(&format!("branch.{branch}.pushRemote"))
            .as_deref()
            == Some(remote.as_str())
        {
            format!("+refs/heads/{branch}:refs/remotes/{remote}/{branch}")
        } else {
            let merge = self.config(&format!("branch.{branch}.merge"))?;
            let short = merge.strip_prefix("refs/heads/")?;
            format!("+refs/heads/{short}:refs/remotes/{remote}/{short}")
        };
        if !refspecs.iter().any(|s| s == &refspec) {
            return None;
        }
        if refspecs.len() == 1 {
            Some((remote, refspec))
        } else {
            let pattern = format!("^{}$", regex::escape(&refspec));
            let _ = self.git(&["config", "--unset-all", "--", &variable, &pattern]);
            None
        }
    }
    pub fn branch_choices(&self) -> Vec<String> {
        // magit-list-refs-namespaces and magit-list-refs-sortby.
        let namespaces = super::options::strings(
            "magit-list-refs-namespaces",
            &["refs/heads", "refs/remotes", "refs/tags"],
        );
        let sort: Vec<String> = super::options::strings("magit-list-refs-sortby", &[])
            .into_iter()
            .map(|s| format!("--sort={s}"))
            .collect();
        let mut argv: Vec<&str> = vec!["for-each-ref", "--format=%(refname:short)"];
        argv.extend(sort.iter().map(String::as_str));
        argv.push("--");
        argv.extend(namespaces.iter().map(String::as_str));
        self.read(&argv)
            .map(|o| {
                String::from_utf8_lossy(&o)
                    .lines()
                    .filter(|l| !l.ends_with("/HEAD"))
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }
    /// Branch choices for `magit-checkout` (`b b`): excludes current branch, puts
    /// contextual default (`at_point` else `@{-1}`) first.
    pub fn checkout_choices(&self, at_point: Option<&str>) -> Vec<String> {
        let current = self.current_branch().ok();
        let prev = self
            .read(&["rev-parse", "--abbrev-ref", "@{-1}"])
            .ok()
            .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
            .filter(|b| !b.is_empty() && b != "@{-1}" && Some(b.as_str()) != current.as_deref());
        let preferred = at_point
            .filter(|p| Some(*p) != current.as_deref())
            .map(str::to_owned)
            .or(prev);
        let mut choices: Vec<String> = self
            .branch_choices()
            .into_iter()
            .filter(|b| Some(b.as_str()) != current.as_deref())
            .collect();
        if let Some(p) = preferred {
            if let Some(idx) = choices.iter().position(|c| c == &p) {
                let item = choices.remove(idx);
                choices.insert(0, item);
            } else if !p.is_empty() {
                choices.insert(0, p);
            }
        }
        choices
    }

    /// Prompts and defaults for a menu suffix (no contextual point).
    pub fn branch_prompts(&self, op: &Op) -> Result<(Vec<String>, Vec<String>), String> {
        self.branch_prompts_with(op, None)
    }
    /// Prompts and defaults for a menu suffix, honoring contextual branch/commit/stash at point.
    pub fn branch_prompts_with(
        &self,
        op: &Op,
        at_point: Option<&str>,
    ) -> Result<(Vec<String>, Vec<String>), String> {
        let current = self.current_branch().ok();
        let here = current.clone().unwrap_or_else(|| "HEAD".into());
        let start_default = at_point
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| here.clone());
        let local_at_point = at_point.filter(|s| self.local_branch(s)).map(str::to_owned);
        let branch_at_point = at_point
            .filter(|s| self.branch_exists(s))
            .map(str::to_owned);
        let previous = self
            .read(&["rev-parse", "--abbrev-ref", "@{-1}"])
            .ok()
            .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
            .filter(|b| {
                !b.is_empty() && self.local_branch(b) && Some(b.as_str()) != current.as_deref()
            })
            .unwrap_or_default();
        let (_, sug) = self.suggestions_for(None);
        let with_opt_default = |label: &str, d: &str| -> String {
            if d.is_empty() {
                format!("{label}: ")
            } else {
                format!("{label} (default {d}): ")
            }
        };
        let two = |a: String, b: String| {
            (
                vec![a, format!("{b}: ")],
                vec![String::new(), start_default.clone()],
            )
        };
        Ok(match op {
            Op::CheckoutLocal => {
                // magit-branch-checkout default: branch at point (or its stripped local name if local exists).
                let def = branch_at_point
                    .as_deref()
                    .and_then(|b| {
                        if self.local_branch(b) && Some(b) != current.as_deref() {
                            Some(b.to_owned())
                        } else if let Some((_, short)) = self.remote_split(b) {
                            if self.local_branch(&short) {
                                (Some(short.as_str()) != current.as_deref()).then_some(short)
                            } else {
                                Some(b.to_owned())
                            }
                        } else {
                            None
                        }
                    })
                    .or_else(|| (!previous.is_empty()).then_some(previous.clone()))
                    .unwrap_or_default();
                (vec![with_opt_default("Checkout branch", &def)], vec![def])
            }
            Op::StartFirst(inner) => {
                let verb = if **inner == Op::Create {
                    "Create branch"
                } else {
                    "Create and checkout branch"
                };
                (
                    vec![
                        format!("{verb} starting at (default {start_default}): "),
                        format!("Name for new branch{sug}: "),
                    ],
                    vec![start_default.clone(), String::new()],
                )
            }
            Op::StartFirstAsk(inner) => {
                let verb = if **inner == Op::Create {
                    "Create branch"
                } else {
                    "Create and checkout branch"
                };
                (
                    vec![format!("{verb} starting at (default {start_default}): ")],
                    vec![start_default.clone()],
                )
            }
            Op::Create => two(
                format!("Create branch named{sug}: "),
                format!("Create branch starting at (default {start_default})"),
            ),
            Op::CreateCheckout => two(
                format!("Create and checkout branch named{sug}: "),
                format!("Create and checkout branch starting at (default {start_default})"),
            ),
            Op::Spinoff | Op::SpinoffFrom(_) => {
                (vec!["Spin off branch: ".into()], vec![String::new()])
            }
            Op::Spinout | Op::SpinoutFrom(_) => {
                (vec!["Spin out branch: ".into()], vec![String::new()])
            }
            Op::Rename => {
                let def = local_at_point.unwrap_or_else(|| here.clone());
                (
                    vec![
                        with_opt_default("Rename branch", &def),
                        "Rename branch to: ".into(),
                    ],
                    vec![def, String::new()],
                )
            }
            Op::RenameAsk { .. } => {
                let def = local_at_point.unwrap_or_else(|| here.clone());
                (vec![with_opt_default("Rename branch", &def)], vec![def])
            }
            Op::Reset | Op::ResetSetUpstream => {
                let def = local_at_point.unwrap_or_else(|| here.clone());
                (vec![with_opt_default("Reset branch", &def)], vec![def])
            }
            Op::Delete | Op::DeleteForce => {
                let def = branch_at_point
                    .clone()
                    .filter(|b| Some(b.as_str()) != current.as_deref())
                    .or_else(|| (!previous.is_empty()).then_some(previous.clone()))
                    .or(branch_at_point)
                    .unwrap_or_default();
                (vec![with_opt_default("Delete branch", &def)], vec![def])
            }
            Op::OrCheckout => {
                let def = at_point
                    .filter(|p| !p.is_empty() && Some(*p) != current.as_deref())
                    .map(str::to_owned)
                    .or_else(|| (!previous.is_empty()).then_some(previous.clone()))
                    .unwrap_or_default();
                (vec![with_opt_default("Checkout", &def)], vec![def])
            }
            Op::RemoteRef => {
                let remotes = self.remotes().unwrap_or_default();
                if remotes.len() == 1 {
                    (vec![], vec![])
                } else {
                    let d = self.current_remote()?.unwrap_or_default();
                    (
                        vec![with_opt_default("Checkout ref from remote", &d)],
                        vec![d],
                    )
                }
            }
            Op::ConfigureScope => {
                let def = local_at_point.or(current).unwrap_or_default();
                (vec![with_opt_default("Configure branch", &def)], vec![def])
            }
            // Asks only after the remote has been consulted (or runs directly for DeleteMany).
            Op::UpdateDefault | Op::DeleteMany(..) => (vec![], vec![]),
            _ => return Err("not a menu suffix".into()),
        })
    }

    /// Run one answered step: `a` holds answers with empty ones defaulted,
    /// `defaults` the step's own defaults.
    pub fn branch_step(&self, op: Op, a: &[String], defaults: &[String]) -> Next {
        self.branch_step_args(op, a, defaults, &[])
    }
    /// The same, with magit-branch-arguments (-m --merge, -r --recurse-submodules).
    pub fn branch_step_args(
        &self,
        op: Op,
        a: &[String],
        defaults: &[String],
        args: &[String],
    ) -> Next {
        match self.branch_step_inner(op, a, defaults, args) {
            Ok(next) => next,
            Err(e) => Next::Done(Err(e)),
        }
    }
    fn branch_step_inner(
        &self,
        op: Op,
        a: &[String],
        defaults: &[String],
        args: &[String],
    ) -> Result<Next, String> {
        let at = |i: usize| a.get(i).map(String::as_str).unwrap_or("");
        let done = |msg: String| Ok(Next::Done(Ok(msg)));
        let checkout_args: Vec<&str> = args
            .iter()
            .map(String::as_str)
            .filter(|a| matches!(*a, "--merge" | "--recurse-submodules"))
            .collect();
        // Uncommitted changes block creating a branch unless --merge carries them.
        let blocked = || self.modified() && !checkout_args.contains(&"--merge");
        match op {
            Op::StartFirst(inner) => {
                // Two-answer compat path: 'fallback treats a non-rev answer 1 as the branch name.
                let (start, bname) = (at(0), at(1));
                let fallback =
                    super::options::string("magit-branch-read-upstream-first", Some("t"))
                        .as_deref()
                        == Some("fallback");
                let valid_start = self.commitish(start).is_ok()
                    || (*inner == Op::CreateCheckout && is_stash_ref(start));
                let answers = if fallback && !valid_start {
                    let s = if bname.is_empty() {
                        defaults.first().cloned().unwrap_or_default()
                    } else {
                        bname.to_owned()
                    };
                    vec![start.to_owned(), s]
                } else {
                    vec![bname.to_owned(), start.to_owned()]
                };
                self.branch_step_inner(*inner, &answers, defaults, args)
            }
            Op::StartFirstAsk(inner) => {
                let first = at(0);
                let fallback =
                    super::options::string("magit-branch-read-upstream-first", Some("t"))
                        .as_deref()
                        == Some("fallback");
                let valid_start = self.commitish(first).is_ok()
                    || (*inner == Op::CreateCheckout && is_stash_ref(first));
                if valid_start {
                    let (def_name, sug) = self.suggestions_for(Some(first));
                    let prompt = match &def_name {
                        Some(d) => format!("Name for new branch (default {d}){sug}: "),
                        None => format!("Name for new branch{sug}: "),
                    };
                    return Ok(Next::Ask(
                        super::Question::Branch(Op::StartFirstName(inner, first.to_owned())),
                        vec![prompt],
                        vec![def_name.unwrap_or_default()],
                    ));
                }
                if fallback {
                    let new = self.new_branch(first)?;
                    let start_def = defaults
                        .first()
                        .filter(|s| !s.is_empty())
                        .cloned()
                        .unwrap_or_else(|| self.current_branch().unwrap_or_else(|_| "HEAD".into()));
                    let verb = if *inner == Op::Create {
                        "Create branch"
                    } else {
                        "Create and checkout branch"
                    };
                    return Ok(Next::Ask(
                        super::Question::Branch(Op::StartFirstStart(inner, new)),
                        vec![format!("{verb} starting at (default {start_def}): ")],
                        vec![start_def],
                    ));
                }
                Err(format!("Not a valid starting-point: {first}"))
            }
            Op::StartFirstName(inner, start) => {
                self.branch_step_inner(*inner, &[at(0).to_owned(), start], defaults, args)
            }
            Op::StartFirstStart(inner, new) => {
                self.branch_step_inner(*inner, &[new, at(0).to_owned()], defaults, args)
            }
            Op::ConfigureScope => {
                let branch = name(at(0))?.to_owned();
                if !self.local_branch(&branch) {
                    return Err(format!("{branch} is not a local branch"));
                }
                Ok(Next::ConfigureBranch(branch))
            }
            Op::EditPublished(_) => Err("handled by session".into()),
            Op::OrCheckout => {
                let choice = at(0);
                let choice = name(choice.strip_prefix("heads/").unwrap_or(choice))?;
                if self.commitish(choice).is_ok() {
                    let mut argv = vec!["checkout"];
                    argv.extend(&checkout_args);
                    argv.extend([choice, "--"]);
                    self.git(&argv)?;
                    return done(format!("Checked out {choice}"));
                }
                let new = self.new_branch(choice)?;
                let here = self.current_branch().unwrap_or_else(|_| "HEAD".into());
                Ok(Next::Ask(
                    super::Question::Branch(Op::OrCheckoutNew(new.clone())),
                    vec![format!(
                        "Create and checkout branch starting at (default {here}): "
                    )],
                    vec![here],
                ))
            }
            Op::OrCheckoutNew(new) => {
                let start = at(0);
                if is_stash_ref(start) {
                    self.git(&["stash", "branch", &new, start])?;
                    return done(format!("Created {new} from {start}"));
                }
                let start = self.commitish(start)?;
                self.create_checkout(&new, &start, &checkout_args)?;
                self.adjust_upstream(&new, &start);
                done(format!("Created and checked out {new}"))
            }
            Op::RemoteRef => {
                let remotes = self.remotes()?;
                let remote = if at(0).is_empty() && remotes.len() == 1 {
                    remotes[0].clone()
                } else {
                    let r = name(at(0))?.to_owned();
                    if !remotes.contains(&r) {
                        return Err(format!("No remote {r:?}"));
                    }
                    r
                };
                // Offer remote ref hints from `git ls-remote` (including PR/custom refs).
                let refs: Vec<String> = self
                    .read(&["ls-remote", "--", &remote])
                    .ok()
                    .map(|o| {
                        String::from_utf8_lossy(&o)
                            .lines()
                            .filter_map(|l| l.split_once('\t').map(|(_, r)| r.trim()))
                            .filter(|r| *r != "HEAD" && !r.ends_with("^{}"))
                            .take(6)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let def = refs.first().cloned().unwrap_or_default();
                let prompt = if refs.is_empty() {
                    format!("Fetch and checkout ref from {remote}: ")
                } else {
                    format!(
                        "Fetch and checkout ref from {remote} (default {def}; e.g. {}): ",
                        refs.join(" ")
                    )
                };
                Ok(Next::Ask(
                    super::Question::Branch(Op::RemoteRefFetch(remote)),
                    vec![prompt],
                    vec![def],
                ))
            }
            Op::RemoteRefFetch(remote) => {
                let remote = name(&remote)?.to_owned();
                let r = name(at(0))?;
                // The terminal fetches (credentials), then checks out FETCH_HEAD.
                Ok(Next::Invoke(super::repo::GitInvocation {
                    expected_head: None,
                    repo: self.clone(),
                    args: ["fetch", "--", &remote, r].map(Into::into).to_vec(),
                    input: None,
                    draft: None,
                    draft_stamp: None,
                    editor: false,
                    env: vec![],
                    after: Some(super::repo::After::Git(
                        ["checkout", "FETCH_HEAD"].map(Into::into).to_vec(),
                    )),
                }))
            }
            Op::UpdateDefault => {
                let remotes = self.remotes()?;
                let remote = self
                    .primary_remote(&remotes)
                    .ok_or("Cannot determine primary remote")?;
                let old = self.remote_default(&remote);
                self.read_network(&["fetch", "--prune", "--", &remote])?;
                self.read_network(&["remote", "set-head", "--auto", "--", &remote])?;
                let new = self
                    .remote_default(&remote)
                    .ok_or("Cannot determine new default branch")?;
                match old {
                    Some(old) if old == new => Ok(Next::Ask(
                        super::Question::Branch(Op::UpdateDefaultReplace(new.clone())),
                        vec![format!(
                            "Name of default branch is still `{old}', but the upstreams of some \
                             local branches might need updating.  Name of upstream branches to \
                             replace with `{new}': "
                        )],
                        vec![String::new()],
                    )),
                    Some(old) => Ok(Next::Ask(
                        super::Question::Branch(Op::UpdateDefaultConfirm(
                            remote.clone(),
                            old.clone(),
                            new.clone(),
                        )),
                        vec![format!(
                            "Default branch changed from `{old}' to `{new}' on {remote}.  Do the same locally? (y or n) "
                        )],
                        vec![String::new()],
                    )),
                    None => {
                        let def_old = if new != "master" && self.local_branch("master") {
                            "master".to_owned()
                        } else {
                            String::new()
                        };
                        let prompt = if def_old.is_empty() {
                            format!("Name of old default branch to be renamed to `{new}': ")
                        } else {
                            format!(
                                "Name of old default branch to be renamed to `{new}' (default {def_old}): "
                            )
                        };
                        Ok(Next::Ask(
                            super::Question::Branch(Op::UpdateDefaultOld(remote, new.clone())),
                            vec![prompt],
                            vec![def_old],
                        ))
                    }
                }
            }
            Op::UpdateDefaultReplace(new) => {
                let old = name(at(0))?;
                self.set_default_branch(&new, old)?;
                done(format!("Updated upstreams from {old} to {new}"))
            }
            Op::UpdateDefaultOld(remote, new) => {
                let old = name(at(0))?.to_owned();
                Ok(Next::Ask(
                    super::Question::Branch(Op::UpdateDefaultConfirm(
                        remote.clone(),
                        old.clone(),
                        new.clone(),
                    )),
                    vec![format!(
                        "Default branch changed from `{old}' to `{new}' on {remote}.  Do the same locally? (y or n) "
                    )],
                    vec![String::new()],
                ))
            }
            Op::UpdateDefaultConfirm(_, old, new) => {
                if !matches!(at(0), "y" | "yes") {
                    return Err("Abort".into());
                }
                self.set_default_branch(&new, &old)?;
                done(format!("Default branch is now {new}"))
            }
            Op::CheckoutLocal => {
                let choice = name(at(0))?;
                if self.local_branch(choice) {
                    let mut argv = vec!["checkout"];
                    argv.extend(&checkout_args);
                    argv.extend([choice, "--"]);
                    self.git(&argv)?;
                    return done(format!("Checked out {choice}"));
                }
                if self.remote_branch(choice)
                    && let Some((remote, branch)) = self.remote_split(choice)
                {
                    // If a local branch with the stripped name already exists, check it out
                    // instead of creating a local branch literally named `<remote>/<branch>`.
                    if self.local_branch(&branch) {
                        let mut argv = vec!["checkout"];
                        argv.extend(&checkout_args);
                        argv.extend([branch.as_str(), "--"]);
                        self.git(&argv)?;
                        return done(format!("Checked out {branch}"));
                    }
                    if blocked() {
                        return Err("Cannot checkout when there are uncommitted changes".into());
                    }
                    let (remote, branch) = (remote.as_str(), branch.as_str());
                    self.create_checkout(branch, choice, &checkout_args)?;
                    self.adjust_upstream(branch, choice);
                    // magit-branch-checkout: a remote branch of the same name is the push target.
                    if self.config("remote.pushDefault").as_deref() != Some(remote) {
                        self.git(&[
                            "config",
                            "--",
                            &format!("branch.{branch}.pushRemote"),
                            remote,
                        ])?;
                    }
                    return done(format!("Created and checked out {branch}"));
                }
                let new = self.new_branch(choice)?;
                let here = self.current_branch().unwrap_or_else(|_| "HEAD".into());
                Ok(Next::Ask(
                    super::Question::Branch(Op::CheckoutNew(new.clone())),
                    vec![format!("Create {new} starting at (default {here}): ")],
                    vec![here],
                ))
            }
            Op::CheckoutNew(new) => {
                let start = self.commitish(at(0))?;
                if blocked() {
                    return Err("Cannot checkout when there are uncommitted changes".into());
                }
                self.create_checkout(&new, &start, &checkout_args)?;
                self.adjust_upstream(&new, &start);
                if self.remote_branch(&start)
                    && let Some((remote, short)) = self.remote_split(&start)
                    && short == new
                    && self.config("remote.pushDefault").as_deref() != Some(remote.as_str())
                {
                    self.git(&["config", "--", &format!("branch.{new}.pushRemote"), &remote])?;
                }
                done(format!("Created and checked out {new}"))
            }
            Op::Create | Op::CreateCheckout => {
                let new = self.new_branch(at(0))?;
                let start = at(1);
                // magit-branch-and-checkout: a stash start point uses git stash branch.
                if op == Op::CreateCheckout && is_stash_ref(start) {
                    self.git(&["stash", "branch", &new, start])?;
                    return done(format!("Created {new} from {start}"));
                }
                let start = self.commitish(start)?;
                if op == Op::Create {
                    self.git(&["branch", "--", &new, &start])?;
                    self.adjust_upstream(&new, &start);
                    done(format!("Created {new}"))
                } else {
                    self.create_checkout(&new, &start, &checkout_args)?;
                    self.adjust_upstream(&new, &start);
                    done(format!("Created and checked out {new}"))
                }
            }
            Op::Spinoff => {
                let new = self.new_branch(at(0))?;
                self.spinoff(&new, true, None).and_then(done)
            }
            Op::Spinout => {
                let new = self.new_branch(at(0))?;
                self.spinoff(&new, false, None).and_then(done)
            }
            Op::SpinoffFrom(from) => {
                let new = self.new_branch(at(0))?;
                self.spinoff(&new, true, Some(&from)).and_then(done)
            }
            Op::SpinoutFrom(from) => {
                let new = self.new_branch(at(0))?;
                self.spinoff(&new, false, Some(&from)).and_then(done)
            }
            Op::Rename => {
                // Single-step compat path (unit tests): both answers provided together.
                let old = at(0);
                let old = name(old.strip_prefix("heads/").unwrap_or(old))?.to_owned();
                let new = name(at(1))?;
                self.do_rename(&old, new, false)
            }
            Op::RenameAsk { force } => {
                let old = at(0);
                let old = name(old.strip_prefix("heads/").unwrap_or(old))?.to_owned();
                if !self.local_branch(&old) {
                    return Err(format!("{old} is not a local branch"));
                }
                Ok(Next::Ask(
                    super::Question::Branch(Op::RenameTo {
                        old: old.clone(),
                        force,
                    }),
                    vec![format!("Rename branch '{old}' to: ")],
                    vec![String::new()],
                ))
            }
            Op::RenameTo { old, force } => {
                let new = name(at(0))?;
                self.do_rename(&old, new, force)
            }
            Op::RenameRemote(remote, old, new) => {
                if !matches!(at(0), "y" | "yes") {
                    return done(format!("Renamed {old} to {new}"));
                }
                let remote = name(&remote)?.to_owned();
                Ok(Next::Git(vec![
                    "push".into(),
                    "-v".into(),
                    "--".into(),
                    remote.clone(),
                    format!("refs/remotes/{remote}/{old}:refs/heads/{new}"),
                    format!(":refs/heads/{old}"),
                ]))
            }
            Op::Reset | Op::ResetSetUpstream => {
                let set_upstream = op == Op::ResetSetUpstream;
                let branch = name(at(0))?.to_owned();
                if !self.local_branch(&branch) {
                    return Err(format!("{branch} is not a local branch"));
                }
                let upstream = self.upstream_of(&branch).unwrap_or_default();
                let prompt = if upstream.is_empty() {
                    format!("Reset {branch} to: ")
                } else {
                    format!("Reset {branch} to (default {upstream}): ")
                };
                let next_op = if set_upstream {
                    Op::ResetToUpstream(branch)
                } else {
                    Op::ResetTo(branch)
                };
                Ok(Next::Ask(
                    super::Question::Branch(next_op),
                    vec![prompt],
                    vec![upstream],
                ))
            }
            Op::ResetTo(branch) => self.branch_reset_step(branch, at(0), false),
            Op::ResetToUpstream(branch) => self.branch_reset_step(branch, at(0), true),
            Op::ResetConfirmed(branch, to) => {
                if at(0) != "yes" {
                    return Err("Abort".into());
                }
                self.reset_branch(&branch, &to, false).and_then(done)
            }
            Op::ResetConfirmedUpstream(branch, to) => {
                if at(0) != "yes" {
                    return Err("Abort".into());
                }
                self.reset_branch(&branch, &to, true).and_then(done)
            }
            Op::Delete | Op::DeleteForce => {
                let force = op == Op::DeleteForce;
                let raw = name(at(0))?;
                let (force_local, force_remote, branch) =
                    if let Some(b) = raw.strip_prefix("heads/") {
                        (true, false, name(b)?.to_owned())
                    } else if let Some(b) = raw.strip_prefix("remotes/") {
                        (false, true, name(b)?.to_owned())
                    } else {
                        (false, false, raw.to_owned())
                    };
                let has_local = !force_remote && self.local_branch(&branch);
                let has_remote = !force_local && self.remote_branch(&branch);
                if !force_local && !force_remote && has_local && has_remote {
                    return Err(format!(
                        "Ambiguous branch {branch:?}; prefix with heads/ or remotes/"
                    ));
                }
                if !has_local {
                    if has_remote && let Some((remote, _)) = self.remote_split(&branch) {
                        if !force && !self.merged_ref(&format!("refs/remotes/{branch}"), None, None)
                        {
                            return Ok(Next::Ask(
                                super::Question::Branch(Op::DeleteRemoteUnmerged(branch.clone())),
                                vec![format!("Delete unmerged branch {branch}? (y or n) ")],
                                vec![String::new()],
                            ));
                        }
                        let next_op = if force {
                            Op::DeleteRemoteForce(branch.clone())
                        } else {
                            Op::DeleteRemote(branch.clone())
                        };
                        return Ok(Next::Ask(
                            super::Question::Branch(next_op),
                            vec![format!(
                                "Deleting local refs/remotes/{branch}.  Also delete on {remote}? (y or n) "
                            )],
                            vec![String::new()],
                        ));
                    }
                    return Err(format!("No branch named {branch}"));
                }
                if self.current_branch().ok().as_deref() == Some(branch.as_str()) {
                    let target = self.delete_target(&branch);
                    let choices = match &target {
                        Some(t) => {
                            format!("[d]etach HEAD & delete, [c]heckout {t} & delete, [a]bort ")
                        }
                        None => "[d]etach HEAD & delete, [a]bort ".into(),
                    };
                    let next_op = if force {
                        Op::DeleteCurrentForce(branch.clone())
                    } else {
                        Op::DeleteCurrent(branch.clone())
                    };
                    return Ok(Next::Ask(
                        super::Question::Branch(next_op),
                        vec![format!("Branch {branch} is checked out.  {choices}")],
                        vec![target.unwrap_or_default()],
                    ));
                }
                if !force && !self.merged(&branch, None) {
                    return Ok(Next::Ask(
                        super::Question::Branch(Op::DeleteUnmerged(branch.clone())),
                        vec![format!("Delete unmerged branch {branch}? (y or n) ")],
                        vec![String::new()],
                    ));
                }
                self.finish_local_delete(&branch, force)
            }
            Op::DeleteRemoteUnmerged(branch) => {
                if !matches!(at(0), "y" | "yes") {
                    return Err("Abort".into());
                }
                let (remote, _) = self.remote_split(&branch).ok_or("not a remote branch")?;
                // After confirming unmerged deletion, pass --no-verify like upstream force=t.
                Ok(Next::Ask(
                    super::Question::Branch(Op::DeleteRemoteForce(branch.clone())),
                    vec![format!(
                        "Deleting local refs/remotes/{branch}.  Also delete on {remote}? (y or n) "
                    )],
                    vec![String::new()],
                ))
            }
            Op::DeleteRemote(branch) => self.delete_remote_step(&branch, at(0), false),
            Op::DeleteRemoteForce(branch) => self.delete_remote_step(&branch, at(0), true),
            // Upstream confirms an unmerged branch before leaving it (unless force).
            Op::DeleteCurrent(branch) => {
                let target = match at(0) {
                    "d" => None,
                    "c" if defaults.first().is_some_and(|t| !t.is_empty()) => {
                        defaults.first().cloned()
                    }
                    _ => return Err("Abort".into()),
                };
                if !self.merged(&branch, Some(target.as_deref().unwrap_or(""))) {
                    return Ok(Next::Ask(
                        super::Question::Branch(Op::DeleteCurrentUnmerged(branch.clone(), target)),
                        vec![format!("Delete unmerged branch {branch}? (y or n) ")],
                        vec![String::new()],
                    ));
                }
                self.leave_and_delete(&branch, target.as_deref())
            }
            Op::DeleteCurrentForce(branch) => {
                let target = match at(0) {
                    "d" => None,
                    "c" if defaults.first().is_some_and(|t| !t.is_empty()) => {
                        defaults.first().cloned()
                    }
                    _ => return Err("Abort".into()),
                };
                self.leave_and_delete(&branch, target.as_deref())
            }
            Op::DeleteCurrentUnmerged(branch, target) => {
                if !matches!(at(0), "y" | "yes") {
                    return Err("Abort".into());
                }
                self.leave_and_delete(&branch, target.as_deref())
            }
            Op::DeleteUnmerged(branch) => {
                if !matches!(at(0), "y" | "yes") {
                    return Err("Abort".into());
                }
                self.finish_local_delete(&branch, true)
            }
            Op::DeletePrRemote(remote, refspec) => {
                let remote = name(&remote)?.to_owned();
                if matches!(at(0), "y" | "yes") {
                    self.git(&["remote", "rm", "--", &remote])?;
                    done(format!("Deleted remote {remote}"))
                } else {
                    let variable = format!("remote.{remote}.fetch");
                    let pattern = format!("^{}$", regex::escape(&refspec));
                    let _ = self.git(&["config", "--unset-all", "--", &variable, &pattern]);
                    done(format!("Removed fetch refspec from {remote}"))
                }
            }
            Op::DeleteMany(branches, force) => self.delete_many_step(branches, force, None),
            Op::DeleteManyConfirm(branches, force, kind) => {
                let yes = matches!(at(0), "y" | "yes");
                if kind == DeleteManyKind::Remote {
                    if yes {
                        self.delete_many_step(branches, force, Some(DeleteManyKind::Remote))
                    } else {
                        // Upstream 'noabort: answering no deletes local tracking refs instead.
                        self.delete_many_remote_local_only(&branches)
                    }
                } else {
                    if !yes {
                        return Err("Abort".into());
                    }
                    self.delete_many_step(branches, force, Some(kind))
                }
            }
        }
    }
    fn do_rename(&self, old: &str, new: &str, force: bool) -> Result<Next, String> {
        if old == new {
            return Err("Old and new branch names are the same".into());
        }
        self.git(&["check-ref-format", "--branch", new])
            .map_err(|_| format!("{new:?} is not a valid branch name"))?;
        if !force && self.local_branch(new) {
            return Err(format!("Branch `{new}' already exists"));
        }
        let push = self.config(&format!("branch.{old}.pushRemote"));
        let remote = push.clone().or_else(|| self.config("remote.pushDefault"));
        let flag = if force { "-M" } else { "-m" };
        self.git(&["branch", flag, "--", old, new])?;
        if let Some(remote) = push {
            // Git moves branch.<old>.* to branch.<new>.*; keep the push target.
            self.git(&["config", "--", &format!("branch.{new}.pushRemote"), &remote])?;
        }
        // magit-branch-rename-push-target t: offer to rename it remotely.
        let rename_remote = matches!(
            super::options::value("magit-branch-rename-push-target"),
            None | Some(toml::Value::Boolean(true))
        );
        if rename_remote
            && let Some(remote) = remote
            && self.ok(&[
                "show-ref",
                "--verify",
                "-q",
                &format!("refs/remotes/{remote}/{old}"),
            ])
            && !self.ok(&[
                "show-ref",
                "--verify",
                "-q",
                &format!("refs/remotes/{remote}/{new}"),
            ])
        {
            return Ok(Next::Ask(
                super::Question::Branch(Op::RenameRemote(
                    remote.clone(),
                    old.to_owned(),
                    new.to_owned(),
                )),
                vec![format!(
                    "Also rename \"{old}\" to \"{new}\" on \"{remote}\"? (y or n) "
                )],
                vec![String::new()],
            ));
        }
        Ok(Next::Done(Ok(format!("Renamed {old} to {new}"))))
    }
    fn branch_reset_step(
        &self,
        branch: String,
        to_raw: &str,
        set_upstream: bool,
    ) -> Result<Next, String> {
        let to = self.commitish(to_raw)?;
        if self.current_branch().ok().as_deref() == Some(branch.as_str()) && self.modified() {
            let confirm_op = if set_upstream {
                Op::ResetConfirmedUpstream(branch, to)
            } else {
                Op::ResetConfirmed(branch, to)
            };
            return Ok(Next::Ask(
                super::Question::Branch(confirm_op),
                vec!["Uncommitted changes will be lost.  Proceed? (yes or no) ".into()],
                vec![String::new()],
            ));
        }
        self.reset_branch(&branch, &to, set_upstream)
            .map(|m| Next::Done(Ok(m)))
    }
    fn finish_local_delete(&self, branch: &str, force: bool) -> Result<Next, String> {
        let pr_remote = self.check_pr_remote(branch);
        self.unset_push_remote(branch);
        let flag = if force { "-D" } else { "-d" };
        self.git(&["branch", flag, "--", branch])?;
        if let Some((remote, refspec)) = pr_remote {
            return Ok(Next::Ask(
                super::Question::Branch(Op::DeletePrRemote(remote.clone(), refspec)),
                vec![format!(
                    "Also delete remote {remote} (no pull-request branch remains)? (y or n) "
                )],
                vec![String::new()],
            ));
        }
        Ok(Next::Done(Ok(format!("Deleted {branch}"))))
    }
    fn delete_remote_step(&self, branch: &str, ans: &str, force: bool) -> Result<Next, String> {
        let (remote, short) = self.remote_split(branch).ok_or("not a remote branch")?;
        let remote = name(&remote)?.to_owned();
        let full_local = format!("refs/remotes/{branch}");
        if matches!(ans, "y" | "yes") {
            let remote_ref = self.tracked_remote_ref(&remote, &short);
            let mut argv: Vec<String> = vec!["push".into(), "--delete".into()];
            if force {
                argv.push("--no-verify".into());
            }
            argv.push("--".into());
            argv.push(remote.clone());
            argv.push(remote_ref.clone());
            return Ok(Next::Invoke(super::repo::GitInvocation {
                expected_head: None,
                repo: self.clone(),
                args: argv.into_iter().map(Into::into).collect(),
                input: None,
                draft: None,
                draft_stamp: None,
                editor: false,
                env: vec![],
                after: Some(super::repo::After::DeleteRemoteFallback(
                    remote,
                    vec![(full_local, remote_ref)],
                )),
            }));
        }
        let was = self.short_oid(&full_local);
        self.git(&["update-ref", "-d", &full_local])?;
        Ok(Next::Done(Ok(match was {
            Some(oid) => format!("Deleted {full_local} (was {oid})"),
            None => format!("Deleted {full_local}"),
        })))
    }
    fn delete_many_remote_local_only(&self, branches: &[String]) -> Result<Next, String> {
        let mut count = 0usize;
        for b in branches {
            let full = if b.starts_with("refs/remotes/") {
                b.clone()
            } else {
                format!("refs/remotes/{b}")
            };
            if self.ok(&["show-ref", "--verify", "-q", &full]) {
                self.git(&["update-ref", "-d", &full])?;
                count += 1;
            }
        }
        if count == 0 {
            return Err("No matching remote-tracking branches to delete".into());
        }
        Ok(Next::Done(Ok(format!(
            "Deleted {count} local remote-tracking refs"
        ))))
    }
    fn delete_many_step(
        &self,
        branches: Vec<String>,
        force: bool,
        confirmed: Option<DeleteManyKind>,
    ) -> Result<Next, String> {
        if branches.is_empty() {
            return Err("No branches selected".into());
        }
        let mut locals = vec![];
        let mut remotes = vec![];
        for b in &branches {
            if let Some(l) = b.strip_prefix("refs/heads/") {
                if self.local_branch(l) {
                    locals.push(l.to_owned());
                }
            } else if let Some(r) = b.strip_prefix("refs/remotes/") {
                if self.remote_branch(r) {
                    remotes.push(r.to_owned());
                }
            } else if self.local_branch(b) {
                locals.push(b.clone());
            } else if self.remote_branch(b) {
                remotes.push(b.clone());
            }
        }
        if locals.is_empty() && remotes.is_empty() {
            return Err("No matching branches to delete".into());
        }
        if !locals.is_empty() && !remotes.is_empty() {
            return Err("Cannot delete local and remote branches together".into());
        }
        if !remotes.is_empty() {
            let mut remote_name: Option<String> = None;
            let mut specs = vec![];
            let mut pairs = vec![];
            for r in &remotes {
                let Some((rem, short)) = self.remote_split(r) else {
                    return Err(format!("Not a remote branch: {r}"));
                };
                let rem = name(&rem)?.to_owned();
                if let Some(ref prev) = remote_name {
                    if prev != &rem {
                        return Err("Cannot delete branches from multiple remotes together".into());
                    }
                } else {
                    remote_name = Some(rem.clone());
                }
                let remote_ref = self.tracked_remote_ref(&rem, &short);
                specs.push(remote_ref.clone());
                pairs.push((format!("refs/remotes/{r}"), remote_ref));
            }
            let rem = remote_name.unwrap();
            let effective_force = force || confirmed == Some(DeleteManyKind::RemoteUnmerged);
            if !effective_force && confirmed != Some(DeleteManyKind::Remote) {
                let unmerged: Vec<&str> = remotes
                    .iter()
                    .filter(|r| !self.merged_ref(&format!("refs/remotes/{r}"), None, None))
                    .map(String::as_str)
                    .collect();
                if !unmerged.is_empty() {
                    return Ok(Next::Ask(
                        super::Question::Branch(Op::DeleteManyConfirm(
                            branches,
                            true,
                            DeleteManyKind::RemoteUnmerged,
                        )),
                        vec![format!(
                            "Delete {} unmerged branches ({})? (y or n) ",
                            unmerged.len(),
                            unmerged.join(", ")
                        )],
                        vec![String::new()],
                    ));
                }
            }
            if confirmed != Some(DeleteManyKind::Remote) {
                return Ok(Next::Ask(
                    super::Question::Branch(Op::DeleteManyConfirm(
                        branches,
                        effective_force,
                        DeleteManyKind::Remote,
                    )),
                    vec![format!(
                        "Deleting {} local tracking refs.  Also delete on {rem}? (y or n) ",
                        remotes.len()
                    )],
                    vec![String::new()],
                ));
            }
            let mut argv: Vec<String> = vec!["push".into(), "--delete".into()];
            if effective_force {
                argv.push("--no-verify".into());
            }
            argv.push("--".into());
            argv.push(rem.clone());
            argv.extend(specs);
            return Ok(Next::Invoke(super::repo::GitInvocation {
                expected_head: None,
                repo: self.clone(),
                args: argv.into_iter().map(Into::into).collect(),
                input: None,
                draft: None,
                draft_stamp: None,
                editor: false,
                env: vec![],
                after: Some(super::repo::After::DeleteRemoteFallback(rem, pairs)),
            }));
        }
        // Upstream magit-branch.el:725 excludes the current branch from multi-branch delete.
        let current = self.current_branch().ok();
        locals.retain(|b| Some(b.as_str()) != current.as_deref());
        if locals.is_empty() {
            return Err("Cannot delete the current branch in a multi-branch selection".into());
        }
        if confirmed.is_none() {
            let unmerged: Vec<&str> = locals
                .iter()
                .filter(|b| !self.merged(b, None))
                .map(String::as_str)
                .collect();
            if !force && !unmerged.is_empty() {
                return Ok(Next::Ask(
                    super::Question::Branch(Op::DeleteManyConfirm(
                        branches,
                        true,
                        DeleteManyKind::LocalUnmerged,
                    )),
                    vec![format!(
                        "Delete {} unmerged branches ({})? (y or n) ",
                        unmerged.len(),
                        unmerged.join(", ")
                    )],
                    vec![String::new()],
                ));
            }
            if locals.len() > 1 {
                return Ok(Next::Ask(
                    super::Question::Branch(Op::DeleteManyConfirm(
                        branches,
                        force,
                        DeleteManyKind::Local,
                    )),
                    vec![format!("Delete {} branches? (y or n) ", locals.len())],
                    vec![String::new()],
                ));
            }
        }
        let flag = if force || confirmed == Some(DeleteManyKind::LocalUnmerged) {
            "-D"
        } else {
            "-d"
        };
        let mut pr_prompt: Option<(String, String)> = None;
        for b in &locals {
            if pr_prompt.is_none() {
                pr_prompt = self.check_pr_remote(b);
            } else {
                let _ = self.check_pr_remote(b);
            }
            self.unset_push_remote(b);
            self.git(&["branch", flag, "--", b])?;
        }
        if let Some((remote, refspec)) = pr_prompt {
            return Ok(Next::Ask(
                super::Question::Branch(Op::DeletePrRemote(remote.clone(), refspec)),
                vec![format!(
                    "Also delete remote {remote} (no pull-request branch remains)? (y or n) "
                )],
                vec![String::new()],
            ));
        }
        Ok(Next::Done(Ok(format!("Deleted {} branches", locals.len()))))
    }
    /// magit--get-default-branch: the branch refs/remotes/<remote>/HEAD names.
    fn remote_default(&self, remote: &str) -> Option<String> {
        let out = self
            .read(&[
                "symbolic-ref",
                "--short",
                &format!("refs/remotes/{remote}/HEAD"),
            ])
            .ok()?;
        let full = String::from_utf8_lossy(&out).trim().to_owned();
        full.strip_prefix(&format!("{remote}/")).map(str::to_owned)
    }
    /// magit--set-default-branch: rename OLD locally (unless NEW exists) and
    /// point upstreams naming OLD (locally or on the primary remote) at NEW.
    fn set_default_branch(&self, new: &str, old: &str) -> Result<(), String> {
        let remotes = self.remotes()?;
        let remote = self
            .primary_remote(&remotes)
            .ok_or("Cannot determine primary remote")?;
        let out = self.read(&[
            "for-each-ref",
            "refs/heads",
            "--format=%(refname:short)\t%(upstream:short)",
        ])?;
        let mut branches: Vec<(String, String)> = String::from_utf8_lossy(&out)
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .map(|(b, u)| (b.to_owned(), u.to_owned()))
            .collect();
        if branches.iter().any(|(b, _)| b == old) && !branches.iter().any(|(b, _)| b == new) {
            self.git(&["branch", "-m", "--", old, new])?;
            for (b, _) in &mut branches {
                if b == old {
                    *b = new.to_owned();
                }
            }
        }
        let target = if self.local_branch(new) {
            new.to_owned()
        } else {
            format!("{remote}/{new}")
        };
        let remote_old = format!("{remote}/{old}");
        for (branch, upstream) in &branches {
            if upstream == old {
                self.git(&["branch", "--set-upstream-to", &target, "--", branch])?;
            } else if *upstream == remote_old {
                self.git(&[
                    "branch",
                    "--set-upstream-to",
                    &format!("{remote}/{new}"),
                    "--",
                    branch,
                ])?;
            }
        }
        Ok(())
    }
    fn create_checkout(&self, new: &str, start: &str, args: &[&str]) -> Result<(), String> {
        let mut argv = vec!["checkout"];
        argv.extend(args);
        argv.extend(["-b", new, start, "--"]);
        self.git(&argv)
    }
    fn unset_push_remote(&self, branch: &str) {
        let _ = self.git(&[
            "config",
            "--unset",
            "--",
            &format!("branch.{branch}.pushRemote"),
        ]);
    }
    fn leave_and_delete(&self, branch: &str, target: Option<&str>) -> Result<Next, String> {
        match target {
            Some(t) => self.git(&["checkout", t, "--"])?,
            None => self.git(&["checkout", "--detach"])?,
        }
        self.finish_local_delete(branch, true)
    }
    fn reset_branch(&self, branch: &str, to: &str, set_upstream: bool) -> Result<String, String> {
        if self.current_branch().ok().as_deref() == Some(branch) {
            self.untracked_clobbered(to)?;
            self.git(&["reset", "--hard", to, "--"])?;
        } else {
            self.git(&[
                "update-ref",
                "-m",
                &format!("reset: moving to {to}"),
                &format!("refs/heads/{branch}"),
                to,
            ])?;
        }
        if set_upstream && self.branch_exists(to) {
            let _ = self.git(&["branch", &format!("--set-upstream-to={to}"), "--", branch]);
            self.adjust_upstream(branch, to);
        }
        Ok(format!("Reset {branch} to {}", label(Path::new(to))))
    }
    /// magit--branch-spinoff: create `new` from current branch, optionally resetting
    /// the current branch back to `from^` (Visual region) or merge-base with upstream.
    fn spinoff(
        &self,
        new: &str,
        want_checkout: bool,
        from: Option<&str>,
    ) -> Result<String, String> {
        let dirty_forced = !want_checkout && self.modified();
        let checkout = want_checkout || dirty_forced;
        let Ok(current) = self.current_branch() else {
            if checkout {
                self.git(&["checkout", "-b", new])?;
            } else {
                self.git(&["branch", "--", new])?;
            }
            return Ok(format!("Created {new}"));
        };
        let tracked = self.upstream_of(&current);
        let reset_target: Option<String> = if let Some(from_rev) = from {
            let from_oid = self
                .read(&[
                    "rev-parse",
                    "--verify",
                    "-q",
                    "--end-of-options",
                    &format!("{from_rev}^{{commit}}"),
                ])
                .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                .map_err(|_| format!("Invalid FROM commit: {from_rev}"))?;
            if !self.ok(&[
                "merge-base",
                "--is-ancestor",
                &from_oid,
                &format!("refs/heads/{current}"),
            ]) {
                return Err(format!("{from_rev} is not an ancestor of {current}"));
            }
            // Upstream magit-branch.el:575-578: refuse to spin off commits already in upstream.
            if let Some(ref t) = tracked
                && self.ok(&["merge-base", "--is-ancestor", &from_oid, t])
            {
                return Err(format!(
                    "Cannot spin off {new}.  {from_rev} is ancestor of upstream {t}"
                ));
            }
            // Upstream magit-branch.el:585: only reset current branch when it has an upstream.
            if tracked.is_some() {
                self.read(&[
                    "rev-parse",
                    "--verify",
                    "-q",
                    "--end-of-options",
                    &format!("{from_oid}^"),
                ])
                .ok()
                .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                .filter(|s| !s.is_empty())
            } else {
                None
            }
        } else if let Some(t) = &tracked {
            // Unrelated history (merge-base fails) skips reset cleanly like upstream `when-let`.
            self.read(&["merge-base", &format!("refs/heads/{current}"), t])
                .ok()
                .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                .filter(|s| !s.is_empty())
        } else {
            None
        };
        // Refuse before changing anything if the hard reset would clobber files.
        if !checkout && let Some(base) = &reset_target {
            self.untracked_clobbered(base)?;
        }
        let indirect = self.indirect_upstream(&current);
        if checkout {
            self.git(&["checkout", "-b", new, &current, "--"])?;
        } else {
            self.git(&["branch", "--", new, &current])?;
        }
        // Upstream magit-branch.el:583-584: unconditionally set indirect upstream when matched.
        if let Some(u) = indirect {
            let _ = self.git(&["branch", &format!("--set-upstream-to={u}"), "--", new]);
        }
        if let Some(base) = reset_target {
            let tip = self
                .read(&["rev-parse", &format!("refs/heads/{current}")])
                .map(|o| String::from_utf8_lossy(&o).trim().to_owned())?;
            if base != tip {
                if checkout {
                    self.git(&[
                        "update-ref",
                        "-m",
                        &format!("reset: moving to {base}"),
                        &format!("refs/heads/{current}"),
                        &base,
                    ])?;
                } else {
                    self.git(&["reset", "--hard", &base, "--"])?;
                }
            }
        }
        let verb = if want_checkout {
            "Spun off"
        } else {
            "Spun out"
        };
        if dirty_forced {
            Ok(format!(
                "Staying on HEAD due to uncommitted changes; {verb} {new} from {current}"
            ))
        } else {
            Ok(format!("{verb} {new} from {current}"))
        }
    }
}

/// magit-branch-read-upstream-first (t by default).
pub fn upstream_first() -> bool {
    !matches!(
        super::options::value("magit-branch-read-upstream-first"),
        Some(toml::Value::Boolean(false))
    )
}
