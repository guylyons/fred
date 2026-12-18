//! magit-branch-configure and magit-remote-configure variables, plus
//! orphan branches, shelving and unshallowing.
use super::Question;
use super::branch::Next;
use super::repo::Repo;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// branch.<b>.description (edited in Fred like upstream's editor).
    Description,
    /// branch.<b>.merge/remote via --set-upstream-to.
    Upstream,
    BranchRebase,
    BranchPushRemote,
    PullRebase,
    PushDefault,
    AutoSetupMerge,
    AutoSetupRebase,
    RemoteUrl,
    RemoteFetch,
    RemotePushurl,
    RemotePush,
    RemoteTagopt,
    RemoteFollowHead,
    Orphan,
    OrphanStartFirst,
    OrphanName(String),
    OrphanStart(String),
    /// Direct-read mode (`C-u`) for a branch/repo variable (`worktree` when `C-u C-u`).
    ReadVar(Box<Op>, bool),
    Shelve,
    Unshelve,
    /// magit-delete-shelved-branch.
    DeleteShelved,
    Unshallow,
    /// Unshallow: also replace the single refspec? (remote)
    UnshallowRefspec(String),
    /// magit--git-variable:boolean with :global t (mergetool.*): cycles
    /// true, false, unset; the default is what Git assumes when unset.
    GlobalBool(&'static str, &'static str),
    /// A global variable naming a mergetool (merge.tool, merge.guitool).
    GlobalTool(&'static str),
}

/// Whether a configure suffix stays in its transient menu (`:transient t`).
pub fn is_transient_var(op: &Op) -> bool {
    matches!(
        op,
        Op::Upstream
            | Op::BranchRebase
            | Op::BranchPushRemote
            | Op::PullRebase
            | Op::PushDefault
            | Op::AutoSetupMerge
            | Op::AutoSetupRebase
            | Op::RemoteUrl
            | Op::RemoteFetch
            | Op::RemotePushurl
            | Op::RemotePush
            | Op::RemoteTagopt
            | Op::RemoteFollowHead
            | Op::ReadVar(..)
    )
}

/// A variable whose key press cycles through fixed choices, then unsets.
fn choices(op: &Op) -> Option<&'static [&'static str]> {
    Some(match op {
        Op::BranchRebase | Op::PullRebase => &["true", "merges", "interactive", "false"],
        Op::AutoSetupMerge => &["always", "true", "false"],
        Op::AutoSetupRebase => &["always", "local", "remote", "never"],
        Op::RemoteTagopt => &["--no-tags", "--tags"],
        Op::RemoteFollowHead => &["create", "always", "warn"],
        _ => return None,
    })
}

fn value(v: &str) -> Result<&str, String> {
    if v.is_empty() || v.starts_with('-') || v.chars().any(char::is_control) {
        return Err(format!("invalid value {v:?}"));
    }
    Ok(v)
}

/// Normalize a Git config key: section (before first `.`) and variable name (after last `.`)
/// are case-insensitive, while any subsection in between is case-sensitive.
fn norm_config_key(k: &str) -> String {
    let Some(first) = k.find('.') else {
        return k.to_ascii_lowercase();
    };
    let Some(last) = k.rfind('.') else {
        return k.to_ascii_lowercase();
    };
    if first == last {
        return k.to_ascii_lowercase();
    }
    format!(
        "{}.{}.{}",
        k[..first].to_ascii_lowercase(),
        &k[first + 1..last],
        k[last + 1..].to_ascii_lowercase()
    )
}

