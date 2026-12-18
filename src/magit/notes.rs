//! magit-notes.el: notes config, edit, remove, merge and prune.
use super::branch::Next;
use super::repo::Repo;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Menu `'N'` key `c`: `core.notesRef` normally, or `MergeCommit` while a notes merge runs.
    NotesRefOrCommit,
    /// c / d / C / D: core.notesRef and notes.displayRef, local or global.
    NotesRef(bool),
    DisplayRef(bool),
    Edit,
    Remove,
    Merge,
    Prune,
    MergeCommit,
    MergeAbort,
}

pub type NotesMenuState = (
    HashMap<(char, &'static str), String>,
    HashSet<(char, &'static str)>,
    HashMap<(char, &'static str), String>,
);

/// magit-notes-read-ref: short names live under refs/notes/.
pub(crate) fn normalize_notes_ref(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty()
        || name.starts_with('-')
        || name.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(format!("invalid notes ref {name:?}"));
    }
    Ok(if name.starts_with("refs/") {
        name.to_owned()
    } else {
        format!("refs/notes/{name}")
    })
}

fn short_notes_ref(r: &str) -> &str {
    r.strip_prefix("refs/notes/").unwrap_or(r)
}

impl Repo {
    /// magit-notes-merging-p: NOTES_MERGE_WORKTREE has entries.
    pub fn notes_merging(&self) -> bool {
        self.read(&["rev-parse", "--git-path", "NOTES_MERGE_WORKTREE"])
            .ok()
            .and_then(|p| {
                std::fs::read_dir(self.root.join(String::from_utf8_lossy(&p).trim())).ok()
            })
            .is_some_and(|mut d| {
                d.any(|e| e.is_ok_and(|e| !e.file_name().to_string_lossy().starts_with('.')))
            })
    }
    /// Short names of existing notes refs under `refs/notes/`.
    pub fn list_notes_refs(&self) -> Vec<String> {
        self.read(&["for-each-ref", "--format=%(refname)", "--", "refs/notes/"])
            .map(|o| {
                String::from_utf8_lossy(&o)
                    .lines()
                    .map(|l| short_notes_ref(l).to_owned())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }
    /// magit-list-active-notes-refs: `core.notesRef` (default `refs/notes/commits`) plus
    /// all resolved `notes.displayRef` globs/refs (and `GIT_NOTES_DISPLAY_REF`).
    pub fn active_notes_refs(&self) -> Vec<String> {
        let primary = self
            .read(&["config", "--get", "--", "core.notesRef"])
            .ok()
            .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
            .filter(|s| !s.is_empty() && !s.starts_with('-'))
            .unwrap_or_else(|| "refs/notes/commits".into());
        let mut patterns: Vec<String> = vec![primary.clone()];
        if let Ok(out) = self.read(&["config", "--get-all", "--", "notes.displayRef"]) {
            for line in String::from_utf8_lossy(&out).lines() {
                let p = line.trim();
                if !p.is_empty() && !p.starts_with('-') {
                    patterns.push(p.to_owned());
                }
            }
        }
        if let Ok(env_refs) = std::env::var("GIT_NOTES_DISPLAY_REF") {
            let sep = if cfg!(windows) { ';' } else { ':' };
            for part in env_refs.split(sep) {
                let p = part.trim();
                if !p.is_empty() && !p.starts_with('-') {
                    patterns.push(p.to_owned());
                }
            }
        }
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for pat in &patterns {
            if let Ok(raw) = self.read(&["for-each-ref", "--format=%(refname)", "--", pat]) {
                for line in String::from_utf8_lossy(&raw).lines() {
                    let r = line.trim();
                    if !r.is_empty() && seen.insert(r.to_owned()) {
                        out.push(r.to_owned());
                    }
                }
            }
        }
        out
    }
    fn validated_notes_ref(&self, name: &str) -> Result<String, String> {
        let full = normalize_notes_ref(name)?;
        self.read(&["check-ref-format", &full])
            .map_err(|_| format!("{name:?} is not a valid notes ref"))?;
        Ok(full)
    }
    fn scoped_config(&self, global: bool, worktree: bool, key: &str) -> Vec<String> {
        let scope = if global {
            "--global"
        } else if worktree {
            "--worktree"
        } else {
            "--local"
        };
        self.read(&["config", scope, "--get-all", "--", key])
            .map(|o| {
                String::from_utf8_lossy(&o)
                    .lines()
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }
    /// Dynamic descriptions, hidden entries, and live config annotations for menu `'N'`.
    pub fn notes_menu_state(&self) -> NotesMenuState {
        let mut desc = HashMap::new();
        let mut hidden = HashSet::new();
        let mut labels = HashMap::new();
        let merging = self.notes_merging();
        let mut local_multi = HashMap::<String, Vec<String>>::new();
        let mut wt_multi = HashMap::<String, Vec<String>>::new();
        let mut global_multi = HashMap::<String, Vec<String>>::new();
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
                if key != "core.notesref" && key != "notes.displayref" {
                    continue;
                }
                match sc.as_ref() {
                    "local" => local_multi.entry(key).or_default().push(v.to_owned()),
                    "worktree" => wt_multi.entry(key).or_default().push(v.to_owned()),
                    "global" => global_multi.entry(key).or_default().push(v.to_owned()),
                    _ => {}
                }
            }
        }
        let fmt_vals = |vals: &[String]| -> String {
            if vals.is_empty() {
                "[unset]".into()
            } else {
                let joined = vals
                    .iter()
                    .map(|v| super::repo::label(std::path::Path::new(short_notes_ref(v))))
                    .collect::<Vec<_>>()
                    .join(", ");
                if joined.chars().count() > 40 {
                    let trunc: String = joined.chars().take(40).collect();
                    format!("[{trunc}…]")
                } else {
                    format!("[{joined}]")
                }
            }
        };
        let local_or_wt = |key: &str| -> &[String] {
            wt_multi
                .get(key)
                .filter(|v| !v.is_empty())
                .or_else(|| local_multi.get(key))
                .map(Vec::as_slice)
                .unwrap_or(&[])
        };
        let global_of =
            |key: &str| -> &[String] { global_multi.get(key).map(Vec::as_slice).unwrap_or(&[]) };
        labels.insert(('N', "d"), fmt_vals(local_or_wt("notes.displayref")));
        labels.insert(('N', "C"), fmt_vals(global_of("core.notesref")));
        labels.insert(('N', "D"), fmt_vals(global_of("notes.displayref")));
        if merging {
            desc.insert(('N', "c"), "Commit merge".into());
            for k in ["-n", "-r", "-s", "T", "r", "m", "p"] {
                hidden.insert(('N', k));
            }
        } else {
            desc.insert(('N', "c"), "core.notesRef".into());
            labels.insert(('N', "c"), fmt_vals(local_or_wt("core.notesref")));
            hidden.insert(('N', "a"));
        }
        (desc, hidden, labels)
    }
    pub fn notes_prompts(&self, op: Op, at_point: Option<String>) -> (Vec<String>, Vec<String>) {
        self.notes_prompts_with(op, at_point, 0)
            .unwrap_or_else(|_| (vec![], vec![]))
    }
    pub fn notes_prompts_with(
        &self,
        op: Op,
        at_point: Option<String>,
        prefix: u8,
    ) -> Result<(Vec<String>, Vec<String>), String> {
        let worktree = prefix >= 2;
        if worktree
            && matches!(
                op,
                Op::NotesRef(false) | Op::NotesRefOrCommit | Op::DisplayRef(false)
            )
            && self
                .local_config("extensions.worktreeConfig", false)
                .as_deref()
                != Some("true")
        {
            return Err("extensions.worktreeConfig is not enabled in this repository".into());
        }
        let scope = |g: bool| {
            if g {
                "global"
            } else if worktree {
                "worktree"
            } else {
                "local"
            }
        };
        Ok(match op {
            Op::NotesRef(_) | Op::NotesRefOrCommit => {
                let g = matches!(op, Op::NotesRef(true));
                let cur: Vec<String> = self
                    .scoped_config(g, !g && worktree, "core.notesRef")
                    .into_iter()
                    .map(|v| short_notes_ref(&v).to_owned())
                    .collect();
                let now = if cur.is_empty() {
                    "currently unset".to_owned()
                } else {
                    format!("now {}", cur.join(","))
                };
                (
                    vec![format!(
                        "Set {} core.notesRef (empty unsets; {now}): ",
                        scope(g)
                    )],
                    vec![String::new()],
                )
            }
            Op::DisplayRef(g) => {
                let cur: Vec<String> = self
                    .scoped_config(g, !g && worktree, "notes.displayRef")
                    .into_iter()
                    .map(|v| short_notes_ref(&v).to_owned())
                    .collect();
                let now = if cur.is_empty() {
                    "currently unset".to_owned()
                } else {
                    format!("now {}", cur.join(","))
                };
                (
                    vec![format!(
                        "Set {} notes.displayRef, comma separated (empty unsets; {now}): ",
                        scope(g)
                    )],
                    vec![String::new()],
                )
            }
            Op::Edit | Op::Remove => {
                let d = at_point
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| self.current_branch().unwrap_or_else(|_| "HEAD".into()));
                let verb = if op == Op::Edit {
                    "Edit notes"
                } else {
                    "Remove notes"
                };
                (vec![format!("{verb} (default {d}): ")], vec![d])
            }
            Op::Merge => (vec!["Merge reference: ".into()], vec![String::new()]),
            _ => (vec![], vec![]),
        })
    }
    pub fn notes_step(&self, op: Op, a: &[String], args: &[String]) -> Result<Next, String> {
        self.notes_step_with(op, a, args, 0)
    }
    pub fn notes_step_with(
        &self,
        op: Op,
        a: &[String],
        args: &[String],
        prefix: u8,
    ) -> Result<Next, String> {
        let at = |i: usize| a.get(i).map(String::as_str).unwrap_or("");
        let done = |m: String| Ok(Next::Done(Ok(m)));
        let worktree = prefix >= 2;
        let set = |global: bool, key: &str, values: Vec<String>| -> Result<(), String> {
            if !global
                && worktree
                && self
                    .local_config("extensions.worktreeConfig", false)
                    .as_deref()
                    != Some("true")
            {
                return Err("extensions.worktreeConfig is not enabled in this repository".into());
            }
            let scope = if global {
                "--global"
            } else if worktree {
                "--worktree"
            } else {
                "--local"
            };
            let out = self
                .command()
                .args(["config", scope, "--unset-all", "--", key])
                .output()
                .map_err(|e| format!("git: {e}"))?;
            // Exit code 5 means the key was not present (safe to ignore); other failures are real errors.
            if !out.status.success() && out.status.code() != Some(5) {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
                return Err(if err.is_empty() {
                    format!("git config --unset-all failed for {key}")
                } else {
                    err
                });
            }
            for v in values {
                self.read(&["config", scope, "--add", "--", key, &v])?;
            }
            Ok(())
        };
        match op {
            Op::NotesRef(_) | Op::NotesRefOrCommit => {
                let global = matches!(op, Op::NotesRef(true));
                let v = at(0).trim();
                let values = if v.is_empty() {
                    vec![]
                } else {
                    vec![self.validated_notes_ref(v)?]
                };
                let empty = values.is_empty();
                set(global, "core.notesRef", values)?;
                done(if empty {
                    "Unset core.notesRef".into()
                } else {
                    "Set core.notesRef".into()
                })
            }
            Op::DisplayRef(global) => {
                let values = at(0)
                    .split(',')
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(normalize_notes_ref)
                    .collect::<Result<Vec<_>, _>>()?;
                let empty = values.is_empty();
                set(global, "notes.displayRef", values)?;
                done(if empty {
                    "Unset notes.displayRef".into()
                } else {
                    "Set notes.displayRef".into()
                })
            }
            Op::Edit | Op::Remove => {
                let commit = at(0);
                if commit.is_empty()
                    || commit.starts_with('-')
                    || commit.chars().any(char::is_control)
                {
                    return Err(format!("invalid revision {commit:?}"));
                }
                let verb = if op == Op::Edit { "edit" } else { "remove" };
                // magit-notes:--ref: git notes --ref=REF edit/remove.
                let mut argv: Vec<String> = vec!["notes".into()];
                if let Some(r) = args.iter().find_map(|x| x.strip_prefix("--ref=")) {
                    argv.push(format!("--ref={}", self.validated_notes_ref(r)?));
                }
                argv.extend([verb.into(), "--end-of-options".into(), commit.into()]);
                Ok(if op == Op::Edit {
                    Next::GitEditor(argv)
                } else {
                    Next::Git(argv)
                })
            }
            Op::Merge => {
                let r = at(0).trim();
                if r.is_empty()
                    || r.starts_with('-')
                    || r.chars().any(|c| c.is_control() || c.is_whitespace())
                {
                    return Err(format!("invalid merge reference {r:?}"));
                }
                let mut argv = vec!["notes".to_owned(), "merge".into()];
                for s in args.iter().filter_map(|x| x.strip_prefix("--strategy=")) {
                    if !matches!(s, "manual" | "ours" | "theirs" | "union" | "cat_sort_uniq") {
                        return Err(format!("invalid notes merge strategy {s:?}"));
                    }
                    argv.push(format!("--strategy={s}"));
                }
                argv.push(r.to_owned());
                Ok(Next::GitEditor(argv))
            }
            Op::Prune => {
                let mut argv = vec!["notes".to_owned(), "prune".into()];
                if args.iter().any(|x| x == "--dry-run") {
                    argv.push("--dry-run".into());
                }
                Ok(Next::Git(argv))
            }
            Op::MergeCommit => Ok(Next::GitEditor(vec![
                "notes".into(),
                "merge".into(),
                "--commit".into(),
            ])),
            Op::MergeAbort => Ok(Next::Git(vec![
                "notes".into(),
                "merge".into(),
                "--abort".into(),
            ])),
        }
    }
}
