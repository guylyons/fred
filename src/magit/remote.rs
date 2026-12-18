//! magit-remote.el: add, rename, remove and prune remotes.
use super::Question;
use super::branch::Next;
use super::repo::Repo;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    /// The url, with origin's url (owner replaced) as a visible default.
    AddUrl(String),
    /// remote.pushDefault is unset: name, url, then ask whether to set it.
    AddPushDefault(String, String),
    Rename,
    /// Two-step interactive rename: validate old remote before asking new name.
    RenameAsk,
    RenameTo(String),
    Remove,
    Prune,
    PruneRefspecs,
    /// Remote, stale (refspec, tracking refs): confirm pruning them.
    PruneStale(String, Vec<(String, Vec<String>)>),
    /// Every refspec is stale: [d]efault refspec, [r]emove remote or [a]bort.
    AllStale(String),
    /// Prompt for remote scope for `magit-remote-configure` (`e`).
    ConfigureScope,
    /// Prompt for remote to unshallow when `current_remote()` is `None`.
    UnshallowRemote,
}

fn remote_name(v: &str) -> Result<&str, String> {
    if v.is_empty() || v.starts_with('-') || v.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(format!("invalid remote name {v:?}"));
    }
    Ok(v)
}

impl Repo {
    fn existing_remote(&self, v: &str) -> Result<String, String> {
        let v = remote_name(v)?;
        if !self.remotes()?.iter().any(|r| r == v) {
            return Err(format!("no remote named {v:?}"));
        }
        Ok(v.to_owned())
    }
    /// magit-remote--cleanup-push-variables (--local only, with --).
    fn cleanup_push_variables(&self, remote: &str, new: Option<&str>) {
        if self.local_config("remote.pushDefault", false).as_deref() == Some(remote) {
            let _ = match new {
                Some(n) => self.read(&["config", "--local", "--", "remote.pushDefault", n]),
                None => self.read(&["config", "--local", "--unset", "--", "remote.pushDefault"]),
            };
        }
        let Ok(out) = self.read(&[
            "config",
            "--local",
            "--name-only",
            "--get-regexp",
            r"^branch\..*\.pushremote$",
        ]) else {
            return;
        };
        for var in String::from_utf8_lossy(&out).lines() {
            if self.local_config(var, false).as_deref() == Some(remote) {
                let _ = match new {
                    Some(n) => self.read(&["config", "--local", "--", var, n]),
                    None => self.read(&["config", "--local", "--unset", "--", var]),
                };
            }
        }
    }

    pub fn remote_prompts(&self, op: &Op) -> Result<(Vec<String>, Vec<String>), String> {
        self.remote_prompts_with(op, None)
    }
    pub fn remote_prompts_with(
        &self,
        op: &Op,
        at_point: Option<String>,
    ) -> Result<(Vec<String>, Vec<String>), String> {
        let current = at_point
            .or_else(|| self.current_remote().ok().flatten())
            .unwrap_or_default();
        let with_opt_default = |label: &str, d: &str| -> String {
            if d.is_empty() {
                format!("{label}: ")
            } else {
                format!("{label} (default {d}): ")
            }
        };
        Ok(match op {
            Op::Add => (vec!["Remote name: ".into()], vec![String::new()]),
            Op::Rename => (
                vec![
                    with_opt_default("Rename remote", &current),
                    "Rename to: ".into(),
                ],
                vec![current, String::new()],
            ),
            Op::RenameAsk => (
                vec![with_opt_default("Rename remote", &current)],
                vec![current],
            ),
            Op::Remove => (
                vec![with_opt_default("Delete remote", &current)],
                vec![current],
            ),
            Op::Prune => (
                vec![with_opt_default("Prune stale branches of remote", &current)],
                vec![current],
            ),
            Op::PruneRefspecs => (
                vec![with_opt_default("Prune refspecs of remote", &current)],
                vec![current],
            ),
            Op::ConfigureScope => (
                vec![with_opt_default("Configure remote", &current)],
                vec![current],
            ),
            Op::UnshallowRemote => (
                vec![with_opt_default("Unshallow remote", &current)],
                vec![current],
            ),
            _ => return Err("not a menu suffix".into()),
        })
    }
    /// magit-remote-add's url default: origin's url with its owner replaced.
    pub fn suggested_url(&self, remote: &str) -> String {
        let Some(origin) = self.config("remote.origin.url") else {
            return String::new();
        };
        let re = regex::Regex::new(r"([^:/]+)/[^/]+(\.git)?$").expect("valid url regexp");
        match re.captures(&origin).and_then(|c| c.get(1)) {
            Some(m) => format!("{}{remote}{}", &origin[..m.start()], &origin[m.end()..]),
            None => String::new(),
        }
    }

