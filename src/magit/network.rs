//! magit-push.el, magit-fetch.el and magit-pull.el suffixes.
use super::repo::{GitInvocation, Repo};
use std::ffi::OsString;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    PushRemote,
    PushUpstream,
    PushElsewhere,
    PushOther,
    PushRefspecs,
    PushMatching,
    PushTag,
    PushTags,
    FetchRemote,
    FetchUpstream,
    FetchElsewhere,
    FetchAll,
    FetchBranch,
    FetchRefspec,
    FetchModules,
    PullRemote,
    PullUpstream,
    PullElsewhere,
    /// magit-pull-into-upstream: fast-forward the local upstream from its own.
    PullIntoUpstream,
    /// magit-push-to-remote: git push -v [ARGS] REMOTE, no refspec.
    PushToRemote,
    /// magit-push-notes-ref: push a notes ref using `'p'` menu arguments.
    PushNotesRef,
    /// magit-push-implicitly: `git push -v [ARGS]` using `'p'` menu arguments.
    PushImplicitly,
}

/// Contextual defaults and prefix argument for network prompts/commands.
#[derive(Clone, Debug, Default)]
pub struct NetCtx {
    pub at_point: Option<String>,
    pub branch_at: Option<String>,
    pub tag_at: Option<String>,
    pub remote_at: Option<String>,
    pub prefix: u8,
}

impl Op {
    /// The prefix whose arguments this suffix reads.
    pub fn menu(self) -> char {
        use Op::*;
        match self {
            PushRemote | PushUpstream | PushElsewhere | PushOther | PushRefspecs | PushMatching
            | PushTag | PushTags | PushToRemote | PushNotesRef | PushImplicitly => 'p',
            PullRemote | PullUpstream | PullElsewhere | PullIntoUpstream => 'P',
            // magit-fetch-modules has its own transient.
            FetchModules => 'Z',
            _ => 'f',
        }
    }
}

pub(crate) fn checked(value: &str) -> Result<&str, String> {
    if value.is_empty() || value.starts_with('-') || value.chars().any(char::is_control) {
        return Err(format!("invalid value {value:?}"));
    }
    Ok(value)
}

fn is_url_remote(r: &str) -> bool {
    !r.is_empty()
        && !r.starts_with('-')
        && !r.chars().any(char::is_control)
        && (r.contains("://")
            || r.contains(':')
            || r.starts_with('/')
            || r.starts_with("./")
            || r.starts_with("../"))
}

