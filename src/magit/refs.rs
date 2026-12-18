//! magit-refs.el: list and compare branches, remote branches and tags.
use super::repo::Repo;

/// magit-refs-show-commit-count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Count {
    #[default]
    Nothing,
    Branches,
    All,
}

impl Count {
    pub fn next(self) -> Self {
        match self {
            Count::Nothing => Count::Branches,
            Count::Branches => Count::All,
            Count::All => Count::Nothing,
        }
    }
}

/// magit-refs-primary-column-width: a width, or [MIN, MAX] ((16 . 32)).
fn primary() -> (usize, usize) {
    match super::options::value("magit-refs-primary-column-width") {
        Some(toml::Value::Integer(n)) => (n.max(1) as usize, n.max(1) as usize),
        Some(toml::Value::Array(a)) => {
            let n = |i: usize, d: i64| {
                a.get(i).and_then(|v| v.as_integer()).unwrap_or(d).max(1) as usize
            };
            (n(0, 16), n(1, 32))
        }
        _ => (16, 32),
    }
}

/// magit-refs-show-commit-count: the initial commit-count display.
pub fn initial_count() -> Count {
    match super::options::string("magit-refs-show-commit-count", None).as_deref() {
        Some("all") => Count::All,
        Some("branch") => Count::Branches,
        _ => Count::Nothing,
    }
}

/// magit-refs-filter-alist: [[REGEXP, SHOW], ...]; the first match decides.
/// Matches against the full refname (`refs/heads/...`, `refs/remotes/...`, `refs/tags/...`)
/// as in upstream `magit-refs.el`, and also matches short names for backwards compatibility.
fn shown(full: &str, short: &str) -> bool {
    let Some(toml::Value::Array(a)) = super::options::value("magit-refs-filter-alist") else {
        return true;
    };
    for e in a.iter().filter_map(|e| e.as_array()) {
        let (Some(re), show) = (
            e.first().and_then(|r| r.as_str()),
            e.get(1).and_then(|v| v.as_bool()),
        ) else {
            continue;
        };
        if regex::Regex::new(re).is_ok_and(|re| re.is_match(full) || re.is_match(short)) {
            return show.unwrap_or(true);
        }
    }
    true
}

/// The arguments for-each-ref accepts from the menu (strict switch/option matching
/// with control-char validation).
fn ref_args(args: &[String]) -> Result<Vec<String>, String> {
    let mut out = vec![];
    for a in args {
        let valid = a == "--merged"
            || a == "--no-merged"
            || a.starts_with("--merged=")
            || a.starts_with("--no-merged=")
            || a.starts_with("--contains=")
            || a.starts_with("--sort=");
        if valid {
            if a.chars().any(char::is_control) {
                return Err(format!("invalid refs argument {a:?}"));
            }
            out.push(a.clone());
        }
    }
    Ok(out)
}

fn pad(s: &str, width: usize) -> String {
    format!(
        "{s}{}",
        " ".repeat(width.saturating_sub(s.chars().count()).max(1))
    )
}

/// A refs buffer row: text, commit to visit, full ref name.
pub type RefRow = (String, Option<String>, Option<String>);