    pub fn remote_step(&self, op: Op, a: &[String], args: &[String]) -> Result<Next, String> {
        let at = |i: usize| a.get(i).map(String::as_str).unwrap_or("");
        let done = |m: String| Ok(Next::Done(Ok(m)));
        match op {
            Op::Add => {
                let name = remote_name(at(0))?.to_owned();
                if self.remotes()?.contains(&name) {
                    return Err(format!("remote {name} already exists"));
                }
                let suggested = self.suggested_url(&name);
                let prompt = if suggested.is_empty() {
                    "Remote url: ".into()
                } else {
                    format!("Remote url (default {suggested}): ")
                };
                Ok(Next::Ask(
                    Question::Remote(Op::AddUrl(name)),
                    vec![prompt],
                    vec![suggested],
                ))
            }
            Op::AddUrl(name) => {
                let mut url = at(0).to_owned();
                if url.is_empty() || url.starts_with('-') || url.chars().any(char::is_control) {
                    return Err("A remote url is required".into());
                }
                if url == "~" || url.starts_with("~/") {
                    url = std::env::var("HOME")
                        .map(|h| format!("{h}{}", &url[1..]))
                        .unwrap_or(url);
                }
                // magit-remote-add-set-remote.pushDefault: ask, ask-if-unset
                // (default), a remote name (set without asking) or nil.
                let unset = self.config("remote.pushDefault").is_none();
                match super::options::value("magit-remote-add-set-remote.pushDefault") {
                    Some(toml::Value::String(s)) if s == "ask" => {}
                    Some(toml::Value::String(s)) if s == "ask-if-unset" => {
                        if !unset {
                            return self.add_remote(&name, &url, args, false);
                        }
                    }
                    Some(toml::Value::String(s)) => {
                        return self.add_remote(&name, &url, args, unset && s == name);
                    }
                    Some(toml::Value::Boolean(false)) => {
                        return self.add_remote(&name, &url, args, false);
                    }
                    _ if !unset => return self.add_remote(&name, &url, args, false),
                    _ => {}
                }
                Ok(Next::Ask(
                    Question::Remote(Op::AddPushDefault(name.clone(), url)),
                    vec![format!("Set `remote.pushDefault' to \"{name}\"? (y or n) ")],
                    vec![String::new()],
                ))
            }
            Op::AddPushDefault(name, url) => {
                let set = matches!(at(0), "y" | "yes");
                self.add_remote(&name, &url, args, set)
            }
            Op::Rename => {
                let old = self.existing_remote(at(0))?;
                let new = remote_name(at(1))?;
                if old == new {
                    return done("Nothing to rename".into());
                }
                self.read(&["remote", "rename", "--", &old, new])?;
                self.cleanup_push_variables(&old, Some(new));
                done(format!("Renamed {old} to {new}"))
            }
            Op::RenameAsk => {
                let old = self.existing_remote(at(0))?;
                Ok(Next::Ask(
                    Question::Remote(Op::RenameTo(old.clone())),
                    vec![format!("Rename {old} to: ")],
                    vec![String::new()],
                ))
            }
            Op::RenameTo(old) => {
                let new = remote_name(at(0))?;
                if old == new {
                    return done("Nothing to rename".into());
                }
                self.read(&["remote", "rename", "--", &old, new])?;
                self.cleanup_push_variables(&old, Some(new));
                done(format!("Renamed {old} to {new}"))
            }
            Op::ConfigureScope => {
                let r = self.existing_remote(at(0))?;
                Ok(Next::ConfigureRemote(r))
            }
            Op::UnshallowRemote => {
                let r = self.existing_remote(at(0))?;
                self.unshallow_remote(&r)
            }
            Op::Remove => {
                let remote = self.existing_remote(at(0))?;
                self.read(&["remote", "rm", "--", &remote])?;
                self.cleanup_push_variables(&remote, None);
                done(format!("Removed remote {remote}"))
            }
            Op::Prune => {
                let remote = self.existing_remote(at(0))?;
                Ok(Next::Git(vec![
                    "remote".into(),
                    "prune".into(),
                    "--".into(),
                    remote,
                ]))
            }
            Op::PruneRefspecs => {
                let remote = self.existing_remote(at(0))?;
                self.prune_refspecs(remote)
            }
            Op::PruneStale(remote, stale) => {
                if !matches!(at(0), "y" | "yes") {
                    return Err("Abort".into());
                }
                let var = format!("remote.{remote}.fetch");
                // Like upstream, keep going past a failing entry and report it.
                let mut failed = 0;
                let mut deleted_notes = vec![];
                for (refspec, refs) in &stale {
                    let unset = [
                        "config",
                        "--local",
                        "--fixed-value",
                        "--unset-all",
                        "--",
                        &var,
                        refspec,
                    ];
                    failed += usize::from(self.read(&unset).is_err());
                    for r in refs {
                        let oid = self
                            .read(&[
                                "rev-parse",
                                "--short",
                                "--verify",
                                "-q",
                                "--end-of-options",
                                r,
                            ])
                            .ok()
                            .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                            .unwrap_or_default();
                        if self.read(&["update-ref", "-d", r]).is_err() {
                            failed += 1;
                        } else if !oid.is_empty() {
                            deleted_notes.push(format!("{r} (was {oid})"));
                        }
                    }
                }
                if failed > 0 {
                    return Ok(Next::Done(Err(format!("{failed} prune steps failed"))));
                }
                if deleted_notes.is_empty() {
                    done(format!("Pruned {} stale refspecs", stale.len()))
                } else {
                    done(format!(
                        "Pruned {} stale refspecs; deleted {}",
                        stale.len(),
                        deleted_notes.join(", ")
                    ))
                }
            }
            Op::AllStale(remote) => match at(0) {
                "d" => {
                    let var = format!("remote.{remote}.fetch");
                    self.read(&["config", "--local", "--unset-all", "--", &var])?;
                    self.read(&[
                        "config",
                        "--local",
                        "--",
                        &var,
                        &format!("+refs/heads/*:refs/remotes/{remote}/*"),
                    ])?;
                    done("Replaced with the default refspec".into())
                }
                "r" => {
                    self.read(&["remote", "rm", "--", &remote])?;
                    self.cleanup_push_variables(&remote, None);
                    done(format!("Removed remote {remote}"))
                }
                _ => Err("Abort".into()),
            },
        }
    }
    fn add_remote(
        &self,
        name: &str,
        url: &str,
        args: &[String],
        push_default: bool,
    ) -> Result<Next, String> {
        // Fetching after add is network work for the terminal (and sets refs/remotes/<name>/HEAD).
        let fetch = args.iter().any(|a| a == "-f");
        self.read(&["remote", "add", "--", name, url])?;
        if push_default {
            self.read(&["config", "--local", "--", "remote.pushDefault", name])?;
        }
        if fetch {
            return Ok(Next::Git(vec![
                "fetch".into(),
                "--".into(),
                name.to_owned(),
            ]));
        }
        Ok(Next::Done(Ok(format!("Added remote {name}"))))
    }
    /// magit-remote-prune-refspecs.
    fn prune_refspecs(&self, remote: String) -> Result<Next, String> {
        let remote_refs: Vec<String> =
            String::from_utf8_lossy(&self.read_network(&["ls-remote", "--", &remote])?)
                .lines()
                .filter_map(|l| l.split_once('\t').map(|(_, r)| r.trim().to_owned()))
                .filter(|r| !r.ends_with("^{}"))
                .collect();
        // Exclude symbolic refs (e.g. refs/remotes/<remote>/HEAD) like upstream magit-list-remote-branches.
        let tracking: Vec<String> = String::from_utf8_lossy(&self.read(&[
            "for-each-ref",
            "--format=%(refname)\t%(symref)",
            "--",
            &format!("refs/remotes/{remote}/"),
        ])?)
        .lines()
        .filter_map(|l| {
            let (name, sym) = l.split_once('\t')?;
            sym.is_empty().then(|| name.to_owned())
        })
        .collect();
        let refspecs: Vec<String> = self
            .read(&[
                "config",
                "--get-all",
                "--",
                &format!("remote.{remote}.fetch"),
            ])
            .map(|o| {
                String::from_utf8_lossy(&o)
                    .lines()
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let glob = |pattern: &str, s: &str| match pattern.split_once('*') {
            Some((pre, post)) => {
                s.starts_with(pre) && s.ends_with(post) && s.len() >= pre.len() + post.len()
            }
            None => pattern == s,
        };
        let mut stale = vec![];
        for refspec in &refspecs {
            let stripped = refspec.strip_prefix('+').unwrap_or(refspec.as_str());
            let Some((theirs, ours)) = stripped.split_once(':') else {
                continue;
            };
            if theirs.is_empty() {
                continue;
            }
            if !remote_refs.iter().any(|r| glob(theirs, r)) {
                let refs: Vec<String> =
                    tracking.iter().filter(|t| glob(ours, t)).cloned().collect();
                stale.push((refspec.clone(), refs));
            }
        }
        if stale.is_empty() {
            return Ok(Next::Done(Ok(format!(
                "No stale refspecs for remote {remote:?}"
            ))));
        }
        if stale.len() == refspecs.len() {
            return Ok(Next::Ask(
                Question::Remote(Op::AllStale(remote.clone())),
                vec![format!(
                    "All of {remote}'s refspecs are stale.  replace with [d]efault refspec, [r]emove remote, [a]bort "
                )],
                vec![String::new()],
            ));
        }
        let branches: usize = stale.iter().map(|(_, r)| r.len()).sum();
        let question = match stale.as_slice() {
            [(refspec, refs)] => format!(
                "Prune stale refspec {refspec} and {} branches? (y or n) ",
                refs.len()
            ),
            many => format!(
                "Prune {} stale refspecs and {branches} branches? (y or n) ",
                many.len()
            ),
        };
        Ok(Next::Ask(
            Question::Remote(Op::PruneStale(remote, stale)),
            vec![question],
            vec![String::new()],
        ))
    }
}
