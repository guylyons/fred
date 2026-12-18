//! magit-tag.el: create, release, delete and prune tags.
use super::branch::Next;
use super::repo::{After, GitInvocation, Repo};
use std::ffi::OsString;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Create,
    Release,
    Delete,
    /// Visual-region multi-tag delete (confirmed via `magit-confirm t`).
    DeleteMany(Vec<String>),
    Prune,
    /// Remote, tags only local, tags only remote: confirm local deletion.
    PruneLocal(String, Vec<String>, Vec<String>),
    /// Remote, tags only remote, count of local tags deleted, whether local delete failed.
    PruneRemote(String, Vec<String>, usize, bool),
}

/// magit-release-tag-regexp.
fn release_re() -> regex::Regex {
    regex::Regex::new(
        r"^((?:v(?:ersion)?|r(?:elease)?)[-_/]?)?([0-9]+(?:\.[0-9]+)*(?:-[a-zA-Z0-9-]+(?:\.[a-zA-Z0-9-]+)*)?)$",
    )
    .expect("valid release regexp")
}

/// version-to-list with magit-tag-version-regexp-alist; None if unparsable.
/// Dots separate; other non-digit runs map through the alist (a lone
/// separator is -4), and a single letter counts as its position (a = 1).
pub fn version_list(v: &str) -> Option<Vec<i64>> {
    let mut out = vec![];
    let mut chars = v.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() {
            let mut n = String::new();
            while let Some(&d) = chars.peek().filter(|d| d.is_ascii_digit()) {
                n.push(d);
                chars.next();
            }
            out.push(n.parse().ok()?);
        } else if c == '.' {
            chars.next();
        } else {
            let mut run = String::new();
            while let Some(&d) = chars.peek().filter(|d| !d.is_ascii_digit() && **d != '.') {
                run.push(d.to_ascii_lowercase());
                chars.next();
            }
            // Upstream magit-tag-version-regexp-alist allows at most one leading separator.
            let word = run.strip_prefix(['-', '_', '+', ' ']).unwrap_or(&run);
            out.push(match word {
                "" => -4,
                "snapshot" | "cvs" | "git" | "bzr" | "svn" | "hg" | "darcs" | "unknown" => -4,
                "alpha" => -3,
                "beta" => -2,
                "pre" | "rc" => -1,
                w if w.len() == 1 && w.as_bytes()[0].is_ascii_lowercase() => {
                    i64::from(w.as_bytes()[0] - b'a' + 1)
                }
                _ => return None,
            });
        }
    }
    Some(out)
}
fn version_cmp(a: &[i64], b: &[i64]) -> std::cmp::Ordering {
    let n = a.len().max(b.len());
    (0..n)
        .map(|i| a.get(i).unwrap_or(&0).cmp(b.get(i).unwrap_or(&0)))
        .find(|o| o.is_ne())
        .unwrap_or(std::cmp::Ordering::Equal)
}

fn annotating(args: &[String]) -> bool {
    args.iter()
        .any(|a| a == "--annotate" || a == "--sign" || a.starts_with("--local-user="))
}

fn fmt_prompt(label: &str, default: &str) -> String {
    if default.is_empty() {
        format!("{label}: ")
    } else {
        format!("{label} (default {default}): ")
    }
}

fn tag_preview(tags: &[String]) -> String {
    if tags.len() <= 5 {
        tags.join(", ")
    } else {
        format!("{}, …", tags[..5].join(", "))
    }
}

fn validated_tag_args(args: &[String]) -> Result<Vec<String>, String> {
    let mut out = Vec::with_capacity(args.len());
    for a in args {
        match a.as_str() {
            "--force" | "--edit" | "--annotate" | "--sign" => out.push(a.clone()),
            s if let Some(u) = s.strip_prefix("--local-user=") => {
                if u.trim().is_empty() || u.chars().any(char::is_control) {
                    return Err(format!("invalid signing key {u:?}"));
                }
                out.push(a.clone());
            }
            _ => return Err(format!("unsupported tag argument {a:?}")),
        }
    }
    Ok(out)
}

