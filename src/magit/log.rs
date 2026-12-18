//! magit-log.el: log buffers over revisions with git-log arguments.
use super::Kind;
use super::branch::Next;
use super::repo::{Repo, label};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Current,
    Head,
    Related,
    Other,
    LocalBranches,
    AllBranches,
    All,
    Reflog,
    MatchingBranches,
    MatchingTags,
    Merged,
    /// magit-shortlog-since / -range.
    ShortlogSince,
    ShortlogRange,
    /// magit-cherry: head, then upstream.
    Cherry,
}

/// One washed log line: graph prefix, then a commit or a continuation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub commit: Option<String>,
    /// The commit has refs (shown as labels).
    pub refs: bool,
    /// Raw ref names from `%D` (e.g. `HEAD -> main`, `origin/main`, `tag: v1`).
    pub ref_names: Vec<String>,
}

fn rev(v: &str) -> Result<&str, String> {
    if v.is_empty() || v.starts_with('-') || v.chars().any(char::is_control) {
        return Err(format!("invalid revision {v:?}"));
    }
    Ok(v)
}

/// The arguments git log receives: Fred draws the graph colors and refs itself.
pub fn git_args(args: &[String]) -> Result<Vec<String>, String> {
    git_args_for(args, true, false)
}

/// Variant of `git_args` aware of whether a single file is being logged (for
/// `--follow`) and whether Git supports `--graph-lane-limit=` (Git >= 2.55).
pub fn git_args_for(
    args: &[String],
    has_single_file: bool,
    allow_graph_lane_limit: bool,
) -> Result<Vec<String>, String> {
    let mut out = vec![];
    // magit-log-refresh-buffer drops --graph when --reverse is used.
    // magit-log-remove-graph-args: these drop --graph too.
    let drop_graph = args.iter().any(|a| a == "--reverse")
        || super::options::strings(
            "magit-log-remove-graph-args",
            &["--follow", "-G", "-S", "-L"],
        )
        .iter()
        .any(|g| {
            if g == "--follow" && !has_single_file {
                return false;
            }
            args.iter().any(|a| {
                let g = g.trim_end_matches('=');
                a == g
                    || (g.len() == 2 && a.starts_with(g))
                    || a.strip_prefix(g).is_some_and(|r| r.starts_with('='))
            })
        });
    // magit-log-show-signatures-limit: integer limit, or false/nil for unlimited.
    let sig_limit: Option<i64> = match super::options::value("magit-log-show-signatures-limit") {
        Some(toml::Value::Boolean(false)) => None,
        Some(toml::Value::Integer(n)) => Some(n),
        _ => Some(256),
    };
    let too_many = sig_limit.is_some_and(|max| limit(args).is_none_or(|n| n as i64 > max));
    for a in args {
        if a.chars().any(char::is_control) {
            return Err(format!("invalid log argument {a:?}"));
        }
        if let Some(n) = a.strip_prefix("-n") {
            let parsed = n
                .parse::<isize>()
                .map_err(|_| format!("invalid commit limit {n:?}"))?;
            // magit-log-set-commit-limit: <= 0 means unlimited (omit -n).
            if parsed <= 0 {
                continue;
            }
        }
        if let Some(v) = a.strip_prefix("--graph-lane-limit=") {
            if !v.trim().parse::<usize>().is_ok_and(|n| n >= 1) {
                return Err(format!("invalid graph lane limit {v:?}"));
            }
            if !allow_graph_lane_limit {
                continue;
            }
        }
        if let Some(order) = a.strip_prefix("++order=") {
            if matches!(order, "topo" | "author-date" | "date") {
                out.push(format!("--{order}-order"));
            }
            continue;
        }
        if !a.starts_with("-- ")
            && !matches!(
                a.as_str(),
                "--color" | "--decorate" | "++header" | "--follow"
            )
            && !(drop_graph && a == "--graph")
            && !(too_many && a == "--show-signature")
        {
            out.push(a.clone());
        }
    }
    Ok(out)
}

/// magit-log-get-commit-limit (0 or less means unlimited -> None).
pub fn limit(args: &[String]) -> Option<usize> {
    args.iter()
        .find_map(|a| a.strip_prefix("-n").and_then(|n| n.parse::<isize>().ok()))
        .filter(|n| *n > 0)
        .map(|n| n as usize)
}