impl Repo {
    /// magit-show-refs rows without their ref names.
    pub fn refs_rows(
        &self,
        focus: &str,
        args: &[String],
        count: Count,
    ) -> Result<Vec<(String, Option<String>)>, String> {
        Ok(self
            .refs_rows_named(focus, args, count)?
            .into_iter()
            .map(|(t, id, _)| (t, id))
            .collect())
    }
    /// magit-rev-diff-count FOCUS REF: (behind, ahead) of REF relative to FOCUS.
    fn diff_count(&self, focus: &str, r: &str) -> Option<(usize, usize)> {
        let out = self
            .read(&[
                "rev-list",
                "--count",
                "--left-right",
                "--end-of-options",
                &format!("{focus}...{r}"),
                "--",
            ])
            .ok()?;
        let s = String::from_utf8_lossy(&out);
        let mut f = s.split_whitespace().map(|n| n.parse().ok());
        Some((f.next()??, f.next()??))
    }
    /// magit-refs--format-focus-column.
    fn focus_column(&self, focus: &str, r: &str, head: bool, count: bool) -> String {
        // magit-refs-focus-column-width.
        let width = if count {
            super::options::int("magit-refs-focus-column-width", 5).max(1) as usize
        } else {
            1
        };
        let text = if r == focus || (head && focus == "HEAD") {
            if focus == "HEAD" { "@" } else { "*" }.to_owned()
        } else if count {
            match self.diff_count(focus, r) {
                Some((behind, ahead)) if behind > 0 && ahead > 0 => format!("{behind}<{ahead}"),
                Some((_, ahead)) if ahead > 0 => format!("<{ahead}"),
                Some((behind, _)) if behind > 0 => format!("{behind}>"),
                Some(_) => "=".into(),
                None => String::new(),
            }
        } else {
            String::new()
        };
        format!("{text:>width$} ")
    }
    /// magit-refs-sections-hook: (row text, commit to visit). `focus` is the
    /// ref others are compared with.
    pub fn refs_rows_named(
        &self,
        focus: &str,
        args: &[String],
        count: Count,
    ) -> Result<Vec<RefRow>, String> {
        let args = ref_args(args)?;
        let show_child_count = super::options::flag("magit-section-show-child-count", true);
        let mut rows: Vec<RefRow> = vec![];
        let lines = |format: &str, prefix: &str| -> Result<Vec<Vec<String>>, String> {
            let mut argv: Vec<&str> = vec!["for-each-ref", format];
            argv.extend(args.iter().map(String::as_str));
            argv.extend(["--", prefix]);
            Ok(String::from_utf8_lossy(&self.read(&argv)?)
                .lines()
                .map(|l| l.split('\0').map(str::to_owned).collect())
                .collect())
        };
        let current = self.current_branch().ok();
        // magit-insert-branch-description.
        if let Some(b) = &current
            && let Some(desc) = self.config(&format!("branch.{b}.description"))
        {
            let mut d = desc.lines();
            rows.push((format!("{b}: {}", d.next().unwrap_or("")), None, None));
            for l in d {
                rows.push((l.to_owned(), None, None));
            }
            rows.push((String::new(), None, None));
        }
        // magit-insert-local-branches (including push-target and [gone] upstream status).
        let local = lines(
            "--format=%(HEAD)%00%(refname:short)%00%(refname)%00%(objectname)%00%(upstream:short)%00%(upstream:track)%00%(push:short)%00%(push:track)%00%(subject)",
            "refs/heads",
        )?;
        let pad_counts = super::options::flag("magit-refs-pad-commit-counts", false);
        // magit-refs--format-local-branch's counts: "N>" after the name and
        // "<N" before the upstream (padded with a space on the outer side).
        let (lp, rp) = if pad_counts { (" ", " ") } else { ("", "") };
        let counts = |track: &str| {
            let num = |key: &str| {
                track
                    .split(['[', ']', ','])
                    .find_map(|p| p.trim().strip_prefix(key).map(|n| n.trim().to_owned()))
            };
            let gone = track.split(['[', ']', ',']).any(|p| p.trim() == "gone");
            (
                num("ahead")
                    .map(|n| format!("{lp}{n}>"))
                    .unwrap_or_default(),
                num("behind")
                    .map(|n| format!("<{n}{rp}"))
                    .unwrap_or_default(),
                gone,
            )
        };
        // magit-refs-primary-column-width (MIN . MAX): the widest local
        // branch with its counts, plus one.
        let width = local
            .iter()
            .map(|f| {
                let (a, b, _) = counts(f.get(5).map_or("", String::as_str));
                f.get(1).map_or(0, |n| n.chars().count()) + a.len() + b.len() + 1
            })
            .max()
            .unwrap_or(0)
            .clamp(primary().0, primary().1.max(primary().0));
        let descriptions = super::options::flag("magit-refs-show-branch-descriptions", false);
        let branches_at = rows.len();
        rows.push((String::new(), None, None));
        if current.is_none()
            && let Ok(head) = self.read(&["rev-parse", "HEAD"])
        {
            let id = String::from_utf8_lossy(&head).trim().to_owned();
            let subject = self
                .read(&["log", "-1", "--format=%s", "HEAD"])
                .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                .unwrap_or_default();
            rows.push((
                format!(
                    "{}{}{subject}",
                    self.focus_column(focus, "HEAD", true, count != Count::Nothing),
                    pad("(detached)", width)
                ),
                Some(id),
                Some("HEAD".into()),
            ));
        }
        for f in local.iter().filter(|f| {
            f.get(1)
                .is_some_and(|b| shown(f.get(2).map_or("", String::as_str), b))
        }) {
            let get = |i: usize| f.get(i).map(String::as_str).unwrap_or("");
            let full_ref = get(2);
            let branch = full_ref
                .strip_prefix("refs/heads/")
                .unwrap_or_else(|| get(1));
            let (head, id, upstream, track, push_ref, push_track) =
                (get(0) == "*", get(3), get(4), get(5), get(6), get(7));
            let (ahead, behind, gone) = counts(track);
            // magit-refs-show-branch-descriptions.
            let subject = descriptions
                .then(|| self.config(&format!("branch.{branch}.description")))
                .flatten()
                .and_then(|d| d.lines().next().map(str::to_owned))
                .unwrap_or_else(|| get(8).to_owned());
            let upstream_str = match (upstream, gone) {
                ("", _) => String::new(),
                (u, true) => format!("{u} (gone) "),
                (u, false) => format!("{u} "),
            };
            let push_str = if !push_ref.is_empty() && push_ref != upstream {
                let (pa, pb, _) = counts(push_track);
                if !pa.is_empty() || !pb.is_empty() {
                    format!("{pa}{pb}{push_ref} ")
                } else {
                    String::new()
                }
            } else {
                String::new()
            };
            let used = branch.chars().count() + ahead.len() + behind.len();
            rows.push((
                format!(
                    "{}{branch}{ahead}{}{behind}{upstream_str}{push_str}{subject}",
                    self.focus_column(focus, branch, head, count != Count::Nothing),
                    " ".repeat(width.saturating_sub(used).max(1)),
                ),
                Some(id.to_owned()),
                Some(full_ref.to_owned()),
            ));
        }
        let n_branches = rows.len() - branches_at - 1;
        rows[branches_at].0 = if show_child_count {
            format!("Branches ({n_branches})")
        } else {
            "Branches".into()
        };
        rows.push((String::new(), None, None));
        // magit-insert-remote-branches.
        for remote in self.remotes()? {
            let url = self.config(&format!("remote.{remote}.url"));
            let push = self.config(&format!("remote.{remote}.pushurl"));
            let urls = [url, push]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(", ");
            let heading_at = rows.len();
            rows.push((
                format!("Remote {remote} ({urls})"),
                None,
                Some(format!("remote:{remote}")),
            ));
            let refs = lines(
                "--format=%(symref:short)%00%(refname:short)%00%(refname)%00%(objectname)%00%(subject)",
                &format!("refs/remotes/{remote}"),
            )?;
            let head_ref = format!("refs/remotes/{remote}/HEAD");
            for f in refs.iter().filter(|f| {
                f.get(2) != Some(&head_ref)
                    && f.get(1)
                        .is_some_and(|n| shown(f.get(2).map_or("", String::as_str), n))
            }) {
                let get = |i: usize| f.get(i).map(String::as_str).unwrap_or("");
                // magit-refs-show-remote-prefix.
                let short = if super::options::flag("magit-refs-show-remote-prefix", false) {
                    get(1)
                } else {
                    get(1).strip_prefix(&format!("{remote}/")).unwrap_or(get(1))
                };
                rows.push((
                    format!(
                        "{}{}{}",
                        self.focus_column(focus, get(1), false, count != Count::Nothing),
                        pad(short, width),
                        get(4)
                    ),
                    Some(get(3).to_owned()),
                    Some(get(2).to_owned()),
                ));
            }
            let n = rows.len() - heading_at - 1;
            if n == 0 && !args.is_empty() {
                rows.truncate(heading_at);
            } else {
                if show_child_count {
                    rows[heading_at].0.push_str(&format!(" ({n})"));
                }
                rows.push((String::new(), None, None));
            }
        }
        // magit-insert-tags: NUL-delimited for-each-ref (safe against whitespace/control chars
        // and non-commit tag objects).
        let tag_rows = lines(
            "--format=%(refname:short)%00%(refname)%00%(*objectname)%00%(objectname)%00%(*objecttype)%00%(objecttype)%00%(contents:subject)",
            "refs/tags",
        )?;
        let tags: Vec<&Vec<String>> = tag_rows
            .iter()
            .filter(|f| {
                f.first()
                    .is_some_and(|t| shown(f.get(1).map_or("", String::as_str), t))
            })
            .collect();
        if !tags.is_empty() {
            let heading = if show_child_count {
                format!("Tags ({})", tags.len())
            } else {
                "Tags".into()
            };
            rows.push((heading, None, None));
            for f in tags {
                let get = |i: usize| f.get(i).map(String::as_str).unwrap_or("");
                let (tag, full, peeled, raw_id, peeled_type, raw_type, msg) =
                    (get(0), get(1), get(2), get(3), get(4), get(5), get(6));
                let is_commit = if !peeled.is_empty() {
                    peeled_type == "commit"
                } else {
                    raw_type == "commit"
                };
                let id = is_commit.then(|| {
                    if peeled.is_empty() {
                        raw_id.to_owned()
                    } else {
                        peeled.to_owned()
                    }
                });
                rows.push((
                    format!(
                        "{}{}{msg}",
                        self.focus_column(focus, tag, false, count == Count::All && is_commit),
                        pad(tag, width)
                    ),
                    id,
                    Some(full.to_owned()),
                ));
            }
        }
        Ok(rows)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// magit-show-refs-head.
    Head,
    /// magit-show-refs-current.
    Current,
    /// magit-show-refs-other.
    Other,
    /// magit-refs-set-show-commit-count (cycles in a refs buffer).
    Count,
}

impl Repo {
    /// The ref to compare with, or a question for magit-show-refs-other.
    pub fn refs_focus(&self, op: &Op, answer: Option<&str>) -> Result<String, String> {
        match op {
            Op::Head => Ok("HEAD".into()),
            Op::Current => Ok(self.current_branch().unwrap_or_else(|_| "HEAD".into())),
            _ => {
                let r = answer.unwrap_or("").trim();
                if r.is_empty() || r.starts_with('-') || r.chars().any(char::is_control) {
                    return Err(format!("invalid ref {r:?}"));
                }
                self.read(&["rev-parse", "--verify", "-q", "--end-of-options", r])
                    .map_err(|_| format!("unknown ref {r:?}"))?;
                Ok(r.to_owned())
            }
        }
    }
}