impl Repo {
    /// magit--list-releases: (version, tag, message), highest first.
    pub fn releases(&self) -> Vec<(String, String, String)> {
        let re = release_re();
        let Ok(out) = self.read(&["tag", "-n"]) else {
            return vec![];
        };
        let mut list: Vec<_> = String::from_utf8_lossy(&out)
            .lines()
            .filter_map(|line| {
                let (tag, msg) = line.split_once(' ')?;
                let ver = re.captures(tag)?.get(2)?.as_str().to_owned();
                Some((
                    version_list(&ver)?,
                    ver,
                    tag.to_owned(),
                    msg.trim_start().to_owned(),
                ))
            })
            .collect();
        list.sort_by(|a, b| version_cmp(&b.0, &a.0));
        list.into_iter().map(|(_, v, t, m)| (v, t, m)).collect()
    }
    fn tags(&self) -> Vec<String> {
        self.read(&["tag", "--list"])
            .map(|o| {
                String::from_utf8_lossy(&o)
                    .lines()
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }
    fn tag_name(&self, t: &str) -> Result<String, String> {
        if t.is_empty() || t.starts_with('-') || t.chars().any(char::is_control) {
            return Err(format!("invalid tag name {t:?}"));
        }
        self.read(&["check-ref-format", &format!("refs/tags/{t}")])
            .map_err(|_| format!("{t:?} is not a valid tag name"))?;
        Ok(t.to_owned())
    }

    pub fn tag_prompts(
        &self,
        op: &Op,
        _args: &[String],
        at_point: Option<String>,
    ) -> Result<(Vec<String>, Vec<String>), String> {
        let here = at_point
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| self.current_branch().unwrap_or_else(|_| "HEAD".into()));
        Ok(match op {
            Op::Create => (
                vec!["Create tag: ".to_owned(), fmt_prompt("Place tag on", &here)],
                vec![String::new(), here],
            ),
            Op::Release => {
                let releases = self.releases();
                let subject = self
                    .read(&["log", "-1", "--format=%s"])
                    .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                    .unwrap_or_default();
                let ver = subject
                    .strip_prefix("Release version ")
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned);
                match (releases.first(), ver) {
                    (None, ver) => {
                        let default = ver
                            .map(|v| {
                                if v.starts_with(|c: char| c.is_ascii_digit()) {
                                    format!("v{v}")
                                } else {
                                    v
                                }
                            })
                            .unwrap_or_default();
                        (
                            vec![fmt_prompt("Create first release tag", &default)],
                            vec![default],
                        )
                    }
                    // A tag named after the release commit needs no question.
                    (Some((_, ptag, _)), Some(v)) => {
                        let prefix = release_re()
                            .captures(ptag)
                            .and_then(|c| c.get(1))
                            .map_or("", |m| m.as_str())
                            .to_owned();
                        (vec![], vec![format!("{prefix}{v}")])
                    }
                    (Some((_, ptag, _)), None) => (
                        vec![format!("Create release tag (previous was {ptag}): ")],
                        vec![ptag.clone()],
                    ),
                }
            }
            Op::Delete => {
                let d = at_point.unwrap_or_default();
                (vec![fmt_prompt("Delete tag", &d)], vec![d])
            }
            Op::DeleteMany(tags) => {
                let q = match tags.as_slice() {
                    [] => return Err("No tags selected".into()),
                    [one] => format!("Delete tag {one}? (y or n) "),
                    many => format!(
                        "Delete {} tags ({})? (y or n) ",
                        many.len(),
                        tag_preview(many)
                    ),
                };
                (vec![q], vec![String::new()])
            }
            Op::Prune => {
                let remotes = self.remotes()?;
                let d = at_point
                    .filter(|r| remotes.contains(r))
                    .or_else(|| self.current_remote().ok().flatten())
                    .or_else(|| (remotes.len() == 1).then(|| remotes[0].clone()))
                    .unwrap_or_default();
                (vec![fmt_prompt("Prune tags using remote", &d)], vec![d])
            }
            _ => return Err("not a menu suffix".into()),
        })
    }