/// Replace (or with None, drop) the commit limit.
pub fn with_limit(args: &[String], n: Option<usize>) -> Vec<String> {
    let mut out: Vec<String> = args
        .iter()
        .filter(|a| !a.starts_with("-n"))
        .cloned()
        .collect();
    if let Some(n) = n {
        out.push(format!("-n{n}"));
    }
    out
}

impl Repo {
    /// magit-get-previous-branch.
    fn previous(&self) -> Option<String> {
        let current = self.current_branch().ok();
        (1..=20).find_map(|i| {
            let out = self
                .read(&["rev-parse", "--abbrev-ref", &format!("@{{-{i}}}")])
                .ok()?;
            let b = String::from_utf8_lossy(&out).trim().to_owned();
            (!b.is_empty() && Some(&b) != current.as_ref()).then_some(b)
        })
    }
    fn abbrev(&self, rev: &str) -> Option<String> {
        let out = self.read(&["rev-parse", "--abbrev-ref", rev]).ok()?;
        Some(String::from_utf8_lossy(&out).trim().to_owned()).filter(|s| !s.is_empty())
    }
    /// magit-log-related's revisions.
    fn related(&self) -> Vec<String> {
        let mut head = None;
        let current = self.current_branch().ok().or_else(|| {
            let name = self
                .git_path("rebase-merge/head-name")
                .ok()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .map(|s| s.trim().trim_start_matches("refs/heads/").to_owned())
                .filter(|s| !s.is_empty());
            if name.is_some() {
                head = Some("HEAD".to_owned());
                name
            } else {
                self.previous()
            }
        });
        let Some(current) = current else {
            return vec!["HEAD".into()];
        };
        let target = self.abbrev(&format!("{current}@{{push}}"));
        let upstream = self.abbrev(&format!("{current}@{{upstream}}"));
        let upup = upstream
            .as_ref()
            .filter(|u| self.ok(&["show-ref", "--verify", "-q", &format!("refs/heads/{u}")]))
            .and_then(|u| self.abbrev(&format!("{u}@{{upstream}}")));
        let mut revs = vec![];
        for r in [Some(current), head, target, upstream, upup]
            .into_iter()
            .flatten()
        {
            if !revs.contains(&r) {
                revs.push(r);
            }
        }
        revs
    }
    pub fn log_prompts(&self, op: &Op, at_point: Option<String>) -> (Vec<String>, Vec<String>) {
        match op {
            Op::Other => {
                let d = at_point.or_else(|| self.previous()).unwrap_or_default();
                (vec![format!("Log rev,s (default {d}): ")], vec![d])
            }
            Op::MatchingBranches => (
                vec!["Type a pattern to pass to --branches: ".into()],
                vec![String::new()],
            ),
            Op::MatchingTags => (
                vec!["Type a pattern to pass to --tags: ".into()],
                vec![String::new()],
            ),
            Op::Merged => {
                let d = at_point.unwrap_or_default();
                let here = self.current_branch().unwrap_or_default();
                (
                    vec![
                        format!("Log merge of commit (default {d}): "),
                        format!("Merged into (default {here}): "),
                    ],
                    vec![d, here],
                )
            }
            Op::ShortlogSince => {
                // magit-get-current-tag.
                let d = self
                    .read(&["describe", "--tags", "--abbrev=0"])
                    .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                    .unwrap_or_default();
                (vec![format!("Shortlog since (default {d}): ")], vec![d])
            }
            Op::Cherry => {
                let head = self.current_branch().unwrap_or_else(|_| "HEAD".into());
                let upstream = self.upstream_of(&head).unwrap_or_default();
                (
                    vec![
                        format!("Cherry head (default {head}): "),
                        if upstream.is_empty() {
                            "Cherry upstream: ".into()
                        } else {
                            format!("Cherry upstream (default {upstream}): ")
                        },
                    ],
                    vec![head, upstream],
                )
            }
            Op::ShortlogRange => {
                let d = at_point.unwrap_or_default();
                (
                    vec![format!("Shortlog for revision or range (default {d}): ")],
                    vec![d],
                )
            }
            _ => (vec![], vec![]),
        }
    }
    /// The revisions to log, or a question to ask first.
    pub fn log_step(&self, op: Op, a: &[String], args: &[String]) -> Result<Next, String> {
        let at = |i: usize| a.get(i).map(String::as_str).unwrap_or("");
        let branch = self.current_branch().ok();
        let with_head = |mut v: Vec<String>| {
            if branch.is_none() {
                v.insert(0, "HEAD".into());
            }
            v
        };
        let revs = match op {
            Op::Current => vec![branch.clone().unwrap_or_else(|| "HEAD".into())],
            Op::Head => vec!["HEAD".into()],
            Op::Related => self.related(),
            Op::Other => at(0)
                .split([',', ' '])
                .filter(|r| !r.is_empty())
                .map(|r| rev(r).map(str::to_owned))
                .collect::<Result<Vec<_>, _>>()
                .and_then(|v| {
                    if v.is_empty() {
                        Err("No revision given".into())
                    } else {
                        Ok(v)
                    }
                })?,
            Op::LocalBranches => with_head(vec!["--branches".into()]),
            Op::AllBranches => with_head(vec!["--branches".into(), "--remotes".into()]),
            Op::All => vec!["--all".into()],
            Op::Reflog => vec!["--reflog".into()],
            Op::MatchingBranches | Op::MatchingTags => {
                let p = at(0);
                if p.is_empty() || p.chars().any(char::is_control) {
                    return Err("A pattern is required".into());
                }
                let kind = if op == Op::MatchingTags {
                    "tags"
                } else {
                    "branches"
                };
                vec!["HEAD".into(), format!("--{kind}={p}")]
            }
            Op::Merged => return self.log_merged(rev(at(0))?, rev(at(1))?, args),
            Op::ShortlogSince => {
                let r = rev(at(0))?;
                let range = if r.contains("..") {
                    r.to_owned()
                } else {
                    format!("{r}..")
                };
                return Ok(Next::View(Kind::Shortlog(range, args.to_vec())));
            }
            Op::Cherry => {
                let (head, upstream) = (rev(at(0))?, rev(at(1))?);
                for r in [head, upstream] {
                    self.read(&["rev-parse", "--verify", "-q", "--end-of-options", r])
                        .map_err(|_| format!("unknown revision {r:?}"))?;
                }
                return Ok(Next::View(Kind::Cherry(head.into(), upstream.into())));
            }
            Op::ShortlogRange => {
                return Ok(Next::View(Kind::Shortlog(
                    rev(at(0))?.to_owned(),
                    args.to_vec(),
                )));
            }
        };
        Ok(Next::View(Kind::Log(revs, args.to_vec())))
    }
    /// magit-log-merged without git-when-merged: the oldest first-parent
    /// commit of BRANCH that descends from COMMIT is the merge.
    fn log_merged(&self, commit: &str, branch: &str, args: &[String]) -> Result<Next, String> {
        let lines = |argv: &[&str]| -> Result<Vec<String>, String> {
            Ok(String::from_utf8_lossy(&self.read(argv)?)
                .lines()
                .map(str::to_owned)
                .collect())
        };
        let id = |r: &str| -> Result<String, String> {
            Ok(String::from_utf8_lossy(
                &self
                    .read(&[
                        "rev-parse",
                        "--verify",
                        "-q",
                        "--end-of-options",
                        &format!("{r}^{{commit}}"),
                    ])
                    .map_err(|_| format!("unknown revision {r:?}"))?,
            )
            .trim()
            .to_owned())
        };
        let (c, b) = (id(commit)?, id(branch)?);
        let first_parent = lines(&["rev-list", "--first-parent", &b])?;
        if first_parent.contains(&c) {
            // Commit is directly on this branch: show surrounding history.
            // magit-log-merged-commit-count.
            let half = super::options::int("magit-log-merged-commit-count", 20).max(2) as usize / 2;
            let ahead = lines(&["rev-list", "--first-parent", &format!("{c}..{b}")])?.len();
            let to = if ahead <= half {
                b.clone()
            } else {
                format!("{b}~{}", ahead - half)
            };
            let mut args = args.to_vec();
            if !args.iter().any(|a| a == "--first-parent") {
                args.insert(0, "--first-parent".into());
            }
            // If `c~half` does not exist (root or near-root commit), omit the lower bound
            // so the root commit itself is included in the window.
            let range = match id(&format!("{c}~{half}")) {
                Ok(from) => format!("{from}..{to}"),
                Err(_) => to,
            };
            return Ok(Next::View(Kind::Log(vec![range], args)));
        }
        let ancestry = lines(&["rev-list", "--ancestry-path", &format!("{c}..{b}")])?;
        let m = ancestry
            .iter()
            .rev()
            .find(|x| first_parent.contains(x))
            .ok_or_else(|| format!("Could not find when {commit} was merged into {branch}"))?;
        Ok(Next::View(Kind::Log(
            vec![format!("{m}^1..{m}")],
            args.to_vec(),
        )))
    }
    /// magit-insert-cherry-commits: (+ or -, commit, subject), newest first.
    pub fn cherry(
        &self,
        head: &str,
        upstream: &str,
    ) -> Result<Vec<(char, String, String)>, String> {
        let out = self.read(&["cherry", "-v", "--end-of-options", upstream, head])?;
        let mut v: Vec<_> = String::from_utf8_lossy(&out)
            .lines()
            .filter_map(|l| {
                let mut f = l.splitn(3, ' ');
                let sign = f.next()?.chars().next()?;
                Some((
                    sign,
                    f.next()?.to_owned(),
                    f.next().unwrap_or("").to_owned(),
                ))
            })
            .collect();
        v.reverse();
        Ok(v)
    }
    /// magit-git-shortlog.
    pub fn shortlog(&self, rev: &str, args: &[String]) -> Result<Vec<u8>, String> {
        for a in args {
            if a.chars().any(char::is_control) {
                return Err(format!("invalid shortlog argument {a:?}"));
            }
        }
        let mut argv = vec!["shortlog"];
        argv.extend(args.iter().map(String::as_str));
        argv.extend(["--end-of-options", rev, "--"]);
        self.read(&argv)
    }
    fn git_version_at_least(&self, want_maj: u32, want_min: u32) -> bool {
        let Ok(out) = self.read(&["--version"]) else {
            return false;
        };
        let text = String::from_utf8_lossy(&out);
        let ver = text
            .split_whitespace()
            .find(|w| w.chars().next().is_some_and(|c| c.is_ascii_digit()))
            .unwrap_or("");
        let mut parts = ver.split('.');
        let maj = parts
            .next()
            .and_then(|p| p.parse::<u32>().ok())
            .unwrap_or(0);
        let min = parts
            .next()
            .and_then(|p| p.parse::<u32>().ok())
            .unwrap_or(0);
        (maj, min) >= (want_maj, want_min)
    }
    /// magit-log-refresh-buffer: git log with the buffer's revisions and arguments.
    pub fn log_lines(
        &self,
        revs: &[String],
        args: &[String],
        files: &[std::path::PathBuf],
    ) -> Result<Vec<Line>, String> {
        if self.read(&["rev-parse", "--verify", "-q", "HEAD"]).is_err()
            && revs.iter().all(|r| r == "HEAD")
        {
            return Ok(vec![]);
        }
        let decorate = args.iter().any(|a| a == "--decorate");
        let mut argv: Vec<std::ffi::OsString> = vec![
            "log".into(),
            "--no-color".into(),
            "--format=%x1e%H%x1f%h%x1f%D%x1f%s".into(),
        ];
        // ++header: magit-log-revision-headers-format below each commit.
        if args.iter().any(|a| a == "++header") {
            let headers = super::options::string(
                "magit-log-revision-headers-format",
                Some("%+b%+N\nAuthor:    %aN <%aE>\nCommitter: %cN <%cE>"),
            )
            .unwrap_or_default()
            .replace('\n', "%n    ");
            argv[2] = format!("--format=%x1e%H%x1f%h%x1f%D%x1f%s%n    {headers}").into();
        }
        let extra_files: Vec<String> = args
            .iter()
            .filter_map(|a| a.strip_prefix("-- "))
            .flat_map(|rest| super::status::split_filter_paths(&self.root, rest))
            .collect();
        let has_l = args.iter().any(|a| a.starts_with("-L"));
        let total_files = files.len() + extra_files.len();
        let allow_lane_limit = args.iter().any(|a| a.starts_with("--graph-lane-limit="))
            && self.git_version_at_least(2, 55);
        let effective_git_args = git_args_for(args, total_files == 1, allow_lane_limit)?;
        argv.extend(effective_git_args.iter().map(Into::into));
        // --follow needs exactly one file (magit-log-buffer-file's) and no -L.
        if !has_l && total_files == 1 && args.iter().any(|a| a == "--follow") {
            argv.push("--follow".into());
        }
        let all_pure_revs = !revs.is_empty() && revs.iter().all(|r| !r.starts_with('-'));
        if all_pure_revs {
            argv.push("--end-of-options".into());
        }
        argv.extend(revs.iter().map(Into::into));
        // Git forbids mixing `-L` with pathspecs; only emit `-- <files>` when `-L` is absent.
        if !has_l {
            argv.push("--".into());
            for f in files {
                argv.push(super::repo::literal_pathspec(f));
            }
            for f in extra_files {
                argv.push(format!(":(literal){f}").into());
            }
        }
        let out = self.run(&argv, None)?;
        let limit = out.len().min(4 * 1024 * 1024);
        let text = String::from_utf8_lossy(&out[..limit]);
        // magit-log-wash-rev: without --stat/--patch/--show-signature/++header/-L the hash
        // leads and the graph follows, so graph-only lines are indented by the hash's width.
        // Check effective_git_args for --show-signature so suppressed signatures keep alignment.
        let align = !args.iter().any(|a| a == "++header")
            && !effective_git_args.iter().any(|a| {
                matches!(a.as_str(), "--stat" | "--patch" | "--show-signature")
                    || a.starts_with("-L")
            });
        let after = super::options::flag("magit-log-show-refname-after-summary", false);
        let mut width = 7;
        let mut count = 0;
        let mut lines: Vec<Line> = text
            .lines()
            .map(|line| {
                match line.split_once('\x1e').filter(|(_, rest)| {
                    // Only our format line: a full object id before the first field
                    // separator (patch text may contain \x1e too).
                    rest.split('\x1f').next().is_some_and(|id| {
                        matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit())
                    })
                }) {
                    Some((graph, rest)) => {
                        count += 1;
                        let f: Vec<&str> = rest.split('\x1f').collect();
                        let get = |i: usize| f.get(i).copied().unwrap_or("");
                        let (id, hash) = (get(0), get(1));
                        width = hash.len();
                        let raw_d = get(2);
                        let ref_names: Vec<String> = raw_d
                            .split(", ")
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .collect();
                        let refs = if decorate {
                            super::repo::ref_labels(raw_d)
                        } else {
                            String::new()
                        };
                        let subject = get(3);
                        let mut text = if align {
                            format!("{hash} {graph}")
                        } else {
                            format!("{graph}{hash} ")
                        };
                        if !refs.is_empty() && !after {
                            text.push_str(&refs);
                            text.push(' ');
                        }
                        text.push_str(subject);
                        if !refs.is_empty() && after {
                            text.push(' ');
                            text.push_str(&refs);
                        }
                        Line {
                            text: label(std::path::Path::new(&text)),
                            commit: Some(id.to_owned()).filter(|i| !i.is_empty()),
                            refs: !refs.is_empty(),
                            ref_names,
                        }
                    }
                    None => {
                        let text: String = line.chars().take(20_000).collect();
                        Line {
                            text: label(std::path::Path::new(&if align {
                                format!("{:w$}{text}", "", w = width + 1)
                            } else {
                                text
                            })),
                            commit: None,
                            refs: false,
                            ref_names: vec![],
                        }
                    }
                }
            })
            .collect();
        // magit-log-wash-log: a full page offers more.
        if super::log::limit(args).is_some_and(|n| n == count) {
            lines.push(Line {
                text: "Type + to show more history".into(),
                commit: None,
                refs: false,
                ref_names: vec![],
            });
        }
        Ok(lines)
    }
}

