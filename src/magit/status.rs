//! magit-status.el headers and the log/stash sections of magit-status-sections-hook.
use super::Section;
use super::repo::{Commit, Repo, label};
use super::workflows::Stash;
use std::path::{Path, PathBuf};

/// A row with display text and optional commit hash to visit.
pub type BisectRow = (String, Option<String>);
/// A collapsible `git bisect log` item: command line and its `# ...` detail rows.
pub type BisectItem = (String, Vec<BisectRow>);
/// An in-progress section: section, heading, rows (text, commit to visit).
pub type SequenceSection = (Section, String, Vec<BisectRow>);
/// Everything in a status buffer besides file sections.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extra {
    pub headers: Vec<String>,
    pub stashes: Vec<Stash>,
    /// Log sections in hook order: section, heading, commits.
    pub logs: Vec<(Section, String, Vec<Commit>)>,
    /// In-progress sections (merge, rebase, am, sequencer, bisect): section,
    /// heading and rows (text, commit to visit).
    pub sequences: Vec<SequenceSection>,
    /// Parsed `git bisect log` items: (command heading, detail lines with optional commit hash).
    pub bisect_log: Vec<BisectItem>,
    /// Trailing bisect log commits (e.g. "# first bad commit: [HASH]").
    pub bisect_tail: Vec<BisectRow>,
    /// Optional status file sections when enabled in `magit-status-sections-hook`.
    pub tracked: Vec<PathBuf>,
    pub ignored: Vec<PathBuf>,
    pub assume_unchanged: Vec<PathBuf>,
    pub skip_worktree: Vec<PathBuf>,
    /// Dedicated recent commits when `magit-insert-recent-commits` is in the hook.
    pub recent_only: Vec<Commit>,
}

/// Default `magit-status-headers-hook` (magit-status.el:45-51).
pub const DEFAULT_HEADERS_HOOK: &[&str] = &[
    "magit-insert-error-header",
    "magit-insert-diff-filter-header",
    "magit-insert-head-branch-header",
    "magit-insert-upstream-branch-header",
    "magit-insert-push-branch-header",
    "magit-insert-tags-header",
];

/// Default `magit-status-sections-hook` (magit-status.el:69-85).
pub const DEFAULT_SECTIONS_HOOK: &[&str] = &[
    "magit-insert-status-headers",
    "magit-insert-merge-log",
    "magit-insert-rebase-sequence",
    "magit-insert-am-sequence",
    "magit-insert-sequencer-sequence",
    "magit-insert-bisect-output",
    "magit-insert-bisect-rest",
    "magit-insert-bisect-log",
    "magit-insert-untracked-files",
    "magit-insert-unstaged-changes",
    "magit-insert-staged-changes",
    "magit-insert-stashes",
    "magit-insert-unpushed-to-pushremote",
    "magit-insert-unpushed-to-upstream-or-recent",
    "magit-insert-unpulled-from-pushremote",
    "magit-insert-unpulled-from-upstream",
];

pub fn headers_hook() -> Vec<String> {
    super::options::strings("magit-status-headers-hook", DEFAULT_HEADERS_HOOK)
}

pub fn sections_hook() -> Vec<String> {
    super::options::strings("magit-status-sections-hook", DEFAULT_SECTIONS_HOOK)
}

/// magit-log-section-commit-count (false/nil -> 0).
fn recent() -> usize {
    match super::options::value("magit-log-section-commit-count") {
        Some(toml::Value::Boolean(false)) => 0,
        Some(toml::Value::Integer(n)) => n.max(0) as usize,
        _ => 10,
    }
}
/// magit-status buffer log arguments default to -n256.
pub const LIMIT: usize = 256;

fn header(keyword: &str, text: &str) -> String {
    format!("{keyword:<10}{text}")
}