    /// Run one answered step; `a` holds answers with defaults applied.
    pub fn tag_step(&self, op: Op, a: &[String], args: &[String]) -> Result<Next, String> {
        let at = |i: usize| a.get(i).map(String::as_str).unwrap_or("");
        match op {
            Op::Create => {
                let name = self.tag_name(at(0))?;
                let rev = at(1);
                if rev.starts_with('-') || rev.is_empty() || rev.chars().any(char::is_control) {
                    return Err(format!("invalid revision {rev:?}"));
                }
                self.read(&["rev-parse", "--verify", "-q", "--end-of-options", rev])
                    .map_err(|_| format!("unknown revision {rev:?}"))?;
                let mut argv = vec!["tag".to_owned()];
                argv.extend(validated_tag_args(args)?);
                argv.extend(["--".to_owned(), name, rev.to_owned()]);
                Ok(Next::GitEditor(argv))
            }
            Op::Release => {
                let tag = self.tag_name(at(0))?;
                let releases = self.releases();
                let mut run_args = validated_tag_args(args)?;
                if releases.is_empty() && !run_args.iter().any(|x| x == "--edit") {
                    run_args.push("--edit".into());
                }
                let msg = if annotating(&run_args) {
                    // magit-tag-release: derive the message from the previous release.
                    let ver = release_re()
                        .captures(&tag)
                        .and_then(|c| c.get(2))
                        .map(|m| m.as_str().to_owned())
                        .unwrap_or_else(|| tag.clone());
                    let derived = match releases.first() {
                        Some((pver, _, pmsg)) if pmsg.contains(pver.as_str()) => {
                            pmsg.replacen(pver.as_str(), &ver, 1)
                        }
                        Some((_, ptag, pmsg)) if pmsg.contains(ptag.as_str()) => {
                            pmsg.replacen(ptag.as_str(), &tag, 1)
                        }
                        _ => {
                            let name = self
                                .root
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            // Emacs capitalize: each word initial upper, the rest lower.
                            let mut cap = String::new();
                            let mut start = true;
                            for ch in name.chars() {
                                if ch.is_alphanumeric() {
                                    cap.extend(if start {
                                        ch.to_uppercase().collect::<Vec<_>>()
                                    } else {
                                        ch.to_lowercase().collect()
                                    });
                                    start = false;
                                } else {
                                    cap.push(ch);
                                    start = true;
                                }
                            }
                            format!("{cap} {ver}")
                        }
                    };
                    Some(derived)
                } else {
                    None
                };
                let mut argv = vec!["tag".to_owned()];
                argv.extend(run_args);
                if let Some(m) = msg {
                    argv.extend(["-m".to_owned(), m]);
                }
                argv.extend(["--".to_owned(), tag]);
                Ok(Next::Invoke(GitInvocation {
                    expected_head: None,
                    repo: self.clone(),
                    args: argv.into_iter().map(OsString::from).collect(),
                    input: None,
                    draft: None,
                    draft_stamp: None,
                    editor: true,
                    env: vec![],
                    after: Some(After::ShowRefs("HEAD".into())),
                }))
            }
            Op::Delete => {
                let name = self.tag_name(at(0))?;
                self.read(&["tag", "-d", "--", &name]).map(|_| ())?;
                Ok(Next::Done(Ok(format!("Deleted tag {name}"))))
            }
            Op::DeleteMany(tags) => {
                if !matches!(at(0), "y" | "yes") {
                    return Ok(Next::Done(Err("Abort".into())));
                }
                if tags.is_empty() {
                    return Err("No tags selected".into());
                }
                let mut valid = Vec::with_capacity(tags.len());
                for t in &tags {
                    valid.push(self.tag_name(t)?);
                }
                let mut argv = vec!["tag", "-d", "--"];
                argv.extend(valid.iter().map(String::as_str));
                self.read(&argv).map(|_| ())?;
                Ok(Next::Done(Ok(if valid.len() == 1 {
                    format!("Deleted tag {}", valid[0])
                } else {
                    format!("Deleted {} tags", valid.len())
                })))
            }
            Op::Prune => {
                let remote = at(0);
                if !self.remotes()?.iter().any(|r| r == remote) {
                    return Err(format!("no remote named {remote:?}"));
                }
                let out = self.read_network(&["ls-remote", "--tags", "--refs", "--", remote])?;
                let rtags: Vec<String> = String::from_utf8_lossy(&out)
                    .lines()
                    .filter_map(|l| l.split_once("\trefs/tags/").map(|(_, t)| t.to_owned()))
                    .filter(|t| {
                        !t.is_empty()
                            && !t.contains(':')
                            && !t.chars().any(|c| c.is_control() || c.is_whitespace())
                    })
                    .collect();
                let tags = self.tags();
                let local: Vec<_> = tags
                    .iter()
                    .filter(|t| !rtags.contains(t))
                    .cloned()
                    .collect();
                let remote_only: Vec<_> = rtags
                    .iter()
                    .filter(|t| !tags.contains(t))
                    .cloned()
                    .collect();
                if local.is_empty() && remote_only.is_empty() {
                    return Ok(Next::Done(
                        Ok("Same tags exist locally and remotely".into()),
                    ));
                }
                self.prune_next(remote.to_owned(), local, remote_only, 0, false)
            }
            Op::PruneLocal(remote, local, remote_only) => {
                // Like magit-call-git, a partial failure still continues to the remote step.
                let confirmed = matches!(at(0), "y" | "yes");
                let (deleted, failed) = if confirmed {
                    let mut argv = vec!["tag", "-d", "--"];
                    argv.extend(local.iter().map(String::as_str));
                    match self.read(&argv) {
                        Ok(_) => (local.len(), false),
                        Err(_) => (0, true),
                    }
                } else {
                    (0, false)
                };
                let next = self.prune_next(remote, vec![], remote_only, deleted, failed)?;
                if failed && matches!(next, Next::Done(_)) {
                    return Ok(Next::Done(Err(
                        "Some local tags could not be deleted".into()
                    )));
                }
                Ok(next)
            }
            Op::PruneRemote(remote, remote_only, local_deleted, local_failed) => {
                if !matches!(at(0), "y" | "yes") {
                    if local_failed {
                        return Ok(Next::Done(Err(
                            "Some local tags could not be deleted; kept remote tags".into(),
                        )));
                    }
                    let msg = if local_deleted == 1 {
                        "Deleted 1 local tag; kept remote tags".into()
                    } else if local_deleted > 1 {
                        format!("Deleted {local_deleted} local tags; kept remote tags")
                    } else {
                        "Kept remote tags".into()
                    };
                    return Ok(Next::Done(Ok(msg)));
                }
                let mut argv = vec!["push".to_owned(), "--".to_owned(), remote];
                argv.extend(remote_only.iter().map(|t| format!(":refs/tags/{t}")));
                Ok(Next::Git(argv))
            }
        }
    }
    fn prune_next(
        &self,
        remote: String,
        local: Vec<String>,
        remote_only: Vec<String>,
        local_deleted: usize,
        local_failed: bool,
    ) -> Result<Next, String> {
        let what = |v: &[String], place: &str| match v {
            [one] => format!("Delete {one} {place}? (y or n) "),
            many => format!(
                "Delete {} tags {place} ({})? (y or n) ",
                many.len(),
                tag_preview(many)
            ),
        };
        if !local.is_empty() {
            return Ok(Next::Ask(
                super::Question::Tag(Op::PruneLocal(remote, local.clone(), remote_only), vec![]),
                vec![what(&local, "locally")],
                vec![String::new()],
            ));
        }
        if !remote_only.is_empty() {
            return Ok(Next::Ask(
                super::Question::Tag(
                    Op::PruneRemote(remote, remote_only.clone(), local_deleted, local_failed),
                    vec![],
                ),
                vec![what(&remote_only, "from remote")],
                vec![String::new()],
            ));
        }
        let msg = if local_deleted == 1 {
            "Deleted 1 local tag".into()
        } else if local_deleted > 1 {
            format!("Deleted {local_deleted} local tags")
        } else {
            "Pruned tags".into()
        };
        Ok(Next::Done(Ok(msg)))
    }
}
