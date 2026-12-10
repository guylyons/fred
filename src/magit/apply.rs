//! magit-apply.el: discard, reverse, stage all modified and unstage all.
use super::Section;
use super::branch::Next;
use super::repo::{Diff, Entry, Repo, label};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Discard,
    Reverse,
    StageModified,
    UnstageAll,
}

/// Visual-mode region operations in Magit buffers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionKind {
    Stage,
    Unstage,
    Discard,
    Reverse,
    Apply,
}

/// The section (with the files it listed), file (with its status), hunk,
/// hunk region, or multiple hunks at point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Thing {
    Section(Section, Vec<PathBuf>),
    File(PathBuf, Section, String),
    Hunk(Diff, usize),
    HunkRegion(Diff, usize, usize, usize),
    Hunks(Diff, Vec<usize>),
    /// Optional confirmation flag and `-- <file>` filters for `StageModified` / `UnstageAll`.
    All {
        confirm: bool,
        files: Vec<PathBuf>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Op {
    pub kind: Kind,
    pub thing: Option<Thing>,
}

/// magit-delete-by-moving-to-trash (t; tests never touch the user's trash).
pub(crate) fn trash_enabled() -> bool {
    super::options::flag("magit-delete-by-moving-to-trash", !cfg!(test))
}
/// move-file-to-trash: the macOS Trash, else the XDG trash (with its
/// .trashinfo), never overwriting what is there.
pub fn move_to_trash(path: &Path) -> Result<(), String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("No home directory")?;
    let (files, info) = if cfg!(target_os = "macos") {
        (home.join(".Trash"), None)
    } else {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"))
            .join("Trash");
        (base.join("files"), Some(base.join("info")))
    };
    trash_into(path, &files, info.as_deref())
}
/// Move PATH into the trash directory FILES (recording it in INFO).
pub fn trash_into(path: &Path, files: &Path, info: Option<&Path>) -> Result<(), String> {
    std::fs::create_dir_all(files).map_err(|e| e.to_string())?;
    let name = path.file_name().ok_or("Nothing to trash")?.to_os_string();
    let mut dest = files.join(&name);
    let mut n = 1;
    while dest.symlink_metadata().is_ok() {
        let mut alt = name.clone();
        alt.push(format!(".~{n}~"));
        dest = files.join(alt);
        n += 1;
    }
    if let Some(info) = info {
        std::fs::create_dir_all(info).map_err(|e| e.to_string())?;
        let file = format!(
            "{}.trashinfo",
            dest.file_name().unwrap_or_default().to_string_lossy()
        );
        let date = super::margin::strftime("%Y-%m-%dT%H:%M:%S", super::margin::now());
        std::fs::write(
            info.join(file),
            format!(
                "[Trash Info]\nPath={}\nDeletionDate={date}\n",
                path.display()
            ),
        )
        .map_err(|e| e.to_string())?;
    }
    std::fs::rename(path, &dest)
        .map_err(|e| format!("Cannot move {} to the trash: {e}", path.display()))
}
/// Discarding this staged/untracked file deletes it from disk.
fn deletes(section: Section, xy: &str) -> bool {
    let b = xy.as_bytes();
    let (x, y) = (
        b.first().copied().unwrap_or(b' '),
        b.get(1).copied().unwrap_or(b' '),
    );
    section == Section::Untracked
        || (section == Section::Staged && matches!(x, b'A' | b'C') && y != b'M')
}