impl Repo {
    pub(crate) fn summary(&self, rev: &str) -> Option<String> {
        let out = self
            .read(&["log", "-1", "--format=%s", "--end-of-options", rev, "--"])
            .ok()?;
        let s = String::from_utf8_lossy(&out).trim().to_owned();
        Some(if s.is_empty() {
            "(no commit message)".into()
        } else {
            label(Path::new(&s))
        })
    }
    fn verify(&self, rev: &str) -> bool {
        self.read(&["rev-parse", "--verify", "-q", "--end-of-options", rev])
            .is_ok()
    }
    fn short_ref(&self, rev: &str) -> Option<String> {
        let out = self
            // Internal revisions only ("HEAD", "BRANCH@{upstream}"); rev-parse
            // would echo --end-of-options here.
            .read(&["rev-parse", "--abbrev-ref", rev])
            .ok()?;
        Some(String::from_utf8_lossy(&out).trim().to_owned()).filter(|s| !s.is_empty())
    }
    fn git_dir_file(&self, name: &str) -> Option<String> {
        let p = self
            .read(&["rev-parse", "--path-format=absolute", "--git-path", name])
            .ok()?;
        std::fs::read_to_string(String::from_utf8_lossy(&p).trim()).ok()
    }
    /// "%h %s" of a revision, or None.
    fn summary_line(&self, rev: &str) -> Option<(String, String)> {
        let out = self
            .read(&[
                "log",
                "-1",
                "--no-walk",
                "--format=%H%x00%h %s",
                "--end-of-options",
                rev,
                "--",
            ])
            .ok()?;
        let s = String::from_utf8_lossy(&out);
        let (full, text) = s.trim_end().split_once('\0')?;
        Some((full.to_owned(), text.to_owned()))
    }
    /// magit-sequence-insert-sequence: the stopped commit, the done commits
    /// (newest first) and onto.
    fn sequence_rows(&self, stop: Option<&str>, onto: &str) -> Vec<(String, Option<String>)> {
        let mut rows = vec![];
        let head = self
            .read(&["rev-parse", "HEAD"])
            .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
            .unwrap_or_default();
        let done: Vec<(String, String)> = self
            .read(&[
                "log",
                "--format=%H%x00%h %s",
                &format!("{onto}..HEAD"),
                "--",
            ])
            .map(|o| {
                String::from_utf8_lossy(&o)
                    .lines()
                    .filter_map(|l| {
                        l.split_once('\0')
                            .map(|(a, b)| (a.to_owned(), b.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let stop = stop.and_then(|s| self.summary_line(s));
        if let Some((full, text)) = &stop
            && !done.iter().any(|(d, _)| d == full)
        {
            let unmerged = self
                .read(&["ls-files", "--unmerged"])
                .is_ok_and(|o| !o.is_empty());
            let modified = self.read(&["diff", "--quiet", "HEAD"]).is_err();
            let kind = if unmerged {
                "join"
            } else if modified {
                "work"
            } else {
                "gone"
            };
            rows.push((format!("{kind} {text}"), Some(full.clone())));
        }
        for (full, text) in &done {
            let kind = if stop.as_ref().is_some_and(|(s, _)| s == full) {
                if *full == head { "stop" } else { "like" }
            } else {
                "done"
            };
            rows.push((format!("{kind} {text}"), Some(full.clone())));
        }
        if let Some((full, text)) = self.summary_line(onto) {
            rows.push((format!("onto {text}"), Some(full)));
        }
        rows
    }
    /// magit-insert-merge-log, -rebase-sequence, -am-sequence,
    /// -sequencer-sequence and the bisect output, rest and log sections.
    fn sequence_sections(
        &self,
        bisect_log: &[BisectItem],
        bisect_tail: &[BisectRow],
    ) -> Vec<SequenceSection> {
        let mut out = vec![];
        let file = |n: &str| self.git_dir_file(n);
        // Merge in progress: the commits being merged.
        if let Some(heads) = file("MERGE_HEAD") {
            let heads: Vec<&str> = heads.split_whitespace().collect();
            let names: Vec<String> = heads
                .iter()
                .map(|h| {
                    self.read(&[
                        "name-rev",
                        "--name-only",
                        "--no-undefined",
                        "--refs=refs/heads/*",
                        h,
                    ])
                    .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                    .unwrap_or_else(|_| h[..h.len().min(7)].to_owned())
                })
                .collect();
            let mut log_args: Vec<&str> = vec!["log", "--format=%H%x00%h%x00%D%x00%s"];
            log_args.extend(heads.iter().copied());
            log_args.extend(["--not", "HEAD", "--"]);
            let rows = self
                .read(&log_args)
                .ok()
                .map(|o| {
                    String::from_utf8_lossy(&o)
                        .lines()
                        .filter_map(|l| {
                            let f: Vec<&str> = l.splitn(4, '\0').collect();
                            let [full, short, refs, subject] = f[..] else {
                                return None;
                            };
                            let refs = super::repo::ref_labels(refs);
                            let text = [short, refs.as_str(), subject]
                                .iter()
                                .filter(|p| !p.is_empty())
                                .copied()
                                .collect::<Vec<_>>()
                                .join(" ");
                            Some((text, Some(full.to_owned())))
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            out.push((
                Section::Merging,
                format!("Merging {} ({})", names.join(", "), rows.len()),
                rows,
            ));
        }
        // Rebase (merge backend) in progress.
        if let Some(onto) = file("rebase-merge/onto") {
            let onto = onto.trim().to_owned();
            let name = file("rebase-merge/head-name")
                .map(|n| n.trim().trim_start_matches("refs/heads/").to_owned())
                .unwrap_or_default();
            let onto_name = self
                .read(&[
                    "name-rev",
                    "--name-only",
                    "--no-undefined",
                    "--refs=refs/heads/*",
                    &onto,
                ])
                .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                .unwrap_or_else(|_| onto[..onto.len().min(7)].to_owned());
            let mut rows = vec![];
            // The remaining todo, last to be applied first, honoring core.commentChar.
            let cc = super::message::comment_char(Some(self));
            if let Some(todo) = file("rebase-merge/git-rebase-todo") {
                for line in todo
                    .lines()
                    .rev()
                    .filter(|l| !l.starts_with(cc) && !l.trim().is_empty())
                {
                    let mut words = line.split_whitespace();
                    let cmd = words.next().unwrap_or("");
                    let flag = words.next().filter(|w| matches!(*w, "-c" | "-C"));
                    let label_tail = if matches!(cmd, "merge" | "m") && flag.is_some() {
                        // merge -C <hash> <label> [# subject]
                        let _hash = words.next();
                        words.next().map(|l| format!(" {l}"))
                    } else {
                        None
                    };
                    let prefix = match flag {
                        Some(f) => format!("{cmd} {f}"),
                        None => cmd.to_owned(),
                    };
                    let commit =
                        super::rebase::line_commit(line).and_then(|hash| self.summary_line(hash));
                    match commit {
                        Some((full, text)) => rows.push((
                            format!("{prefix} {text}{}", label_tail.unwrap_or_default()),
                            Some(full),
                        )),
                        None => rows.push((line.to_owned(), None)),
                    }
                }
            }
            let stop = file("rebase-merge/stopped-sha").map(|s| s.trim().to_owned());
            rows.extend(self.sequence_rows(stop.as_deref(), &onto));
            out.push((
                Section::Sequence,
                format!("Rebasing {name} onto {onto_name}"),
                rows,
            ));
        } else if file("rebase-apply/applying").is_some() {
            // magit-insert-am-sequence.
            let next: usize = file("rebase-apply/next")
                .and_then(|n| n.trim().parse().ok())
                .unwrap_or(1);
            let last: usize = file("rebase-apply/last")
                .and_then(|n| n.trim().parse().ok())
                .unwrap_or(0);
            let mut rows = vec![];
            for i in (next..=last).rev() {
                let patch = file(&format!("rebase-apply/{i:04}")).unwrap_or_default();
                let subject = patch
                    .lines()
                    .find_map(|l| l.strip_prefix("Subject: "))
                    .unwrap_or("")
                    .trim_start_matches("[PATCH] ")
                    .to_owned();
                let oid = patch
                    .lines()
                    .next()
                    .and_then(|l| l.strip_prefix("From "))
                    .and_then(|l| l.split_whitespace().next())
                    .filter(|h| h.len() >= 7 && h.bytes().all(|b| b.is_ascii_hexdigit()))
                    .and_then(|h| self.summary_line(h).map(|(full, _)| full));
                let kind = if i == next { "stop" } else { "pick" };
                rows.push((format!("{kind} {i:04} {subject}"), oid));
            }
            rows.extend(self.sequence_rows(None, "ORIG_HEAD"));
            out.push((Section::Sequence, "Applying patches".into(), rows));
        } else if let Some(onto) = file("rebase-apply/onto") {
            let onto = onto.trim().to_owned();
            let name = file("rebase-apply/head-name")
                .map(|n| n.trim().trim_start_matches("refs/heads/").to_owned())
                .unwrap_or_default();
            let onto_name = self
                .read(&[
                    "name-rev",
                    "--name-only",
                    "--no-undefined",
                    "--refs=refs/heads/*",
                    &onto,
                ])
                .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                .unwrap_or_else(|_| onto[..onto.len().min(7)].to_owned());
            let stop = file("rebase-apply/original-commit").map(|s| s.trim().to_owned());
            let rewritten: std::collections::HashSet<String> = file("rebase-apply/rewritten")
                .unwrap_or_default()
                .lines()
                .filter_map(|l| l.split_whitespace().next().map(str::to_owned))
                .collect();
            let mut rows = vec![];
            let next: usize = file("rebase-apply/next")
                .and_then(|n| n.trim().parse().ok())
                .unwrap_or(1);
            let last: usize = file("rebase-apply/last")
                .and_then(|n| n.trim().parse().ok())
                .unwrap_or(0);
            for i in ((next + 1)..=last).rev() {
                let patch = file(&format!("rebase-apply/{i:04}")).unwrap_or_default();
                let subject = patch
                    .lines()
                    .find_map(|l| l.strip_prefix("Subject: "))
                    .unwrap_or("")
                    .trim_start_matches("[PATCH] ")
                    .to_owned();
                let raw_oid = patch
                    .lines()
                    .next()
                    .and_then(|l| l.strip_prefix("From "))
                    .and_then(|l| l.split_whitespace().next());
                if raw_oid.is_some_and(|h| rewritten.contains(h)) {
                    continue;
                }
                let resolved = raw_oid.and_then(|h| self.summary_line(h));
                match resolved {
                    Some((full, summary)) => rows.push((format!("pick {summary}"), Some(full))),
                    None => rows.push((format!("pick {i:04} {subject}"), None)),
                }
            }
            rows.extend(self.sequence_rows(stop.as_deref(), &onto));
            out.push((
                Section::Sequence,
                format!("Rebasing {name} onto {onto_name}"),
                rows,
            ));
        }
        // Cherry-pick or revert sequence (including --no-commit fallback via sequencer/todo).
        let seq_todo = file("sequencer/todo");
        let todo_kind = seq_todo
            .as_deref()
            .and_then(|t| t.split_whitespace().next())
            .and_then(|w| match w {
                "pick" | "p" => Some(true),
                "revert" => Some(false),
                _ => None,
            });
        let picking = file("CHERRY_PICK_HEAD").is_some()
            || (file("REVERT_HEAD").is_none() && todo_kind == Some(true));
        let reverting = file("REVERT_HEAD").is_some()
            || (file("CHERRY_PICK_HEAD").is_none() && todo_kind == Some(false));
        if picking || reverting {
            let mut rows = vec![];
            if let Some(todo) = seq_todo {
                let skip_first = usize::from(
                    file("CHERRY_PICK_HEAD").is_some() || file("REVERT_HEAD").is_some(),
                );
                for line in todo
                    .lines()
                    .skip(skip_first)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                {
                    let mut w = line.splitn(3, ' ');
                    let (cmd, hash) = (w.next().unwrap_or(""), w.next().unwrap_or(""));
                    if matches!(cmd, "pick" | "p" | "revert") {
                        rows.push((line.to_owned(), self.summary_line(hash).map(|(f, _)| f)));
                    }
                }
            }
            let stop = file(if picking {
                "CHERRY_PICK_HEAD"
            } else {
                "REVERT_HEAD"
            })
            .map(|s| s.trim().to_owned());
            let onto = file("sequencer/head")
                .map(|s| s.trim().to_owned())
                .unwrap_or_else(|| "HEAD".into());
            rows.extend(self.sequence_rows(stop.as_deref(), &onto));
            out.push((
                Section::Sequence,
                if picking {
                    "Cherry Picking"
                } else {
                    "Reverting"
                }
                .into(),
                rows,
            ));
        }
        // Bisecting: output, the rest to test, and the log.
        if file("BISECT_LOG").is_some() {
            // magit-insert-bisect-output.
            let mut lines: Vec<String> = match file("BISECT_CMD_OUTPUT") {
                Some(o) => o.lines().map(str::to_owned).collect(),
                None => [
                    "Bisecting: (no saved bisect output)",
                    "It appears you have invoked \"git bisect\" from a shell.",
                    "There is nothing wrong with that, we just cannot display",
                    "anything useful here.  Consult the shell output instead.",
                ]
                .map(String::from)
                .to_vec(),
            };
            let done = lines
                .iter()
                .position(|l| l.ends_with(" is the first bad commit"));
            let heading = match done {
                Some(k) => lines.remove(k),
                None if !lines.is_empty() => lines.remove(0),
                None => String::new(),
            };
            out.push((
                Section::BisectOutput,
                heading,
                lines.into_iter().map(|l| (l, None)).collect(),
            ));
            // magit-insert-bisect-rest: git bisect visualize as a log.
            let goods: Vec<String> = self
                .read(&["for-each-ref", "--format=%(refname)", "refs/bisect/good-*"])
                .map(|o| {
                    String::from_utf8_lossy(&o)
                        .lines()
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let mut revs = vec!["refs/bisect/bad".to_owned(), "--not".to_owned()];
            revs.extend(goods);
            let mut args = vec!["--decorate".to_owned()];
            if super::options::flag("magit-bisect-show-graph", true) {
                args.push("--graph".into());
            }
            let rest: Vec<(String, Option<String>)> = self
                .log_lines(&revs, &args, &[])
                .map(|lines| lines.into_iter().map(|l| (l.text, l.commit)).collect())
                .unwrap_or_default();
            let n = rest.iter().filter(|r| r.1.is_some()).count();
            out.push((Section::BisectRest, format!("Bisect Rest ({n})"), rest));
            // magit-wash-bisect-log: rendered from extra.bisect_log in View::rebuild;
            // keep command rows here for callers inspecting Extra::sequences directly.
            let mut log_rows: Vec<(String, Option<String>)> = bisect_log
                .iter()
                .map(|(cmd, _)| (cmd.clone(), None))
                .collect();
            log_rows.extend(bisect_tail.iter().cloned());
            out.push((
                Section::BisectLog,
                format!("Bisect Log ({})", bisect_log.len()),
                log_rows,
            ));
        }
        out
    }
    /// Parsed `git bisect log` items for collapsible BisectLog sections.
    pub fn bisect_log_items(&self) -> (Vec<BisectItem>, Vec<BisectRow>) {
        let mut items = vec![];
        let mut tail = vec![];
        if !self.git_path("BISECT_LOG").is_ok_and(|p| p.is_file()) {
            return (items, tail);
        }
        let Ok(o) = self.read(&["bisect", "log"]) else {
            return (items, tail);
        };
        let mut pending: Vec<(String, Option<String>)> = vec![];
        for l in String::from_utf8_lossy(&o).lines() {
            if l.starts_with("# status:") {
                continue;
            }
            if l.starts_with("git bisect ") {
                items.push((l.to_owned(), std::mem::take(&mut pending)));
            } else if let Some(rest) = l.strip_prefix("# first bad commit: [") {
                let hash = rest.split(']').next().unwrap_or("");
                tail.push((
                    format!("{hash} is the first bad commit"),
                    Some(hash.to_owned()),
                ));
            } else if let Some(rest) = l.strip_prefix("# ") {
                let hash = rest
                    .split_once('[')
                    .and_then(|(_, r)| r.split_once(']'))
                    .map(|(h, _)| h.to_owned())
                    .filter(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()));
                pending.push((l.to_owned(), hash));
            }
        }
        (items, tail)
    }
    /// Commits of a range for a status section (`git log RANGE`).
    pub fn log_range(&self, range: &str, limit: Option<usize>) -> Vec<Commit> {
        self.log_range_with_args(range, limit, &[])
    }
    /// Commits of a range with `magit-buffer-log-args` (magit-log.el:2052-2085).
    pub fn log_range_with_args(
        &self,
        range: &str,
        default_limit: Option<usize>,
        log_args: &[String],
    ) -> Vec<Commit> {
        self.log_range_inner(range, default_limit, false, log_args)
    }
    fn log_range_inner(
        &self,
        range: &str,
        limit: Option<usize>,
        force_limit: bool,
        log_args: &[String],
    ) -> Vec<Commit> {
        let mut owned: Vec<String> = vec![
            "log".into(),
            "--format=%H%x00%s%x00%an%x00%ad%x00%D%x00".into(),
            "--date=short".into(),
        ];
        let mut has_n = false;
        let mut files: Vec<String> = vec![];
        let decorate = log_args.is_empty() || log_args.iter().any(|a| a == "--decorate");
        for arg in log_args {
            if let Some(rest) = arg.strip_prefix("-- ") {
                files.extend(split_filter_paths(&self.root, rest));
                continue;
            }
            if arg.starts_with("-n") || arg.starts_with("--max-count=") {
                if !force_limit {
                    let n = arg
                        .strip_prefix("-n")
                        .or_else(|| arg.strip_prefix("--max-count="))
                        .and_then(|v| v.parse::<isize>().ok());
                    has_n = true;
                    if !n.is_some_and(|v| v <= 0) {
                        owned.push(arg.clone());
                    }
                }
                continue;
            }
            if matches!(
                arg.as_str(),
                "--graph"
                    | "--stat"
                    | "-p"
                    | "--patch"
                    | "--decorate"
                    | "--color"
                    | "++header"
                    | "++order=topo"
            ) {
                if arg == "++order=topo" {
                    owned.push("--topo-order".into());
                }
                continue;
            }
            if let Some(order) = arg.strip_prefix("++order=") {
                owned.push(format!("--{order}-order"));
                continue;
            }
            if !arg.starts_with("++") {
                owned.push(arg.clone());
            }
        }
        if !has_n && let Some(n) = limit {
            owned.push(format!("-{n}"));
        }
        owned.push("--end-of-options".into());
        owned.push(range.to_owned());
        owned.push("--".into());
        for f in files {
            owned.push(format!(":(literal){f}"));
        }
        let args: Vec<&str> = owned.iter().map(String::as_str).collect();
        let Ok(bytes) = self.read(&args) else {
            return vec![];
        };
        let fields: Vec<_> = bytes.split(|b| *b == 0).collect();
        fields
            .chunks(5)
            .filter(|c| c.len() == 5)
            .map(|c| Commit {
                id: String::from_utf8_lossy(c[0]).trim().to_owned(),
                subject: String::from_utf8_lossy(c[1]).into(),
                author: String::from_utf8_lossy(c[2]).into(),
                date: String::from_utf8_lossy(c[3]).into(),
                refs: if decorate {
                    super::repo::ref_labels(&String::from_utf8_lossy(c[4]))
                } else {
                    String::new()
                },
            })
            .filter(|c| !c.id.is_empty())
            .collect()
    }

    fn short_hash(&self, rev: &str) -> Option<String> {
        self.read(&[
            "rev-parse",
            "--short",
            "--verify",
            "-q",
            "--end-of-options",
            rev,
        ])
        .ok()
        .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
        .filter(|s| !s.is_empty())
    }

    fn ls_files(&self, extra_args: &[&str], filters: &[&str]) -> Vec<Vec<u8>> {
        let mut argv: Vec<String> = vec!["ls-files".into(), "-z".into()];
        argv.extend(extra_args.iter().map(|s| (*s).to_owned()));
        argv.push("--".into());
        for f in filters {
            argv.push(format!(":(literal){f}"));
        }
        let refs: Vec<&str> = argv.iter().map(String::as_str).collect();
        let Ok(out) = self.read(&refs) else {
            return vec![];
        };
        out.split(|b| *b == 0)
            .filter(|rec| !rec.is_empty())
            .map(|rec| rec.to_vec())
            .collect()
    }

    /// magit-status-headers-hook: configurable header list, honoring
    /// `magit-status-show-hashes-in-headers`, `magit-this-error`, and diff filters.
    fn status_headers(
        &self,
        branch: Option<&str>,
        diff_args: &[String],
        last_error: Option<&str>,
    ) -> Vec<String> {
        let born = self.verify("HEAD");
        if !born {
            return vec!["In the beginning there was darkness".into()];
        }
        let show_hash = super::options::flag("magit-status-show-hashes-in-headers", false);
        let mut out = vec![];
        for func in headers_hook() {
            match func.as_str() {
                "magit-insert-error-header" => {
                    if let Some(err) = last_error.filter(|e| !e.is_empty()) {
                        let hint = if super::options::flag("magit-show-process-buffer-hint", true) {
                            "  [Type ` for details]"
                        } else {
                            ""
                        };
                        out.push(header(
                            "GitError!",
                            &format!("{}{hint}", label(Path::new(err))),
                        ));
                    }
                }
                "magit-insert-diff-filter-header" => {
                    let files: Vec<String> = diff_args
                        .iter()
                        .filter_map(|a| a.strip_prefix("-- "))
                        .flat_map(|rest| split_filter_paths(&self.root, rest))
                        .collect();
                    let ignore_modules = diff_args
                        .iter()
                        .find_map(|a| {
                            if a == "--ignore-submodules" {
                                Some("--ignore-submodules".to_owned())
                            } else {
                                a.strip_prefix("--ignore-submodules=")
                                    .filter(|v| *v != "none")
                                    .map(|v| format!("--ignore-submodules={v}"))
                            }
                        })
                        .or_else(|| {
                            // Upstream magit-ignore-submodules-p: fall back to
                            // diff.ignoreSubmodules even when --ignore-submodules=none is default.
                            self.config("diff.ignoreSubmodules")
                                .filter(|v| !v.is_empty() && v != "none")
                                .map(|v| format!("diff.ignoreSubmodules={v}"))
                        });
                    if ignore_modules.is_some() || !files.is_empty() {
                        let mut parts = String::new();
                        if let Some(im) = &ignore_modules {
                            parts.push_str(im);
                            if !files.is_empty() {
                                parts.push_str(" -- ");
                            }
                        }
                        if !files.is_empty() {
                            parts.push_str(&files.join(" "));
                        }
                        out.push(header(
                            "Filter!",
                            &format!("{parts} [D to change, H for help]"),
                        ));
                    }
                }
                "magit-insert-head-branch-header" => {
                    let line = match branch {
                        Some(b) => {
                            let h = show_hash
                                .then(|| self.short_hash("HEAD"))
                                .flatten()
                                .map(|h| format!("{h} "))
                                .unwrap_or_default();
                            header(
                                "Head:",
                                &format!(
                                    "{h}{} {}",
                                    label(Path::new(b)),
                                    self.summary("HEAD").unwrap_or_default()
                                ),
                            )
                        }
                        None => {
                            let hash = self.short_hash("HEAD").unwrap_or_default();
                            header(
                                "Head:",
                                &format!("{hash} {}", self.summary("HEAD").unwrap_or_default()),
                            )
                        }
                    };
                    out.push(line);
                }
                "magit-insert-upstream-branch-header" => {
                    let Some(branch) = branch else { continue };
                    let remote = self.config(&format!("branch.{branch}.remote"));
                    let merge = self.config(&format!("branch.{branch}.merge"));
                    if remote.is_some() || merge.is_some() {
                        let rebase =
                            match self.config(&format!("branch.{branch}.rebase")).as_deref() {
                                Some("true") => true,
                                Some("false") => false,
                                _ => self
                                    .read(&["config", "--bool", "--get", "pull.rebase"])
                                    .is_ok_and(|o| o.starts_with(b"true")),
                            };
                        let keyword = if rebase { "Rebase:" } else { "Merge:" };
                        let remotes = self.remotes().unwrap_or_default();
                        let upstream = self
                            .verify(&format!("{branch}@{{upstream}}"))
                            .then(|| self.short_ref(&format!("{branch}@{{upstream}}")))
                            .flatten();
                        let unnamed = |r: &str| {
                            r.starts_with('/')
                                || r.starts_with("./")
                                || r.starts_with("../")
                                || r.contains([':', '@'])
                        };
                        let text = match (&upstream, &remote, &merge) {
                            (Some(u), _, _) => {
                                let h = show_hash
                                    .then(|| self.short_hash(u))
                                    .flatten()
                                    .map(|h| format!("{h} "))
                                    .unwrap_or_default();
                                format!(
                                    "{h}{} {}",
                                    label(Path::new(u)),
                                    self.summary(u).unwrap_or_default()
                                )
                            }
                            (None, Some(r), Some(m)) if unnamed(r) && m.starts_with("refs/") => {
                                format!("{} from {}", label(Path::new(m)), label(Path::new(r)))
                            }
                            (None, Some(r), Some(m))
                                if (r == "." || remotes.contains(r)) && m.starts_with("refs/") =>
                            {
                                if r == "." {
                                    format!("{} does not exist", label(Path::new(m)))
                                } else {
                                    format!(
                                        "{} does not exist on {}",
                                        label(Path::new(m)),
                                        label(Path::new(r))
                                    )
                                }
                            }
                            _ => "invalid upstream configuration".into(),
                        };
                        out.push(header(keyword, &text));
                    }
                }
                "magit-insert-push-branch-header" => {
                    let Some(branch) = branch else { continue };
                    let push = self
                        .config(&format!("branch.{branch}.pushRemote"))
                        .or_else(|| self.config("remote.pushDefault"));
                    if let Some(remote) = push {
                        let target = format!("{remote}/{branch}");
                        let full_ref = format!("refs/remotes/{target}");
                        let text = if self.verify(&full_ref) {
                            let h = show_hash
                                .then(|| self.short_hash(&full_ref))
                                .flatten()
                                .map(|h| format!("{h} "))
                                .unwrap_or_default();
                            format!(
                                "{h}{} {}",
                                label(Path::new(&target)),
                                self.summary(&full_ref).unwrap_or_default()
                            )
                        } else if self.remotes().unwrap_or_default().contains(&remote) {
                            format!("{} does not exist", label(Path::new(&target)))
                        } else {
                            format!("{} remote does not exist", label(Path::new(&remote)))
                        };
                        out.push(header("Push:", &text));
                    }
                }
                "magit-insert-tags-header" => {
                    let this = self
                        .read(&["describe", "--long", "--tags", "HEAD"])
                        .ok()
                        .and_then(|o| {
                            let s = String::from_utf8_lossy(&o).trim().to_owned();
                            let (rest, _hash) = s.rsplit_once('-')?;
                            let (tag, count) = rest.rsplit_once('-')?;
                            Some((tag.to_owned(), count.parse::<usize>().unwrap_or(0)))
                        });
                    let next = self
                        .read(&["describe", "--contains", "HEAD"])
                        .ok()
                        .and_then(|o| {
                            let s = String::from_utf8_lossy(&o).trim().to_owned();
                            let tag = s.split(['~', '^']).next()?.to_owned();
                            if this.as_ref().is_some_and(|(t, _)| *t == tag) {
                                return None;
                            }
                            let count = self
                                .read(&["rev-list", "--count", &format!("HEAD..{tag}"), "--"])
                                .ok()
                                .and_then(|o| String::from_utf8_lossy(&o).trim().parse().ok())
                                .unwrap_or(0usize);
                            Some((tag, count))
                        });
                    let fmt = |(t, n): &(String, usize)| {
                        if *n > 0 {
                            format!("{} ({n})", label(Path::new(t)))
                        } else {
                            label(Path::new(t))
                        }
                    };
                    match (&this, &next) {
                        (Some(a), Some(b)) => {
                            out.push(header("Tags:", &format!("{}, {}", fmt(a), fmt(b))))
                        }
                        (Some(a), None) | (None, Some(a)) => out.push(header("Tag:", &fmt(a))),
                        (None, None) => (),
                    }
                }
                "magit-insert-user-header" => {
                    if let (Some(name), Some(email)) =
                        (self.config("user.name"), self.config("user.email"))
                    {
                        out.push(header(
                            "User:",
                            &format!("{} <{}>", label(Path::new(&name)), label(Path::new(&email))),
                        ));
                    }
                }
                "magit-insert-repo-header" => {
                    let display = std::env::var_os("HOME")
                        .map(PathBuf::from)
                        .and_then(|home| {
                            let canon = home.canonicalize().unwrap_or_else(|_| home.clone());
                            self.root
                                .strip_prefix(&canon)
                                .or_else(|_| self.root.strip_prefix(&home))
                                .ok()
                                .map(|rel| format!("~/{}", rel.display()))
                        })
                        .unwrap_or_else(|| self.root.display().to_string());
                    out.push(header("Repo:", &label(Path::new(&display))));
                }
                "magit-insert-remote-header" => {
                    // Upstream magit-get-some-remote: branch remote (excluding "."),
                    // else magit.primaryRemote, else "upstream", else "origin",
                    // else first remote alphabetically.
                    let remote = branch
                        .and_then(|b| self.config(&format!("branch.{b}.remote")))
                        .filter(|r| r != ".")
                        .or_else(|| {
                            let mut remotes = self.remotes().unwrap_or_default();
                            remotes.sort();
                            if let Some(primary) = self.config("magit.primaryRemote")
                                && remotes.iter().any(|r| r == &primary)
                            {
                                return Some(primary);
                            }
                            for preferred in ["upstream", "origin"] {
                                if remotes.iter().any(|r| r == preferred) {
                                    return Some(preferred.to_owned());
                                }
                            }
                            remotes.into_iter().next()
                        });
                    if let Some(name) = remote
                        && let Some(url) = self.config(&format!("remote.{name}.url"))
                    {
                        out.push(header(
                            "Remote:",
                            &format!("{} {}", label(Path::new(&name)), label(Path::new(&url))),
                        ));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// magit-status-sections-hook after the file sections.
    pub fn status_extra(&self) -> Extra {
        let defaults = super::View::default_status_diff_args();
        let log_defaults = super::View::default_status_log_args();
        self.status_extra_with(&defaults, &log_defaults, None)
    }

    /// Like `status_extra`, applying status buffer `diff_args` (filters),
    /// `log_args`, and `last_error` (`magit-this-error`).
    pub fn status_extra_with(
        &self,
        diff_args: &[String],
        log_args: &[String],
        last_error: Option<&str>,
    ) -> Extra {
        let hook = sections_hook();
        let has_hook = |name: &str| hook.iter().any(|h| h == name);
        let filter_owned: Vec<String> = diff_args
            .iter()
            .filter_map(|a| a.strip_prefix("-- "))
            .flat_map(|rest| split_filter_paths(&self.root, rest))
            .collect();
        let filters: Vec<&str> = filter_owned.iter().map(String::as_str).collect();
        let branch = self.current_branch().ok();
        let mut stashes = Vec::new();
        if let Some(auto) = self.autostash() {
            stashes.push(auto);
        }
        stashes.extend(self.stashes().unwrap_or_default());
        let (bisect_log, bisect_tail) = self.bisect_log_items();
        let tracked = if has_hook("magit-insert-tracked-files") {
            self.ls_files(&[], &filters)
                .into_iter()
                .map(|b| PathBuf::from(String::from_utf8_lossy(&b).into_owned()))
                .collect()
        } else {
            vec![]
        };
        let ignored = if has_hook("magit-insert-ignored-files") {
            self.ls_files(
                &["--others", "--ignored", "--exclude-standard", "--directory"],
                &filters,
            )
            .into_iter()
            .map(|b| PathBuf::from(String::from_utf8_lossy(&b).into_owned()))
            .collect()
        } else {
            vec![]
        };
        let assume_unchanged = if has_hook("magit-insert-assume-unchanged-files") {
            self.ls_files(&["-v"], &filters)
                .into_iter()
                .filter(|b| {
                    b.len() > 2
                        && matches!(b[0], b'h' | b's' | b'm' | b'r' | b'c' | b'k')
                        && b[1] == b' '
                })
                .map(|b| PathBuf::from(String::from_utf8_lossy(&b[2..]).into_owned()))
                .collect()
        } else {
            vec![]
        };
        let skip_worktree = if has_hook("magit-insert-skip-worktree-files") {
            self.ls_files(&["-t"], &filters)
                .into_iter()
                .filter(|b| b.len() > 2 && b[0] == b'S' && b[1] == b' ')
                .map(|b| PathBuf::from(String::from_utf8_lossy(&b[2..]).into_owned()))
                .collect()
        } else {
            vec![]
        };
        let mut extra = Extra {
            headers: self.status_headers(branch.as_deref(), diff_args, last_error),
            stashes,
            logs: vec![],
            sequences: vec![],
            bisect_log,
            bisect_tail,
            tracked,
            ignored,
            assume_unchanged,
            skip_worktree,
            recent_only: vec![],
        };
        extra.sequences = self.sequence_sections(&extra.bisect_log, &extra.bisect_tail);
        if !self.verify("HEAD") {
            return extra;
        }
        if has_hook("magit-insert-recent-commits") {
            extra.recent_only = self.log_range_inner("HEAD", Some(recent()), true, log_args);
        }
        let upstream = branch
            .as_ref()
            .filter(|b| self.verify(&format!("{b}@{{upstream}}")))
            .and_then(|b| self.short_ref(&format!("{b}@{{upstream}}")));
        let push = branch.as_ref().and_then(|b| {
            let remote = self.push_remote(b).ok()??;
            let target = format!("{remote}/{b}");
            self.verify(&format!("refs/remotes/{target}"))
                .then_some(target)
        });
        // magit--insert-pushremote-log-p: skip push sections that duplicate upstream.
        let push = push.filter(|p| Some(p) != upstream.as_ref());
        let mut add = |section, heading: String, commits: Vec<Commit>| {
            if !commits.is_empty() {
                extra.logs.push((section, heading, commits));
            }
        };
        if let Some(p) = &push {
            add(
                Section::UnpushedPush,
                format!("Unpushed to {p}"),
                self.log_range_with_args(&format!("refs/remotes/{p}..HEAD"), Some(LIMIT), log_args),
            );
        }
        // magit-insert-unpushed-to-upstream-or-recent.
        match &upstream {
            Some(u)
                if !self
                    .read(&["merge-base", "--is-ancestor", "HEAD", "@{upstream}"])
                    .is_ok() =>
            {
                add(
                    Section::UnpushedUpstream,
                    format!("Unmerged into {u}"),
                    self.log_range_with_args("@{upstream}..HEAD", Some(LIMIT), log_args),
                );
            }
            _ => add(
                Section::UnpushedUpstream,
                "Recent commits".into(),
                self.log_range_inner("HEAD", Some(recent()), true, log_args),
            ),
        }
        if let Some(p) = &push {
            add(
                Section::UnpulledPush,
                format!("Unpulled from {p}"),
                self.log_range_with_args(&format!("HEAD..refs/remotes/{p}"), Some(LIMIT), log_args),
            );
        }
        if let Some(u) = &upstream {
            add(
                Section::UnpulledUpstream,
                format!("Unpulled from {u}"),
                self.log_range_with_args("HEAD..@{upstream}", Some(LIMIT), log_args),
            );
        }
        extra
    }
}

/// Split a `-- <paths>` filter value: keep verbatim if it names an existing path
/// in `root` (preserving spaces/commas in filenames), else split on commas and
/// whitespace.
pub(crate) fn split_filter_paths(root: &Path, raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return vec![];
    }
    if root.join(trimmed).exists()
        || (!trimmed.contains(',') && !trimmed.contains(char::is_whitespace))
    {
        return vec![trimmed.to_owned()];
    }
    if trimmed.contains(',') {
        trimmed
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    } else {
        trimmed.split_whitespace().map(str::to_owned).collect()
    }
}