impl Repo {
    /// magit-get-current-remote, required.
    fn this_remote(&self) -> Result<String, String> {
        self.current_remote()?.ok_or_else(|| "No remote".into())
    }
    /// The config key an op edits, honoring an explicit branch or remote `scope`.
    fn var_key_for(&self, op: &Op, scope: Option<&str>) -> Result<String, String> {
        let branch = || -> Result<String, String> {
            if let Some(b) = scope {
                Ok(b.to_owned())
            } else {
                self.current_branch()
            }
        };
        let remote = || -> Result<String, String> {
            if let Some(r) = scope {
                Ok(r.to_owned())
            } else {
                self.this_remote()
            }
        };
        Ok(match op {
            Op::BranchRebase => format!("branch.{}.rebase", branch()?),
            Op::BranchPushRemote => format!("branch.{}.pushRemote", branch()?),
            Op::PullRebase => "pull.rebase".into(),
            Op::PushDefault => "remote.pushDefault".into(),
            Op::AutoSetupMerge => "branch.autoSetupMerge".into(),
            Op::AutoSetupRebase => "branch.autoSetupRebase".into(),
            Op::RemoteUrl => format!("remote.{}.url", remote()?),
            Op::RemoteFetch => format!("remote.{}.fetch", remote()?),
            Op::RemotePushurl => format!("remote.{}.pushurl", remote()?),
            Op::RemotePush => format!("remote.{}.push", remote()?),
            Op::RemoteTagopt => format!("remote.{}.tagOpt", remote()?),
            Op::RemoteFollowHead => format!("remote.{}.followRemoteHEAD", remote()?),
            Op::ReadVar(inner, _) => return self.var_key_for(inner, scope),
            _ => return Err("not a variable".into()),
        })
    }
    /// Local (or `--worktree`) config value, ignoring `--global`/`--system`.
    pub(crate) fn local_config(&self, key: &str, worktree: bool) -> Option<String> {
        let scope = if worktree { "--worktree" } else { "--local" };
        let out = self.read(&["config", scope, "--get", "--", key]).ok()?;
        Some(String::from_utf8_lossy(&out).trim().to_owned()).filter(|s| !s.is_empty())
    }
    fn set_scoped_config(&self, key: &str, v: Option<&str>, worktree: bool) -> Result<(), String> {
        if worktree
            && self
                .local_config("extensions.worktreeConfig", false)
                .as_deref()
                != Some("true")
        {
            return Err("extensions.worktreeConfig is not enabled in this repository".into());
        }
        let scope = if worktree { "--worktree" } else { "--local" };
        match v {
            Some(v) => self
                .read(&["config", scope, "--replace-all", "--", key, v])
                .map(|_| ()),
            None => {
                let _ = self.read(&["config", scope, "--unset-all", "--", key]);
                Ok(())
            }
        }
    }
    /// Live value/fallback annotations for `'b'` / `'c'` transient menus (using 2 git calls).
    pub fn live_branch_config_labels(
        &self,
        menu: char,
        scope: Option<&str>,
    ) -> std::collections::HashMap<(char, &'static str), String> {
        let mut out = std::collections::HashMap::new();
        let remotes = self.remotes().unwrap_or_default();
        // Single `git config --list --show-scope -z` call captures local/worktree/global/effective.
        let mut local_map = std::collections::HashMap::<String, String>::new();
        let mut worktree_map = std::collections::HashMap::<String, String>::new();
        let mut global_map = std::collections::HashMap::<String, String>::new();
        let mut effective_map = std::collections::HashMap::<String, String>::new();
        if let Ok(raw) = self.read(&["config", "--list", "--show-scope", "-z"]) {
            let mut entries = raw.split(|b| *b == 0);
            while let Some(scope_bytes) = entries.next() {
                if scope_bytes.is_empty() {
                    continue;
                }
                let Some(kv_bytes) = entries.next() else {
                    break;
                };
                let sc = String::from_utf8_lossy(scope_bytes);
                let kv = String::from_utf8_lossy(kv_bytes);
                let (k, v) = kv.split_once('\n').unwrap_or((kv.as_ref(), ""));
                let key = k.to_ascii_lowercase();
                let val = v.to_owned();
                effective_map.insert(key.clone(), val.clone());
                match sc.as_ref() {
                    "local" => {
                        local_map.insert(key, val);
                    }
                    "worktree" => {
                        worktree_map.insert(key, val);
                    }
                    "global" => {
                        global_map.insert(key, val);
                    }
                    _ => {}
                }
            }
        }
        let get_local_or_wt = |key: &str| -> Option<String> {
            let lk = key.to_ascii_lowercase();
            worktree_map
                .get(&lk)
                .or_else(|| local_map.get(&lk))
                .filter(|s| !s.is_empty())
                .cloned()
        };
        let get_global = |key: &str| -> Option<String> {
            global_map
                .get(&key.to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .cloned()
        };
        let get_effective = |key: &str| -> Option<String> {
            effective_map
                .get(&key.to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .cloned()
        };
        let fmt_choices = |key: &str,
                           list: &[String],
                           fallback_key: Option<&str>,
                           default_val: Option<&str>|
         -> String {
            let local = get_local_or_wt(key);
            let mut parts: Vec<String> = list
                .iter()
                .map(|c| {
                    if local.as_deref() == Some(c.as_str()) {
                        format!("*{c}*")
                    } else {
                        c.clone()
                    }
                })
                .collect();
            if let Some(ref lv) = local
                && !list.iter().any(|c| c == lv)
            {
                parts.push(format!("*{lv}*"));
            }
            if local.is_none() {
                // Precedence matches Git & magit-transient.el: --global <key> > fallback > default.
                if let Some(gv) = get_global(key) {
                    parts.push(format!("global:{gv}"));
                } else if let Some(fk) = fallback_key
                    && let Some(fv) = get_effective(fk)
                {
                    parts.push(format!("{fk}:{fv}"));
                } else if let Some(dv) = default_val {
                    parts.push(format!("default:{dv}"));
                }
            }
            format!("[{}]", parts.join("|"))
        };
        if menu == 'P' {
            if let Some(b) = scope {
                let rebase_choices: Vec<String> = ["true", "merges", "interactive", "false"]
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                out.insert(
                    (menu, "r"),
                    fmt_choices(
                        &format!("branch.{b}.rebase"),
                        &rebase_choices,
                        Some("pull.rebase"),
                        Some("false"),
                    ),
                );
            }
            return out;
        }
        if let Some(b) = scope {
            let desc = get_local_or_wt(&format!("branch.{b}.description"))
                .map(|d| {
                    let first = d.lines().next().unwrap_or("").trim();
                    if first.chars().count() > 24 {
                        let trunc: String = first.chars().take(24).collect();
                        format!("[{trunc}…]")
                    } else {
                        format!("[{first}]")
                    }
                })
                .unwrap_or_else(|| "[unset]".into());
            out.insert((menu, "d"), desc);
            let up = match (
                get_effective(&format!("branch.{b}.remote")),
                get_effective(&format!("branch.{b}.merge")),
            ) {
                (Some(r), Some(m)) => {
                    let short = m.strip_prefix("refs/heads/").unwrap_or(&m);
                    if r == "." {
                        format!("[{short}]")
                    } else {
                        format!("[{r}/{short}]")
                    }
                }
                _ => "[unset]".into(),
            };
            out.insert((menu, "u"), up);
            let rebase_choices: Vec<String> = ["true", "merges", "interactive", "false"]
                .into_iter()
                .map(str::to_owned)
                .collect();
            out.insert(
                (menu, "r"),
                fmt_choices(
                    &format!("branch.{b}.rebase"),
                    &rebase_choices,
                    Some("pull.rebase"),
                    Some("false"),
                ),
            );
            out.insert(
                (menu, "p"),
                fmt_choices(
                    &format!("branch.{b}.pushRemote"),
                    &remotes,
                    Some("remote.pushDefault"),
                    None,
                ),
            );
        }
        let rebase_choices: Vec<String> = ["true", "merges", "interactive", "false"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        out.insert(
            (menu, "R"),
            fmt_choices("pull.rebase", &rebase_choices, None, Some("false")),
        );
        out.insert(
            (menu, "P"),
            fmt_choices("remote.pushDefault", &remotes, None, None),
        );
        if menu == 'c' {
            let asm: Vec<String> = ["always", "true", "false"]
                .into_iter()
                .map(str::to_owned)
                .collect();
            out.insert(
                (menu, "am"),
                fmt_choices("branch.autoSetupMerge", &asm, None, Some("true")),
            );
            let asr: Vec<String> = ["always", "local", "remote", "never"]
                .into_iter()
                .map(str::to_owned)
                .collect();
            out.insert(
                (menu, "ar"),
                fmt_choices("branch.autoSetupRebase", &asr, None, Some("never")),
            );
        }
        out
    }
    /// Live value/fallback annotations for `'O'` / `'e'` remote configure menus (1 git call).
    pub fn live_remote_config_labels(
        &self,
        menu: char,
        remote: Option<&str>,
    ) -> std::collections::HashMap<(char, &'static str), String> {
        let mut out = std::collections::HashMap::new();
        let Some(r) = remote else {
            return out;
        };
        let mut local_multi = std::collections::HashMap::<String, Vec<String>>::new();
        let mut wt_multi = std::collections::HashMap::<String, Vec<String>>::new();
        let mut global_map = std::collections::HashMap::<String, String>::new();
        if let Ok(raw) = self.read(&["config", "--list", "--show-scope", "-z"]) {
            let mut entries = raw.split(|b| *b == 0);
            while let Some(scope_bytes) = entries.next() {
                if scope_bytes.is_empty() {
                    continue;
                }
                let Some(kv_bytes) = entries.next() else {
                    break;
                };
                let sc = String::from_utf8_lossy(scope_bytes);
                let kv = String::from_utf8_lossy(kv_bytes);
                let (k, v) = kv.split_once('\n').unwrap_or((kv.as_ref(), ""));
                let key = norm_config_key(k);
                let val = v.to_owned();
                match sc.as_ref() {
                    "local" => local_multi.entry(key).or_default().push(val),
                    "worktree" => wt_multi.entry(key).or_default().push(val),
                    "global" => {
                        global_map.insert(key, val);
                    }
                    _ => {}
                }
            }
        }
        let get_all = |key: &str| -> Vec<String> {
            let lk = norm_config_key(key);
            wt_multi
                .get(&lk)
                .or_else(|| local_multi.get(&lk))
                .cloned()
                .unwrap_or_default()
        };
        let fmt_multi = |key: &str| -> String {
            let vals = get_all(key);
            if vals.is_empty() {
                "[unset]".into()
            } else {
                let joined = vals.join(", ");
                if joined.chars().count() > 40 {
                    let trunc: String = joined.chars().take(40).collect();
                    format!("[{trunc}…]")
                } else {
                    format!("[{joined}]")
                }
            }
        };
        let fmt_choice = |key: &str, list: &[&str], default_val: Option<&str>| -> String {
            let local = get_all(key).into_iter().last();
            let mut parts: Vec<String> = list
                .iter()
                .map(|c| {
                    if local.as_deref() == Some(*c) {
                        format!("*{c}*")
                    } else {
                        (*c).to_owned()
                    }
                })
                .collect();
            if local.is_none() {
                if let Some(gv) = global_map.get(&norm_config_key(key)) {
                    parts.push(format!("global:{gv}"));
                } else if let Some(dv) = default_val {
                    parts.push(format!("default:{dv}"));
                }
            }
            format!("[{}]", parts.join("|"))
        };
        out.insert((menu, "u"), fmt_multi(&format!("remote.{r}.url")));
        out.insert((menu, "U"), fmt_multi(&format!("remote.{r}.fetch")));
        out.insert((menu, "s"), fmt_multi(&format!("remote.{r}.pushurl")));
        out.insert((menu, "S"), fmt_multi(&format!("remote.{r}.push")));
        out.insert(
            (menu, "O"),
            fmt_choice(
                &format!("remote.{r}.tagOpt"),
                &["--no-tags", "--tags"],
                None,
            ),
        );
        out.insert(
            (menu, "h"),
            fmt_choice(
                &format!("remote.{r}.followRemoteHEAD"),
                &["create", "always", "warn"],
                Some("create"),
            ),
        );
        out
    }
    /// magit-remote-unshallow for a resolved remote name.
    pub(super) fn unshallow_remote(&self, r: &str) -> Result<Next, String> {
        let fetch = self
            .read(&["config", "--get-all", "--", &format!("remote.{r}.fetch")])
            .unwrap_or_default();
        let fetch = String::from_utf8_lossy(&fetch);
        let lines: Vec<&str> = fetch.lines().filter(|l| !l.trim().is_empty()).collect();
        if lines.len() == 1 && !lines[0].contains('*') {
            let (prompts, defaults) =
                self.configure_prompts(&Op::UnshallowRefspec(r.to_owned()))?;
            return Ok(Next::Ask(
                Question::Configure(Op::UnshallowRefspec(r.to_owned())),
                prompts,
                defaults,
            ));
        }
        Ok(Next::Git(vec![
            "fetch".into(),
            "--unshallow".into(),
            "--".into(),
            r.to_owned(),
        ]))
    }
    /// Prompts, or none for variables that cycle on the key press.
    pub fn configure_prompts(&self, op: &Op) -> Result<(Vec<String>, Vec<String>), String> {
        self.configure_prompts_with(op, None, None, 0)
    }
    pub fn configure_prompts_with(
        &self,
        op: &Op,
        scope: Option<&str>,
        at_point: Option<&str>,
        prefix: u8,
    ) -> Result<(Vec<String>, Vec<String>), String> {
        let one = |p: String| Ok((vec![p], vec![String::new()]));
        let with_opt_default = |label: &str, d: &str| -> String {
            if d.is_empty() {
                format!("{label}: ")
            } else {
                format!("{label} (default {d}): ")
            }
        };
        if prefix == 1
            && matches!(
                op,
                Op::BranchRebase
                    | Op::BranchPushRemote
                    | Op::PullRebase
                    | Op::PushDefault
                    | Op::AutoSetupMerge
                    | Op::AutoSetupRebase
                    | Op::RemoteTagopt
                    | Op::RemoteFollowHead
            )
        {
            let key = self.var_key_for(op, scope)?;
            let now = self.local_config(&key, false).unwrap_or_default();
            return one(format!("{key} (empty unsets; now {now}): "));
        }
        match op {
            Op::Upstream => {
                let b = match scope {
                    Some(s) => s.to_owned(),
                    None => self.current_branch()?,
                };
                // magit--git-branch:upstream: pressing `u` when already set unsets immediately.
                let has_remote = self.config(&format!("branch.{b}.remote")).is_some();
                let has_merge = self.config(&format!("branch.{b}.merge")).is_some();
                if has_remote && has_merge && prefix == 0 {
                    return Ok((vec![], vec![]));
                }
                let default_up = at_point
                    .filter(|p| !p.is_empty() && *p != b && self.branch_exists(p))
                    .map(str::to_owned)
                    .or_else(|| {
                        let remotes = self.remotes().ok()?;
                        let rem = self.primary_remote(&remotes)?;
                        let cand = format!("{rem}/{b}");
                        self.remote_branch(&cand).then_some(cand)
                    })
                    .or_else(|| {
                        self.read(&["rev-parse", "--abbrev-ref", "@{-1}"])
                            .ok()
                            .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                            .filter(|p| !p.is_empty() && p != &b && self.branch_exists(p))
                    })
                    .unwrap_or_default();
                Ok((
                    vec![with_opt_default(&format!("Upstream for {b}"), &default_up)],
                    vec![default_up],
                ))
            }
            Op::RemoteUrl | Op::RemoteFetch | Op::RemotePushurl | Op::RemotePush => {
                let key = self.var_key_for(op, scope)?;
                let worktree = prefix >= 2;
                if worktree
                    && self
                        .local_config("extensions.worktreeConfig", false)
                        .as_deref()
                        != Some("true")
                {
                    return Err(
                        "extensions.worktreeConfig is not enabled in this repository".into(),
                    );
                }
                let flag = if worktree { "--worktree" } else { "--local" };
                let all: Vec<String> = self
                    .read(&["config", flag, "--get-all", "--", &key])
                    .map(|o| {
                        String::from_utf8_lossy(&o)
                            .lines()
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let now = all.join(", ");
                one(format!("{key} (empty unsets; now {now}): "))
            }
            Op::Orphan => {
                let start_def = at_point
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| self.current_branch().unwrap_or_else(|_| "HEAD".into()));
                let (_, sug) = self.suggestions_for(None);
                Ok((
                    vec![
                        format!("Create and checkout orphan branch{sug}: "),
                        format!("Starting at (default {start_def}): "),
                    ],
                    vec![String::new(), start_def],
                ))
            }
            Op::OrphanStartFirst => {
                let start_def = at_point
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| self.current_branch().unwrap_or_else(|_| "HEAD".into()));
                Ok((
                    vec![format!(
                        "Create and checkout orphan branch starting at (default {start_def}): "
                    )],
                    vec![start_def],
                ))
            }
            Op::Shelve => {
                let current = self.current_branch().ok();
                let def = at_point
                    .filter(|p| self.local_branch(p) && Some(*p) != current.as_deref())
                    .map(str::to_owned)
                    .or_else(|| {
                        self.read(&["rev-parse", "--abbrev-ref", "@{-1}"])
                            .ok()
                            .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                            .filter(|b| {
                                !b.is_empty()
                                    && self.local_branch(b)
                                    && Some(b.as_str()) != current.as_deref()
                            })
                    })
                    .unwrap_or_default();
                Ok((vec![with_opt_default("Shelve branch", &def)], vec![def]))
            }
            Op::Unshelve => {
                let shelved: Vec<String> = self
                    .read(&[
                        "for-each-ref",
                        "--format=%(refname:lstrip=2)",
                        "refs/shelved/",
                    ])
                    .ok()
                    .map(|o| {
                        String::from_utf8_lossy(&o)
                            .lines()
                            .filter(|l| !l.is_empty())
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let at_shelved = at_point
                    .and_then(|p| p.strip_prefix("refs/shelved/").or(Some(p)))
                    .filter(|p| shelved.iter().any(|s| s == p))
                    .map(str::to_owned);
                let first = at_shelved
                    .or_else(|| shelved.first().cloned())
                    .unwrap_or_default();
                let p = if first.is_empty() {
                    "Unshelve branch: ".into()
                } else {
                    format!("Unshelve branch (default {first}): ")
                };
                Ok((vec![p], vec![first]))
            }
            Op::DeleteShelved => {
                let first = self
                    .read(&[
                        "for-each-ref",
                        "--format=%(refname:lstrip=2)",
                        "refs/shelved/",
                    ])
                    .ok()
                    .and_then(|o| {
                        String::from_utf8_lossy(&o)
                            .lines()
                            .next()
                            .map(str::to_owned)
                    })
                    .unwrap_or_default();
                let p = if first.is_empty() {
                    "Delete shelved branch: ".into()
                } else {
                    format!("Delete shelved branch (default {first}): ")
                };
                Ok((vec![p], vec![first]))
            }
            Op::UnshallowRefspec(r) => {
                let refspec = self
                    .read(&["config", "--get-all", "--", &format!("remote.{r}.fetch")])
                    .ok()
                    .and_then(|o| {
                        String::from_utf8_lossy(&o)
                            .lines()
                            .next()
                            .map(str::to_owned)
                    })
                    .unwrap_or_default();
                one(format!(
                    "Also replace refspec {refspec} with +refs/heads/*:refs/remotes/{r}/*? (yes or no) "
                ))
            }
            Op::GlobalTool(key) => {
                // magit--read-mergetool's choices: git mergetool --tool-help.
                let tools = self
                    .read(&["mergetool", "--tool-help"])
                    .map(|o| {
                        String::from_utf8_lossy(&o)
                            .lines()
                            .filter_map(|l| l.strip_prefix("\t\t"))
                            .filter_map(|l| l.split_whitespace().next())
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                let now = self.global_config(key).unwrap_or_default();
                one(format!("{key} (empty unsets; now {now}; tools: {tools}): "))
            }
            _ => Ok((vec![], vec![])),
        }
    }
    fn global_config(&self, key: &str) -> Option<String> {
        let out = self
            .read(&["config", "--global", "--get", "--", key])
            .ok()?;
        Some(String::from_utf8_lossy(&out).trim().to_owned()).filter(|s| !s.is_empty())
    }
    fn set_global(&self, key: &str, v: Option<&str>) -> Result<(), String> {
        match v {
            Some(v) => self.read(&["config", "--global", "--", key, v]).map(|_| ()),
            None => {
                let _ = self.read(&["config", "--global", "--unset-all", "--", key]);
                Ok(())
            }
        }
    }
    fn set_config(&self, key: &str, v: Option<&str>) -> Result<(), String> {
        match v {
            Some(v) => self
                .read(&["config", "--replace-all", "--", key, v])
                .map(|_| ()),
            None => {
                let _ = self.read(&["config", "--unset-all", "--", key]);
                Ok(())
            }
        }
    }
    /// git's reflog of a ref, moved with it (magit--rename-reflog-file).
    fn rename_reflog(&self, old: &str, new: &str) -> Result<(), String> {
        let from = self.git_path(&format!("logs/{old}"))?;
        if from.exists() {
            let to = self.git_path(&format!("logs/{new}"))?;
            if let Some(dir) = to.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::rename(from, to).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    pub fn configure_step(&self, op: Op, a: &[String]) -> Result<Next, String> {
        self.configure_step_with(op, a, &[], None, 0)
    }
    pub fn configure_step_with(
        &self,
        op: Op,
        a: &[String],
        defaults: &[String],
        scope: Option<&str>,
        prefix: u8,
    ) -> Result<Next, String> {
        let at = |i: usize| a.get(i).map(String::as_str).unwrap_or("").trim();
        let done = |m: String| Ok(Next::Done(Ok(m)));
        let worktree = prefix >= 2;
        if let Op::ReadVar(inner, wt) = op {
            if matches!(
                *inner,
                Op::RemoteUrl | Op::RemoteFetch | Op::RemotePushurl | Op::RemotePush
            ) {
                return self.configure_step_with(
                    *inner,
                    a,
                    defaults,
                    scope,
                    if wt { 2 } else { 0 },
                );
            }
            let key = self.var_key_for(&inner, scope)?;
            let v = match at(0) {
                "" => None,
                raw => {
                    if raw.chars().any(char::is_control) {
                        return Err(format!("invalid value {raw:?}"));
                    }
                    if let Some(list) = choices(&inner) {
                        if !list.contains(&raw) {
                            return Err(format!(
                                "Invalid value {raw:?} for {key} (expected one of: {})",
                                list.join(", ")
                            ));
                        }
                        Some(raw)
                    } else {
                        let v = value(raw)?;
                        if matches!(*inner, Op::BranchPushRemote | Op::PushDefault) {
                            let remotes = self.remotes()?;
                            if !remotes.iter().any(|r| r == v) {
                                return Err(format!("No remote named {v:?}"));
                            }
                        }
                        Some(v)
                    }
                }
            };
            self.set_scoped_config(&key, v, wt)?;
            return done(format!("{key} = {}", v.unwrap_or("(unset)")));
        }
        if let Some(list) = choices(&op) {
            // magit--git-variable:choices: read --local (or --worktree) only, cycle then unset.
            let key = self.var_key_for(&op, scope)?;
            let now = self.local_config(&key, worktree);
            let next = match now.as_deref() {
                None => list.first().copied(),
                Some(v) => list.iter().skip_while(|c| **c != v).nth(1).copied(),
            };
            self.set_scoped_config(&key, next, worktree)?;
            return done(format!("{key} = {}", next.unwrap_or("(unset)")));
        }
        match op {
            Op::GlobalBool(key, default) => {
                let next = match self.global_config(key).as_deref() {
                    None => Some("true"),
                    Some("true") => Some("false"),
                    _ => None,
                };
                self.set_global(key, next)?;
                done(format!(
                    "{key} = {}",
                    next.unwrap_or(&format!("(unset, {default})"))
                ))
            }
            Op::GlobalTool(key) => {
                let v = match at(0) {
                    "" => None,
                    v => Some(value(v)?),
                };
                self.set_global(key, v)?;
                done(format!("{key} = {}", v.unwrap_or("(unset)")))
            }
            Op::BranchPushRemote | Op::PushDefault => {
                // Choices are the remotes; read --local (or --worktree) only.
                let key = self.var_key_for(&op, scope)?;
                let remotes = self.remotes()?;
                let now = self.local_config(&key, worktree);
                let next = match now.as_deref() {
                    None => remotes.first().cloned(),
                    Some(v) => remotes.iter().skip_while(|r| *r != v).nth(1).cloned(),
                };
                self.set_scoped_config(&key, next.as_deref(), worktree)?;
                done(format!("{key} = {}", next.as_deref().unwrap_or("(unset)")))
            }
            Op::Description => {
                let b = match scope {
                    Some(s) => s.to_owned(),
                    None => self.current_branch()?,
                };
                Ok(Next::GitEditor(vec![
                    "branch".into(),
                    "--edit-description".into(),
                    "--".into(),
                    b,
                ]))
            }
            Op::Upstream => {
                let b = match scope {
                    Some(s) => s.to_owned(),
                    None => self.current_branch()?,
                };
                match at(0) {
                    "" => {
                        let _ = self.read(&["branch", "--unset-upstream", "--", &b]);
                        done(format!("Unset upstream of {b}"))
                    }
                    u => {
                        self.read(&[
                            "branch",
                            &format!("--set-upstream-to={}", value(u)?),
                            "--",
                            &b,
                        ])?;
                        done(format!("Upstream of {b} is {u}"))
                    }
                }
            }
            Op::RemoteUrl | Op::RemoteFetch | Op::RemotePushurl | Op::RemotePush => {
                let key = self.var_key_for(&op, scope)?;
                let raw = at(0);
                if raw.is_empty() {
                    self.set_scoped_config(&key, None, worktree)?;
                    return done(format!("{key} = (unset)"));
                }
                if raw.chars().any(char::is_control) {
                    return Err(format!("invalid value {raw:?}"));
                }
                let multi = matches!(op, Op::RemoteUrl | Op::RemotePushurl | Op::RemoteFetch);
                let expand_url = matches!(op, Op::RemoteUrl | Op::RemotePushurl);
                let vals: Vec<String> = if multi {
                    raw.split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|s| {
                            if expand_url && (s == "~" || s.starts_with("~/")) {
                                std::env::var("HOME")
                                    .map(|h| format!("{h}{}", &s[1..]))
                                    .unwrap_or_else(|_| s.to_owned())
                            } else {
                                s.to_owned()
                            }
                        })
                        .collect()
                } else {
                    vec![raw.to_owned()]
                };
                if vals.is_empty() {
                    self.set_scoped_config(&key, None, worktree)?;
                    return done(format!("{key} = (unset)"));
                }
                if vals.len() == 1 {
                    self.set_scoped_config(&key, Some(&vals[0]), worktree)?;
                    return done(format!("{key} = {}", vals[0]));
                }
                self.set_scoped_config(&key, None, worktree)?;
                let flag = if worktree { "--worktree" } else { "--local" };
                for v in &vals {
                    self.read(&["config", flag, "--add", "--", &key, v])?;
                }
                done(format!("{key} = {}", vals.join(", ")))
            }
            Op::OrphanStartFirst => {
                let first = at(0);
                let fallback =
                    super::options::string("magit-branch-read-upstream-first", Some("t"))
                        .as_deref()
                        == Some("fallback");
                if self.commitish(first).is_ok() {
                    let (def_name, sug) = self.suggestions_for(Some(first));
                    let prompt = match &def_name {
                        Some(d) => format!("Name for new orphan branch (default {d}){sug}: "),
                        None => format!("Name for new orphan branch{sug}: "),
                    };
                    return Ok(Next::Ask(
                        Question::Configure(Op::OrphanName(first.to_owned())),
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
                    return Ok(Next::Ask(
                        Question::Configure(Op::OrphanStart(new)),
                        vec![format!(
                            "Create and checkout orphan branch starting at (default {start_def}): "
                        )],
                        vec![start_def],
                    ));
                }
                Err(format!("Not a valid starting-point: {first}"))
            }
            Op::OrphanName(start) => self.do_orphan(at(0), &start),
            Op::OrphanStart(new) => self.do_orphan(&new, at(0)),
            Op::Orphan => self.do_orphan(at(0), at(1)),
            Op::Shelve => {
                let b = value(at(0))?;
                if self.current_branch().ok().as_deref() == Some(b) {
                    return Err("Cannot shelve the current branch".into());
                }
                let old = format!("refs/heads/{b}");
                self.read(&["show-ref", "--verify", "-q", &old])
                    .map_err(|_| format!("No branch {b}"))?;
                let date = String::from_utf8_lossy(&self.read(&[
                    "log",
                    "-1",
                    "--format=%cs",
                    &old,
                    "--",
                ])?)
                .trim()
                .to_owned();
                let new = format!("refs/shelved/{date}-{b}");
                self.read(&["update-ref", "-m", "shelve", &new, &old, ""])
                    .map_err(|_| format!("Shelved branch {} already exists", &new[13..]))?;
                self.rename_reflog(&old, &new)?;
                self.set_config(&format!("branch.{b}.pushRemote"), None)?;
                self.read(&["branch", "-D", "--", b])?;
                done(format!("Shelved {b} as {}", &new[13..]))
            }
            Op::DeleteShelved => {
                let raw = value(at(0))?;
                let s = raw.strip_prefix("refs/shelved/").unwrap_or(raw);
                let r = format!("refs/shelved/{s}");
                self.read(&["show-ref", "--verify", "-q", &r])
                    .map_err(|_| format!("No shelved branch {s}"))?;
                self.read(&["update-ref", "-d", &r])?;
                done(format!("Deleted shelved {s}"))
            }
            Op::Unshelve => {
                let raw = value(at(0))?;
                let s = raw.strip_prefix("refs/shelved/").unwrap_or(raw);
                let old = format!("refs/shelved/{s}");
                self.read(&["show-ref", "--verify", "-q", &old])
                    .map_err(|_| format!("No shelved branch {s}"))?;
                // A YYYY-MM-DD- prefix is dropped.
                let dated = s.len() > 11
                    && s.as_bytes()[..11].iter().enumerate().all(|(i, c)| match i {
                        4 | 7 | 10 => *c == b'-',
                        _ => c.is_ascii_digit(),
                    });
                let name = if dated { &s[11..] } else { s };
                let new = format!("refs/heads/{name}");
                self.read(&["update-ref", &new, &old, ""])
                    .map_err(|_| format!("Branch {name} already exists"))?;
                self.rename_reflog(&old, &new)?;
                self.read(&["update-ref", "-d", &old])?;
                done(format!("Unshelved {name}"))
            }
            Op::Unshallow => {
                let r = match scope {
                    Some(s) => s.to_owned(),
                    None => match self.this_remote() {
                        Ok(r) => r,
                        Err(_) => {
                            if self.remotes()?.is_empty() {
                                return Err("No remote".into());
                            }
                            let (prompts, defaults) =
                                self.remote_prompts(&super::remote::Op::UnshallowRemote)?;
                            return Ok(Next::Ask(
                                Question::Remote(super::remote::Op::UnshallowRemote),
                                prompts,
                                defaults,
                            ));
                        }
                    },
                };
                self.unshallow_remote(&r)
            }
            Op::UnshallowRefspec(r) => {
                if at(0) == "yes" {
                    self.set_scoped_config(
                        &format!("remote.{r}.fetch"),
                        Some(&format!("+refs/heads/*:refs/remotes/{r}/*")),
                        false,
                    )?;
                }
                Ok(Next::Git(vec![
                    "fetch".into(),
                    "--unshallow".into(),
                    "--".into(),
                    r,
                ]))
            }
            _ => Err("unexpected configure step".into()),
        }
    }
    fn do_orphan(&self, raw_branch: &str, raw_start: &str) -> Result<Next, String> {
        let b = self.new_branch(raw_branch)?;
        let start = self.commitish(raw_start)?;
        self.read(&["checkout", "--orphan", &b, &start, "--"])?;
        Ok(Next::Done(Ok(format!("Created orphan branch {b}"))))
    }
}