impl Op {
    /// magit-confirm's question, if any.
    pub fn question(&self) -> Result<Option<String>, String> {
        let name = |p: &PathBuf| label(p);
        Ok(Some(match (self.kind, &self.thing) {
            (Kind::StageModified, Some(Thing::All { confirm: true, .. })) => {
                "Stage all changes? (y or n) ".into()
            }
            (Kind::StageModified, _) => return Ok(None),
            (Kind::UnstageAll, Some(Thing::All { confirm: false, .. })) => return Ok(None),
            (Kind::UnstageAll, _) => "Unstage all changes? (y or n) ".into(),
            (_, None) => return Err("Nothing at point".into()),
            // magit-discard-files--resolve: magit-checkout-stage.
            (Kind::Discard, Some(Thing::File(p, Section::Conflicts, _))) => format!(
                "Resolve {}: checkout [o]urs, [t]heirs or restore the [c]onflict? ",
                name(p)
            ),
            (
                _,
                Some(Thing::File(_, Section::Conflicts, _) | Thing::Section(Section::Conflicts, _)),
            ) => {
                return Err("Resolve conflicts one file at a time".into());
            }
            (Kind::Discard, Some(Thing::Hunk(..))) => "Discard hunk? (y or n) ".into(),
            (Kind::Reverse, Some(Thing::Hunk(..))) => "Reverse hunk? (y or n) ".into(),
            (Kind::Discard, Some(Thing::HunkRegion(..))) => "Discard region? (y or n) ".into(),
            (Kind::Reverse, Some(Thing::HunkRegion(..))) => "Reverse region? (y or n) ".into(),
            (Kind::Discard, Some(Thing::Hunks(d, hs))) => {
                format!(
                    "Discard {} hunks from {}? (y or n) ",
                    hs.len(),
                    name(&d.path)
                )
            }
            (Kind::Reverse, Some(Thing::Hunks(d, hs))) => {
                format!(
                    "Reverse {} hunks from {}? (y or n) ",
                    hs.len(),
                    name(&d.path)
                )
            }
            (_, Some(Thing::All { .. })) => return Err("Nothing at point".into()),
            (
                Kind::Discard,
                Some(Thing::File(
                    _,
                    Section::Tracked | Section::AssumeUnchanged | Section::SkipWorktree,
                    _,
                )),
            ) => {
                return Err("Cannot discard a file from this section".into());
            }
            (Kind::Discard, Some(Thing::File(p, Section::Ignored, _))) => {
                format!("Delete {}? (y or n) ", name(p))
            }
            (Kind::Discard, Some(Thing::File(p, s, xy))) if deletes(*s, xy) => {
                format!("Delete {}? (y or n) ", name(p))
            }
            (Kind::Discard, Some(Thing::File(p, s, _))) => {
                let side = if *s == Section::Staged {
                    "staged"
                } else {
                    "unstaged"
                };
                format!("Discard {side} changes in {}? (y or n) ", name(p))
            }
            (Kind::Reverse, Some(Thing::File(p, Section::Staged, _))) => {
                format!("Reverse changes in {}? (y or n) ", name(p))
            }
            (Kind::Reverse, Some(Thing::File(..))) => {
                return Err("Cannot reverse unstaged changes".into());
            }
            (Kind::Discard, Some(Thing::Section(s, files)))
                if matches!(s, Section::Untracked | Section::Unstaged | Section::Staged) =>
            {
                let what = match s {
                    Section::Untracked => "Delete",
                    Section::Staged => "Discard staged changes in",
                    _ => "Discard unstaged changes in",
                };
                let shown: Vec<String> = files.iter().take(5).map(name).collect();
                let more = if files.len() > 5 { ", ..." } else { "" };
                format!(
                    "{what} {} files ({}{more})? (y or n) ",
                    files.len(),
                    shown.join(", ")
                )
            }
            (Kind::Reverse, Some(Thing::Section(Section::Staged, files))) => {
                format!("Reverse staged changes in {} files? (y or n) ", files.len())
            }
            (_, Some(Thing::Section(..))) => return Err("Nothing to do for this section".into()),
        }))
    }
}