/// magit-log-reflog-re's refsub and magit-reflog-format-subject: the label
/// for a reflog subject ("commit (amend): msg" is "amend") and its message.
pub fn reflog_subject(subject: &str) -> (String, String) {
    let (refsub, message) = match ["merge ", "autosave ", "restart ", "rewritten "]
        .iter()
        .find(|p| subject.starts_with(**p))
    {
        Some(p) => (p.trim_end(), &subject[p.len()..]),
        None => match subject.split_once(": ") {
            Some((r, m)) => (r, m),
            None => return (String::new(), subject.to_owned()),
        },
    };
    // COMMAND [-OPTION...] [(TYPE)]
    let mut words = refsub.split(' ');
    let command = words.next().unwrap_or("");
    let rest: Vec<&str> = words.collect();
    let options: Vec<&str> = rest
        .iter()
        .copied()
        .filter(|w| w.starts_with('-'))
        .collect();
    let kind = rest
        .iter()
        .find_map(|w| w.strip_prefix('(').and_then(|w| w.strip_suffix(')')));
    let label = if command == "commit" {
        kind.unwrap_or(command).to_owned()
    } else {
        std::iter::once(command)
            .chain(options.iter().copied())
            .chain(kind)
            .collect::<Vec<_>>()
            .join(" ")
    };
    (label, message.to_owned())
}