pub type NetMenuState = (
    std::collections::HashMap<(char, &'static str), String>,
    std::collections::HashSet<(char, &'static str)>,
);

impl Repo {
    pub(super) fn config(&self, key: &str) -> Option<String> {
        let out = self.read(&["config", "--get", key]).ok()?;
        Some(String::from_utf8_lossy(&out).trim_end().to_owned()).filter(|s| !s.is_empty())
    }
    /// Configured remotes. Names that look like options (possible via
    /// `git remote add -- -x`) are never offered, so no caller can pass one.
    pub fn remotes(&self) -> Result<Vec<String>, String> {
        Ok(String::from_utf8_lossy(&self.read(&["remote"])?)
            .lines()
            .filter(|r| !r.starts_with('-'))
            .map(str::to_owned)
            .collect())
    }
    pub fn current_branch(&self) -> Result<String, String> {
        self.read(&["symbolic-ref", "--short", "-q", "HEAD"])
            .ok()
            .map(|b| String::from_utf8_lossy(&b).trim().to_owned())
            .filter(|b| !b.is_empty())
            .ok_or_else(|| "No branch is checked out".into())
    }
    /// magit-get-push-remote: branch.<b>.pushRemote, else remote.pushDefault,
    /// only when it names an existing remote.
    pub(super) fn push_remote(&self, branch: &str) -> Result<Option<String>, String> {
        let remotes = self.remotes()?;
        Ok(self
            .config(&format!("branch.{branch}.pushRemote"))
            .or_else(|| self.config("remote.pushDefault"))
            .filter(|r| remotes.contains(r)))
    }
    /// The configured upstream (remote, merge ref) if the remote is usable.
    fn upstream_for(
        &self,
        branch: &str,
        allow_url: bool,
        verify_ref: bool,
    ) -> Result<Option<(String, String)>, String> {
        let remotes = self.remotes()?;
        let Some((r, m)) = self
            .config(&format!("branch.{branch}.remote"))
            .zip(self.config(&format!("branch.{branch}.merge")))
        else {
            return Ok(None);
        };
        let usable = r == "." || remotes.contains(&r) || (allow_url && is_url_remote(&r));
        if !usable || !m.starts_with("refs/") {
            return Ok(None);
        }
        if verify_ref
            && (r == "." || remotes.contains(&r))
            && self
                .read(&[
                    "rev-parse",
                    "--verify",
                    "-q",
                    &format!("{branch}@{{upstream}}"),
                ])
                .is_err()
        {
            return Ok(None);
        }
        Ok(Some((r, m)))
    }
    /// magit-get-current-remote: upstream remote (optionally accepting unnamed URLs),
    /// the only remote, or primary remote.
    pub fn current_remote(&self) -> Result<Option<String>, String> {
        self.current_remote_with(false)
    }
    pub(super) fn current_remote_with(&self, allow_url: bool) -> Result<Option<String>, String> {
        let remotes = self.remotes()?;
        let upstream = match self.current_branch() {
            Ok(b) => self.config(&format!("branch.{b}.remote")),
            Err(_) => None,
        };
        Ok(upstream
            .filter(|r| remotes.contains(r) || (allow_url && is_url_remote(r)))
            .or_else(|| {
                if remotes.len() == 1 {
                    remotes.first().cloned()
                } else {
                    self.primary_remote(&remotes)
                }
            }))
    }
    /// magit-primary-remote: magit.primaryRemote, then "upstream", then "origin".
    pub(super) fn primary_remote(&self, remotes: &[String]) -> Option<String> {
        self.config("magit.primaryRemote")
            .into_iter()
            .chain(["upstream".into(), "origin".into()])
            .find(|r| remotes.contains(r))
    }
    fn only_remote(&self) -> Result<Option<String>, String> {
        let remotes = self.remotes()?;
        Ok(if remotes.len() == 1 {
            remotes.first().cloned()
        } else {
            None
        })
    }
    fn known_remote(&self, value: &str) -> Result<String, String> {
        let value = checked(value)?;
        if !self.remotes()?.iter().any(|r| r == value) {
            return Err(format!("no remote named {value:?}"));
        }
        Ok(value.to_owned())
    }
    /// magit-split-branch-name: "." for local branches, else the remote prefix.
    fn split_branch(&self, name: &str) -> Result<(String, String), String> {
        let name = checked(name)?;
        if self
            .read(&["show-ref", "--verify", "-q", &format!("refs/heads/{name}")])
            .is_ok()
        {
            return Ok((".".into(), name.into()));
        }
        let mut remotes = self.remotes()?;
        remotes.sort_by_key(|r| std::cmp::Reverse(r.len()));
        remotes
            .into_iter()
            .find_map(|r| {
                let rest = name.strip_prefix(&r)?.strip_prefix('/')?;
                (!rest.is_empty()).then(|| (r.clone(), rest.to_owned()))
            })
            .ok_or_else(|| format!("Invalid branch name {name}"))
            // The remainder becomes its own argv entry, so it must not read as an option.
            .and_then(|(r, rest)| Ok((r, checked(&rest)?.to_owned())))
    }

    /// Split a remote branch name (`REMOTE/BRANCH`), rejecting bare local branch names.
    fn split_remote_branch(&self, name: &str) -> Result<(String, String), String> {
        let name = checked(name)?;
        let mut remotes = self.remotes()?;
        remotes.sort_by_key(|r| std::cmp::Reverse(r.len()));
        remotes
            .into_iter()
            .find_map(|r| {
                let rest = name.strip_prefix(&r)?.strip_prefix('/')?;
                (!rest.is_empty()).then(|| (r.clone(), rest.to_owned()))
            })
            .ok_or_else(|| format!("Invalid remote branch name {name}"))
            .and_then(|(r, rest)| Ok((r, checked(&rest)?.to_owned())))
    }
    /// magit-pull--upstreams: `(local_upstream, remote_upstream_of_local_upstream)`.
    pub(super) fn pull_upstreams(&self) -> Option<(String, String)> {
        let cur = self.current_branch().ok()?;
        let up1 = self.upstream_of(&cur).filter(|u| self.local_branch(u))?;
        let up2 = self.upstream_of(&up1)?;
        let (remote, _) = self.split_remote_branch(&up2).ok()?;
        (!remote.is_empty()).then_some((up1, up2))
    }
    /// Dynamic descriptions & contextually hidden entries for `'f'`, `'P'`, `'p'`, `'O'`.
    pub fn net_menu_state(&self, menu: char) -> NetMenuState {
        let mut desc = std::collections::HashMap::new();
        let mut hidden = std::collections::HashSet::new();
        let remotes = self.remotes().unwrap_or_default();
        let current = self.current_branch().ok();
        let prefer_def = super::options::flag("magit-prefer-push-default", false);
        let push_var = |b: Option<&str>| -> String {
            match b {
                Some(br) if !prefer_def => format!("branch.{br}.pushRemote"),
                _ => "remote.pushDefault".into(),
            }
        };
        let push_remote_desc = |b: Option<&str>, mode: u8| -> String {
            let raw = b
                .and_then(|br| self.config(&format!("branch.{br}.pushRemote")))
                .or_else(|| self.config("remote.pushDefault"));
            let var = push_var(b);
            match raw {
                Some(r) if remotes.contains(&r) => {
                    if mode > 0
                        && let Some(br) = b
                    {
                        let target = format!("{r}/{br}");
                        if self.remote_branch(&target) {
                            target
                        } else if mode == 1 {
                            // magit-pull--pushbranch-description
                            format!("{var}, replacing non-existent")
                        } else {
                            // magit-push-current-to-pushremote
                            format!("{target}, creating it")
                        }
                    } else {
                        r
                    }
                }
                Some(_) => format!("{var}, replacing invalid"),
                None => format!("{var}, setting that"),
            }
        };
        match menu {
            'f' => {
                desc.insert(('f', "p"), push_remote_desc(current.as_deref(), 0));
                match self.current_remote_with(true).ok().flatten() {
                    Some(r) => {
                        desc.insert(('f', "u"), r);
                    }
                    None => {
                        hidden.insert(('f', "u"));
                    }
                }
            }
            'P' => match current.as_deref() {
                Some(br) => {
                    desc.insert(('P', "_grp"), format!("Pull into {br} from"));
                    desc.insert(('P', "p"), push_remote_desc(Some(br), 1));
                    let raw_r = self.config(&format!("branch.{br}.remote"));
                    let raw_m = self.config(&format!("branch.{br}.merge"));
                    let up_desc = if let Some(u) = self.upstream_of(br) {
                        u
                    } else if let (Some(r), Some(m)) = (&raw_r, &raw_m)
                        && is_url_remote(r)
                        && !remotes.contains(r)
                        && m.starts_with("refs/")
                    {
                        format!("{m} of {r}")
                    } else if let (Some(r), Some(m)) = (&raw_r, &raw_m)
                        && (r == "." || remotes.contains(r))
                        && m.starts_with("refs/")
                    {
                        "@{upstream}, replacing non-existent".into()
                    } else if raw_r.is_some() || raw_m.is_some() {
                        "@{upstream}, replacing invalid".into()
                    } else {
                        "@{upstream}, setting it".into()
                    };
                    desc.insert(('P', "u"), up_desc);
                    if let Some((up1, up2)) = self.pull_upstreams() {
                        desc.insert(('P', "_U_grp"), format!("Pull into {up1} from"));
                        desc.insert(('P', "U"), up2);
                    } else {
                        hidden.insert(('P', "U"));
                    }
                }
                None => {
                    desc.insert(('P', "_grp"), "Pull from".into());
                    hidden.insert(('P', "p"));
                    hidden.insert(('P', "u"));
                    hidden.insert(('P', "r"));
                    hidden.insert(('P', "U"));
                }
            },
            'p' => match current.as_deref() {
                Some(br) => {
                    desc.insert(('p', "_grp"), format!("Push {br} to"));
                    desc.insert(('p', "p"), push_remote_desc(Some(br), 2));
                    let raw_r = self.config(&format!("branch.{br}.remote"));
                    let raw_m = self.config(&format!("branch.{br}.merge"));
                    let up_desc = if let Some(u) = self.upstream_of(br) {
                        u
                    } else if let (Some(r), Some(m)) = (&raw_r, &raw_m)
                        && is_url_remote(r)
                        && !remotes.contains(r)
                        && m.starts_with("refs/")
                    {
                        format!("{r} as {m}")
                    } else if let (Some(r), Some(m)) = (&raw_r, &raw_m)
                        && remotes.contains(r)
                        && m.starts_with("refs/")
                    {
                        let short = m.strip_prefix("refs/heads/").unwrap_or(m);
                        format!("{r} creating {short}")
                    } else if let (Some(r), Some(m)) = (&raw_r, &raw_m)
                        && r == "."
                        && m.starts_with("refs/")
                    {
                        "@{upstream}, creating it".into()
                    } else if raw_r.is_some() || raw_m.is_some() {
                        "@{upstream}, creating it and replacing invalid".into()
                    } else {
                        "@{upstream}, creating it".into()
                    };
                    desc.insert(('p', "u"), up_desc);
                }
                None => {
                    hidden.insert(('p', "p"));
                    hidden.insert(('p', "u"));
                    hidden.insert(('p', "e"));
                }
            },
            'O' if remotes.is_empty() => {
                hidden.insert(('O', "du"));
            }
            'b' | 'c' if remotes.is_empty() => {
                hidden.insert((menu, "B"));
            }
            _ => {}
        }
        (desc, hidden)
    }

    /// The questions a suffix still needs answered, given current configuration.
    pub fn network_prompts(&self, op: Op) -> Result<Vec<String>, String> {
        Ok(self.network_prompts_with(op, &NetCtx::default())?.0)
    }
    /// Prompts and contextual defaults for a network suffix.
    pub fn network_prompts_with(
        &self,
        op: Op,
        ctx: &NetCtx,
    ) -> Result<(Vec<String>, Vec<String>), String> {
        use Op::*;
        let with_opt_default = |label: &str, d: &str| -> String {
            if d.is_empty() {
                format!("{label}: ")
            } else {
                format!("{label} (default {d}): ")
            }
        };
        let default_remote = || -> String {
            ctx.remote_at
                .clone()
                .or_else(|| self.current_remote().ok().flatten())
                .unwrap_or_default()
        };
        let remote_unless_only = |label: &str| -> Result<(Vec<String>, Vec<String>), String> {
            if self.only_remote()?.is_some() {
                Ok((vec![], vec![]))
            } else {
                let d = default_remote();
                Ok((vec![with_opt_default(label, &d)], vec![d]))
            }
        };
        let default_remote_branch = |branch: Option<&str>| -> String {
            if let Some(b) = ctx.branch_at.as_deref()
                && self.remote_branch(b)
            {
                return b.to_owned();
            }
            if let Some(br) = branch
                && let Some(r) = self.current_remote().ok().flatten()
            {
                let cand = format!("{r}/{br}");
                if self.remote_branch(&cand) {
                    return cand;
                }
            }
            String::new()
        };
        match op {
            PushRemote | FetchRemote | PullRemote => {
                let branch = match op {
                    FetchRemote => self.current_branch().ok(),
                    _ => Some(self.current_branch()?),
                };
                let configured = match branch.as_deref() {
                    Some(b) => self.push_remote(b)?,
                    None => {
                        let remotes = self.remotes()?;
                        self.config("remote.pushDefault")
                            .filter(|r| remotes.contains(r))
                    }
                };
                if ctx.prefix == 0 && configured.is_some() {
                    return Ok((vec![], vec![]));
                }
                let verb = match op {
                    PushRemote => "push there",
                    FetchRemote => "fetch from there",
                    _ => "pull from there",
                };
                // magit-prefer-push-default: offer remote.pushDefault instead (or on detached HEAD).
                let var = if super::options::flag("magit-prefer-push-default", false)
                    || branch.is_none()
                {
                    "remote.pushDefault".to_owned()
                } else {
                    format!("branch.{}.pushRemote", branch.as_deref().unwrap())
                };
                let d = ctx.remote_at.clone().unwrap_or_default();
                Ok((
                    vec![with_opt_default(&format!("Set {var} and {verb}"), &d)],
                    vec![d],
                ))
            }
            PushUpstream | PullUpstream => {
                let branch = self.current_branch()?;
                let verify_ref = op == PullUpstream;
                if ctx.prefix == 0 && self.upstream_for(&branch, true, verify_ref)?.is_some() {
                    return Ok((vec![], vec![]));
                }
                let verb = if op == PushUpstream {
                    "push"
                } else {
                    "pull from"
                };
                let d = ctx
                    .branch_at
                    .as_deref()
                    .filter(|b| self.remote_branch(b))
                    .map(str::to_owned)
                    .unwrap_or_default();
                Ok((
                    vec![with_opt_default(
                        &format!("Set upstream of {branch} and {verb} there"),
                        &d,
                    )],
                    vec![d],
                ))
            }
            PushElsewhere => {
                let br = self.current_branch()?;
                let d = default_remote_branch(Some(&br));
                Ok((
                    vec![with_opt_default(&format!("Push {br} to"), &d)],
                    vec![d],
                ))
            }
            PushOther => {
                let d = ctx
                    .at_point
                    .clone()
                    .or_else(|| self.current_branch().ok())
                    .unwrap_or_default();
                Ok((vec![with_opt_default("Push", &d)], vec![d]))
            }
            PushRefspecs => {
                let d = default_remote();
                Ok((
                    vec![
                        with_opt_default("Push to remote", &d),
                        "Push refspec,s: ".into(),
                    ],
                    vec![d, String::new()],
                ))
            }
            PushMatching => remote_unless_only("Push matching branches to"),
            PushTag => {
                let tag_def = ctx.tag_at.clone().unwrap_or_default();
                let mut prompts = vec![with_opt_default("Push tag", &tag_def)];
                let mut defaults = vec![tag_def];
                let (rp, rd) = remote_unless_only("Push tag to remote")?;
                prompts.extend(rp);
                defaults.extend(rd);
                Ok((prompts, defaults))
            }
            PushTags => remote_unless_only("Push tags to remote"),
            PushNotesRef => {
                let notes_def = self
                    .config("core.notesRef")
                    .map(|n| n.strip_prefix("refs/notes/").unwrap_or(&n).to_owned())
                    .unwrap_or_else(|| "commits".into());
                let mut prompts = vec![format!("Push notes (default {notes_def}): ")];
                let mut defaults = vec![notes_def];
                let (rp, rd) = remote_unless_only("Push notes to remote")?;
                prompts.extend(rp);
                defaults.extend(rd);
                Ok((prompts, defaults))
            }
            PushImplicitly | FetchUpstream | FetchAll | FetchModules | PullIntoUpstream => {
                Ok((vec![], vec![]))
            }
            FetchElsewhere => {
                let d = default_remote();
                Ok((vec![with_opt_default("Fetch remote", &d)], vec![d]))
            }
            FetchBranch => {
                let d = default_remote();
                Ok((
                    vec![
                        with_opt_default("Fetch from remote or url", &d),
                        "Fetch branch: ".into(),
                    ],
                    vec![d, String::new()],
                ))
            }
            FetchRefspec => {
                let d = default_remote();
                Ok((
                    vec![
                        with_opt_default("Fetch from remote or url", &d),
                        "Fetch using refspec: ".into(),
                    ],
                    vec![d, String::new()],
                ))
            }
            PullElsewhere => {
                let d = ctx
                    .branch_at
                    .as_deref()
                    .filter(|b| self.remote_branch(b))
                    .map(str::to_owned)
                    .unwrap_or_default();
                Ok((vec![with_opt_default("Pull", &d)], vec![d]))
            }
            PushToRemote => {
                let d = default_remote();
                Ok((vec![with_opt_default("Push to remote", &d)], vec![d]))
            }
        }
    }
    /// Step-2 prompt for `PushOther` (`p o`): default target is source's push-branch or upstream
    /// (or current branch's push-branch/upstream when source is an ancestor of HEAD).
    pub fn push_other_target_prompt(&self, source: &str) -> (String, String) {
        let for_branch = |b: &str| -> Option<String> {
            self.push_remote(b)
                .ok()
                .flatten()
                .map(|r| format!("{r}/{b}"))
                .or_else(|| self.upstream_of(b).filter(|u| self.remote_branch(u)))
        };
        let def = if self.local_branch(source) {
            for_branch(source).unwrap_or_default()
        } else if self
            .read(&[
                "merge-base",
                "--is-ancestor",
                "--end-of-options",
                source,
                "HEAD",
            ])
            .is_ok()
            && let Ok(cur) = self.current_branch()
        {
            for_branch(&cur).unwrap_or_default()
        } else {
            String::new()
        };
        let prompt = if def.is_empty() {
            format!("Push {source} to: ")
        } else {
            format!("Push {source} to (default {def}): ")
        };
        (prompt, def)
    }
    /// `magit-confirm 'set-and-push`: when enabled (removed from `magit-no-confirm`),
    /// validate target first and ask before writing `pushRemote` / `upstream` and pushing.
    pub fn set_and_push_confirm(
        &self,
        op: Op,
        answers: &[String],
    ) -> Result<Option<String>, String> {
        if !super::options::confirm("set-and-push") || answers.is_empty() {
            return Ok(None);
        }
        let target = answers.first().map(String::as_str).unwrap_or("");
        if target.is_empty() {
            return Ok(None);
        }
        match op {
            Op::PushRemote => {
                let remote = self.known_remote(target)?;
                let branch = self.current_branch()?;
                let var = if super::options::flag("magit-prefer-push-default", false) {
                    "remote.pushDefault".to_owned()
                } else {
                    format!("branch.{branch}.pushRemote")
                };
                Ok(Some(format!("Set {var} to {remote} and push? (y or n) ")))
            }
            Op::PushUpstream => {
                let _ = self.split_remote_branch(target)?;
                let branch = self.current_branch()?;
                Ok(Some(format!(
                    "Set upstream of {branch} to {target} and push? (y or n) "
                )))
            }
            _ => Ok(None),
        }
    }

    /// Build the Git command for a suffix; configuration it sets is written first.
    pub fn network(
        &self,
        op: Op,
        answers: &[String],
        args: &[String],
    ) -> Result<GitInvocation, String> {
        self.network_with(op, answers, args, 0)
    }
    pub fn network_with(
        &self,
        op: Op,
        answers: &[String],
        args: &[String],
        prefix: u8,
    ) -> Result<GitInvocation, String> {
        use Op::*;
        let answer = |i: usize| -> Result<&str, String> {
            answers
                .get(i)
                .map(String::as_str)
                .ok_or_else(|| "missing answer".into())
        };
        let mut cmd: Vec<String> = vec![];
        let mut add = |parts: &[&str]| cmd.extend(parts.iter().map(|s| s.to_string()));
        let mut editor = false;
        let mut after: Option<super::repo::After> = None;
        match op {
            PushRemote | FetchRemote | PullRemote => {
                let branch = match op {
                    FetchRemote => self.current_branch().ok(),
                    _ => Some(self.current_branch()?),
                };
                let existing = match branch.as_deref() {
                    Some(b) => self.push_remote(b)?,
                    None => {
                        let remotes = self.remotes()?;
                        self.config("remote.pushDefault")
                            .filter(|r| remotes.contains(r))
                    }
                };
                let remote = match existing {
                    Some(remote) if answers.is_empty() && prefix == 0 => remote,
                    _ => {
                        let remote = self.known_remote(answer(0)?)?;
                        let var = if super::options::flag("magit-prefer-push-default", false)
                            || branch.is_none()
                        {
                            "remote.pushDefault".to_owned()
                        } else {
                            format!("branch.{}.pushRemote", branch.as_deref().unwrap())
                        };
                        self.read(&["config", "--local", "--", &var, &remote])?;
                        remote
                    }
                };
                match op {
                    PushRemote => {
                        let br = branch.as_deref().unwrap();
                        let refspec = format!("refs/heads/{br}:refs/heads/{br}");
                        add(&["push", "-v"]);
                        add(&args.iter().map(String::as_str).collect::<Vec<_>>());
                        add(&[&remote, &refspec]);
                    }
                    FetchRemote => {
                        add(&["fetch", &remote]);
                        add(&args.iter().map(String::as_str).collect::<Vec<_>>());
                    }
                    _ => {
                        editor = true;
                        let br = branch.as_deref().unwrap();
                        add(&["pull"]);
                        add(&args.iter().map(String::as_str).collect::<Vec<_>>());
                        add(&[&remote, br]);
                    }
                }
            }
            PushUpstream | PullUpstream => {
                let branch = self.current_branch()?;
                let verify_ref = op == PullUpstream;
                let (remote, merge, set) = match self.upstream_for(&branch, true, verify_ref)? {
                    Some((remote, merge)) if answers.is_empty() && prefix == 0 => {
                        (remote, merge, false)
                    }
                    _ => {
                        let target = answer(0)?;
                        let (remote, short) = if op == PushUpstream {
                            self.split_remote_branch(target)?
                        } else {
                            self.split_branch(target)?
                        };
                        if op == PullUpstream {
                            self.read(&["branch", "--set-upstream-to", target, "--", &branch])?;
                        }
                        let merge = if remote == "." || short.starts_with("refs/") {
                            short
                        } else {
                            self.tracked_remote_ref(&remote, &short)
                        };
                        (remote, merge, true)
                    }
                };
                if op == PushUpstream {
                    add(&["push", "-v"]);
                    add(&args.iter().map(String::as_str).collect::<Vec<_>>());
                    if set && !args.iter().any(|a| a == "--set-upstream") {
                        add(&["--set-upstream"]);
                    }
                    add(&[&remote, &format!("{branch}:{merge}")]);
                } else {
                    editor = true;
                    add(&["pull"]);
                    add(&args.iter().map(String::as_str).collect::<Vec<_>>());
                    add(&[&remote, &merge]);
                }
            }
            PushElsewhere | PushOther => {
                let (source, target) = if op == PushElsewhere {
                    (self.current_branch()?, answer(0)?)
                } else {
                    (checked(answer(0)?)?.to_owned(), answer(1)?)
                };
                // magit-git-push: require REMOTE/BRANCH; use custom fetch refspec if tracked,
                // else qualify with refs/heads/ when not yet tracked.
                let (remote, name) = self.split_remote_branch(target)?;
                let tracked = self.remote_branch(&format!("{remote}/{name}"));
                let dst = if tracked {
                    let tracked_ref = self.tracked_remote_ref(&remote, &name);
                    if tracked_ref == format!("refs/heads/{name}") {
                        name
                    } else {
                        tracked_ref
                    }
                } else {
                    format!("refs/heads/{name}")
                };
                add(&["push", "-v"]);
                add(&args.iter().map(String::as_str).collect::<Vec<_>>());
                add(&[&remote, &format!("{source}:{dst}")]);
            }
            PushRefspecs => {
                let remote = self.known_remote(answer(0)?)?;
                add(&["push", "-v"]);
                add(&args.iter().map(String::as_str).collect::<Vec<_>>());
                add(&[&remote]);
                for refspec in answer(1)?.split(',').map(str::trim) {
                    add(&[checked(refspec)?]);
                }
            }
            PushMatching | PushTags => {
                let remote = match self.only_remote()? {
                    Some(remote) if answers.is_empty() => remote,
                    _ => self.known_remote(answer(0)?)?,
                };
                if op == PushMatching {
                    add(&["push", "-v"]);
                    add(&args.iter().map(String::as_str).collect::<Vec<_>>());
                    add(&[&remote, ":"]);
                } else {
                    add(&["push", &remote, "--tags"]);
                    add(&args.iter().map(String::as_str).collect::<Vec<_>>());
                }
            }
            PushTag => {
                let tag = checked(answer(0)?)?;
                self.read(&["show-ref", "--verify", "-q", &format!("refs/tags/{tag}")])
                    .map_err(|_| format!("no tag named {tag:?}"))?;
                let remote = match self.only_remote()? {
                    Some(remote) if answers.len() == 1 => remote,
                    _ => self.known_remote(answer(1)?)?,
                };
                add(&["push", &remote, tag]);
                add(&args.iter().map(String::as_str).collect::<Vec<_>>());
            }
            PushNotesRef => {
                let n = checked(answer(0)?)?;
                let remote = match self.only_remote()? {
                    Some(remote) if answers.len() == 1 => remote,
                    _ => self.known_remote(answer(1)?)?,
                };
                let note = if n.starts_with("refs/") {
                    n.to_owned()
                } else {
                    format!("refs/notes/{n}")
                };
                add(&["push", "-v"]);
                add(&args.iter().map(String::as_str).collect::<Vec<_>>());
                add(&[&remote, &note]);
            }
            PushImplicitly => {
                add(&["push", "-v"]);
                add(&args.iter().map(String::as_str).collect::<Vec<_>>());
            }
            FetchUpstream => {
                let remote = self
                    .current_remote_with(true)?
                    .ok_or("The \"current\" remote could not be determined")?;
                add(&["fetch", &remote]);
                add(&args.iter().map(String::as_str).collect::<Vec<_>>());
            }
            FetchElsewhere => {
                let remote = self.known_remote(answer(0)?)?;
                add(&["fetch", &remote]);
                add(&args.iter().map(String::as_str).collect::<Vec<_>>());
            }
            FetchAll => {
                add(&["fetch", "--all"]);
                add(&args.iter().map(String::as_str).collect::<Vec<_>>());
            }
            FetchBranch | FetchRefspec => {
                add(&["fetch", checked(answer(0)?)?, checked(answer(1)?)?]);
                add(&args.iter().map(String::as_str).collect::<Vec<_>>());
            }
            // magit-fetch-modules: refuse if super-repo has no remotes.
            FetchModules => {
                if self.remotes()?.is_empty() {
                    return Err("Cannot fetch modules if super-repository has no remotes".into());
                }
                add(&["fetch", "--recurse-submodules"]);
                add(&args.iter().map(String::as_str).collect::<Vec<_>>());
            }
            PullIntoUpstream => {
                // magit-pull-into-upstream: fetch remote branch, then update-ref local upstream to FETCH_HEAD.
                let Some((up1, up2)) = self.pull_upstreams() else {
                    return Err("Cannot perform background update of upstream branch".into());
                };
                let (remote, short) = self.split_remote_branch(&up2)?;
                let remote_ref = self.tracked_remote_ref(&remote, &short);
                add(&["fetch", &remote, &remote_ref]);
                after = Some(super::repo::After::Git(vec![
                    "update-ref".into(),
                    format!("refs/heads/{up1}"),
                    "FETCH_HEAD".into(),
                ]));
            }
            PushToRemote => {
                let remote = self.known_remote(answer(0)?)?;
                add(&["push", "-v"]);
                add(&args.iter().map(String::as_str).collect::<Vec<_>>());
                add(&[&remote]);
            }
            PullElsewhere => {
                editor = true;
                let (remote, short) = self.split_branch(answer(0)?)?;
                let target = if remote == "." {
                    short
                } else {
                    let tracked = self.tracked_remote_ref(&remote, &short);
                    if tracked == format!("refs/heads/{short}") {
                        short
                    } else {
                        tracked
                    }
                };
                add(&["pull"]);
                add(&args.iter().map(String::as_str).collect::<Vec<_>>());
                add(&[&remote, &target]);
            }
        }
        Ok(GitInvocation {
            expected_head: None,
            repo: self.clone(),
            args: cmd.into_iter().map(OsString::from).collect(),
            input: None,
            draft: None,
            draft_stamp: None,
            editor,
            env: vec![],
            after,
        })
    }
}