impl Repo {
    fn apply_patch(&self, patch: &[u8], mode: &[&str]) -> Result<(), String> {
        let mut args: Vec<std::ffi::OsString> = vec!["apply".into(), "--whitespace=nowarn".into()];
        args.extend(mode.iter().map(Into::into));
        if !mode.contains(&"--reject") {
            let mut check = args.clone();
            check.push("--check".into());
            self.run(&check, Some(patch))?;
        }
        self.run(&args, Some(patch)).map(|_| ())
    }
    /// The staged diff of one file, with Repo::diff's hardened arguments.
    fn staged_patch(&self, path: &Path) -> Result<Vec<u8>, String> {
        let d = self.diff(path, true)?;
        if d.bytes.is_empty() {
            return Err(format!("{} has no staged changes", label(path)));
        }
        if d.hunks.is_empty() {
            return Err(format!(
                "Cannot discard staged changes to binary {}; unstage instead",
                label(path)
            ));
        }
        Ok(d.bytes)
    }
    /// magit-discard-files for one entry, by its status (upstream's table).
    fn discard_entry(&self, e: &Entry, section: Section) -> Result<(), String> {
        let b = e.xy.as_bytes();
        let (x, y) = (
            b.first().copied().unwrap_or(b' '),
            b.get(1).copied().unwrap_or(b' '),
        );
        let p = &e.path;
        let run = |args: &[&str]| self.run(&self.path_args(args, p), None).map(|_| ());
        match section {
            Section::Untracked if trash_enabled() => move_to_trash(&self.root.join(p)),
            Section::Untracked => run(&["clean", "-f", "-d", "-q"]),
            Section::Unstaged => match y {
                b'M' | b'T' | b'D' => run(&["checkout"]),
                b'A' => Err(format!("{} is intent-to-add; unstage it instead", label(p))),
                _ => Err(format!("Nothing to discard in {}", label(p))),
            },
            Section::Staged => match x {
                b'M' | b'T' => {
                    let patch = self.staged_patch(p)?;
                    if y == b'.' || y == b' ' {
                        // Index and worktree both back to HEAD.
                        self.apply_patch(&patch, &["--reverse", "--index"])
                    } else {
                        // Keep the unstaged work (upstream: --cached, then
                        // --reject): reverse the index, and the worktree only
                        // where the reverse applies cleanly; overlapping
                        // edits stay as they are.
                        self.apply_patch(&patch, &["--reverse", "--cached"])?;
                        let _ = self.apply_patch(&patch, &["--reverse", "--reject"]);
                        Ok(())
                    }
                }
                // A new file with unstaged edits becomes untracked, content kept.
                b'A' | b'C' if y == b'M' => {
                    run(&["add"])?;
                    run(&["reset", "-q"])
                }
                b'A' | b'C' if trash_enabled() => {
                    run(&["rm", "--cached", "-q"])?;
                    move_to_trash(&self.root.join(p))
                }
                b'A' | b'C' => run(&["rm", "-f", "-q"]),
                // magit-discard-files--resurrect (staged): back into the index.
                b'D' => run(&["reset", "-q"]),
                b'R' => {
                    let orig = e.old_path.clone().ok_or("rename without its source")?;
                    if self.root.join(p).exists() {
                        if let Some(dir) = self.root.join(&orig).parent() {
                            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                        }
                        let args: Vec<std::ffi::OsString> =
                            vec!["mv".into(), "--".into(), p.into(), orig.into()];
                        self.run(&args, None).map(|_| ())
                    } else {
                        run(&["rm", "--cached", "-q"])?;
                        self.run(&self.path_args(&["reset", "-q"], &orig), None)
                            .map(|_| ())
                    }
                }
                _ => Err(format!("Nothing to discard in {}", label(p))),
            },
            _ => Err("Resolve conflicts with the file's own commands".into()),
        }
    }
    /// magit-checkout-stage: take one side of a conflicted file (and stage
    /// it), or restore the conflict.
    pub fn checkout_stage(&self, p: &Path, xy: &str, side: &str) -> Result<Next, String> {
        let arg = match side {
            "o" | "ours" => "--ours",
            "t" | "theirs" => "--theirs",
            "c" | "conflict" => "--merge",
            _ => return Err("Answer o, t or c".into()),
        };
        let b = xy.as_bytes();
        let (x, y) = (
            b.first().copied().unwrap_or(b' '),
            b.get(1).copied().unwrap_or(b' '),
        );
        let run = |args: &[&str]| self.run(&self.path_args(args, p), None).map(|_| ());
        // A side that deleted the file resolves by removing it.
        let deleted = matches!(
            (arg, x, y),
            ("--ours", b'D', _)
                | ("--ours", b'U', b'A')
                | ("--theirs", _, b'D')
                | ("--theirs", b'A', b'U')
        );
        if deleted {
            run(&["rm", "-q"])?;
        } else if arg == "--merge" {
            run(&["checkout", "--merge"])?;
        } else {
            run(&["checkout", arg])?;
            run(&["add", "-u"])?;
        }
        Ok(Next::Done(Ok(format!(
            "Checked out {} of {}",
            &arg[2..],
            label(p)
        ))))
    }
    pub fn apply_step(&self, op: Op, answer: &str) -> Result<Next, String> {
        if let (Kind::Discard, Some(Thing::File(p, Section::Conflicts, xy))) = (op.kind, &op.thing)
        {
            return self.checkout_stage(p, xy, answer.trim());
        }
        if op.question()?.is_some() && !matches!(answer.trim(), "y" | "yes") {
            return Err("Abort".into());
        }
        let done = |m: String| Ok(Next::Done(Ok(m)));
        // The repository now: entries that left the section are skipped.
        let fresh = |path: &PathBuf, s: Section| -> Result<Option<Entry>, String> {
            Ok(self
                .status()?
                .entries
                .into_iter()
                .find(|e| &e.path == path && s.contains(e)))
        };
        match (op.kind, op.thing) {
            (Kind::StageModified, thing) => {
                let files = match thing {
                    Some(Thing::All { files, .. }) => files,
                    _ => vec![],
                };
                if files.is_empty() {
                    self.read(&["add", "-u", "--", "."])?;
                } else {
                    let mut argv: Vec<std::ffi::OsString> =
                        vec!["add".into(), "-u".into(), "--".into()];
                    for f in &files {
                        argv.push(super::repo::literal_pathspec(f));
                    }
                    self.run(&argv, None)?;
                }
                super::options::run_hook("magit-post-stage-hook", &self.root);
                done("Staged all modified files".into())
            }
            (Kind::UnstageAll, thing) => {
                let files = match thing {
                    Some(Thing::All { files, .. }) => files,
                    _ => vec![],
                };
                let born = self.read(&["rev-parse", "--verify", "-q", "HEAD"]).is_ok();
                let mut argv: Vec<std::ffi::OsString> = if born {
                    vec!["reset".into(), "-q".into(), "HEAD".into(), "--".into()]
                } else {
                    vec![
                        "rm".into(),
                        "--cached".into(),
                        "-r".into(),
                        "-q".into(),
                        "--ignore-unmatch".into(),
                        "--".into(),
                    ]
                };
                if files.is_empty() {
                    argv.push(".".into());
                } else {
                    for f in &files {
                        argv.push(super::repo::literal_pathspec(f));
                    }
                }
                self.run(&argv, None)?;
                super::options::run_hook("magit-post-unstage-hook", &self.root);
                done("Unstaged all changes".into())
            }
            (_, None | Some(Thing::All { .. })) => Err("Nothing at point".into()),
            (Kind::Discard, Some(Thing::Hunk(diff, i))) => {
                if !diff.staged {
                    self.apply_hunk_with(&diff, i, &["--reverse"])?;
                } else {
                    let has_unstaged = fresh(&diff.path, Section::Unstaged)?.is_some();
                    if has_unstaged {
                        // magit-discard-apply: file also has unstaged edits ->
                        // reverse in index, then best-effort in worktree with --reject.
                        let patch = self.verified_hunk_patch(&diff, &[i])?;
                        self.run_hunk_patch(&diff, &patch, &["--reverse", "--cached"])?;
                        let _ = self.run_hunk_patch(&diff, &patch, &["--reverse", "--reject"]);
                    } else {
                        self.apply_hunk_with(&diff, i, &["--index", "--reverse"])?;
                    }
                }
                done("Discarded hunk".into())
            }
            (Kind::Discard, Some(Thing::HunkRegion(diff, i, lo, hi))) => {
                if !diff.staged {
                    self.apply_hunk_region(&diff, i, lo, hi, &["--reverse"])?;
                } else {
                    let has_unstaged = fresh(&diff.path, Section::Unstaged)?.is_some();
                    if has_unstaged {
                        let patch = self.verified_hunk_region_patch(&diff, i, lo, hi, true)?;
                        self.run_hunk_patch(&diff, &patch, &["--reverse", "--cached"])?;
                        let _ = self.run_hunk_patch(&diff, &patch, &["--reverse", "--reject"]);
                    } else {
                        self.apply_hunk_region(&diff, i, lo, hi, &["--index", "--reverse"])?;
                    }
                }
                done("Discarded region".into())
            }
            (Kind::Discard, Some(Thing::Hunks(diff, hs))) => {
                if !diff.staged {
                    self.apply_hunks(&diff, &hs, &["--reverse"])?;
                } else {
                    let has_unstaged = fresh(&diff.path, Section::Unstaged)?.is_some();
                    if has_unstaged {
                        let patch = self.verified_hunk_patch(&diff, &hs)?;
                        self.run_hunk_patch(&diff, &patch, &["--reverse", "--cached"])?;
                        let _ = self.run_hunk_patch(&diff, &patch, &["--reverse", "--reject"]);
                    } else {
                        self.apply_hunks(&diff, &hs, &["--index", "--reverse"])?;
                    }
                }
                done(format!("Discarded {} hunks", hs.len()))
            }
            (Kind::Reverse, Some(Thing::Hunk(diff, i))) => {
                if !diff.staged {
                    return Err("Cannot reverse unstaged changes".into());
                }
                let atomic = super::options::flag("magit-reverse-atomically", false);
                let mode: &[&str] = if atomic {
                    &["--reverse"]
                } else {
                    &["--reverse", "--reject"]
                };
                self.apply_hunk_with(&diff, i, mode)?;
                done("Reversed hunk".into())
            }
            (Kind::Reverse, Some(Thing::HunkRegion(diff, i, lo, hi))) => {
                if !diff.staged {
                    return Err("Cannot reverse unstaged changes".into());
                }
                let atomic = super::options::flag("magit-reverse-atomically", false);
                let mode: &[&str] = if atomic {
                    &["--reverse"]
                } else {
                    &["--reverse", "--reject"]
                };
                self.apply_hunk_region(&diff, i, lo, hi, mode)?;
                done("Reversed region".into())
            }
            (Kind::Reverse, Some(Thing::Hunks(diff, hs))) => {
                if !diff.staged {
                    return Err("Cannot reverse unstaged changes".into());
                }
                let atomic = super::options::flag("magit-reverse-atomically", false);
                let mode: &[&str] = if atomic {
                    &["--reverse"]
                } else {
                    &["--reverse", "--reject"]
                };
                self.apply_hunks(&diff, &hs, mode)?;
                done(format!("Reversed {} hunks", hs.len()))
            }
            (Kind::Discard, Some(Thing::File(p, Section::Ignored, _))) => {
                let full = self.root.join(&p);
                if !full.exists() {
                    return Err("File changed; refresh and select again".into());
                }
                if trash_enabled() {
                    move_to_trash(&full)?;
                } else if full.is_dir() {
                    std::fs::remove_dir_all(&full).map_err(|e| e.to_string())?;
                } else {
                    std::fs::remove_file(&full).map_err(|e| e.to_string())?;
                }
                done(format!("Deleted {}", label(&p)))
            }
            (kind, Some(Thing::File(p, s, xy))) => {
                let e = fresh(&p, s)?.ok_or("File changed; refresh and select again")?;
                if e.xy != xy {
                    return Err("File changed; refresh and select again".into());
                }
                if kind == Kind::Reverse {
                    let patch = self.staged_patch(&p)?;
                    let atomic = super::options::flag("magit-reverse-atomically", false);
                    let mode: &[&str] = if atomic {
                        &["--reverse"]
                    } else {
                        &["--reverse", "--reject"]
                    };
                    self.apply_patch(&patch, mode)?;
                    return done(format!("Reversed changes in {}", label(&p)));
                }
                self.discard_entry(&e, s)?;
                done(format!("Discarded {}", label(&p)))
            }
            (kind, Some(Thing::Section(s, files))) => {
                let mut failed = vec![];
                let mut count = 0;
                let atomic = super::options::flag("magit-reverse-atomically", false);
                let rev_mode: &[&str] = if atomic {
                    &["--reverse"]
                } else {
                    &["--reverse", "--reject"]
                };
                for p in &files {
                    let Some(e) = fresh(p, s)? else { continue };
                    let r = if kind == Kind::Reverse {
                        self.staged_patch(p)
                            .and_then(|patch| self.apply_patch(&patch, rev_mode))
                    } else {
                        self.discard_entry(&e, s)
                    };
                    match r {
                        Ok(()) => count += 1,
                        Err(err) => failed.push(err),
                    }
                }
                if !failed.is_empty() {
                    return Err(format!("Done for {count} files; {}", failed.join("; ")));
                }
                done(format!("Done for {count} files"))
            }
        }
    }
}
