//! Git operations use original path bytes and never shell interpolation.
use std::ffi::OsString;
use std::io::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

/// magit-toggle-git-debug: failing background Git calls are logged for the
/// process buffer; magit-toggle-subprocess-record logs every call, and
/// magit-toggle-profiling every call with its duration.
pub static DEBUG: AtomicBool = AtomicBool::new(false);
pub static RECORD: AtomicBool = AtomicBool::new(false);
pub static PROFILE: AtomicBool = AtomicBool::new(false);
/// Background Git calls so far (magit-profile-refresh-buffer counts them).
pub static CALLS_COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
type Call = (PathBuf, String, Result<(), String>);
static CALLS: std::sync::Mutex<Vec<Call>> = std::sync::Mutex::new(vec![]);
/// Background Git processes still running (magit-process-kill).
static RUNNING: std::sync::Mutex<Vec<(u32, PathBuf)>> = std::sync::Mutex::new(vec![]);
/// magit-process-kill: interrupt the repository's running background Git
/// processes.
pub fn kill_running(root: &Path) -> usize {
    let pids: Vec<u32> = RUNNING
        .lock()
        .map(|r| {
            r.iter()
                .filter(|(_, p)| p == root)
                .map(|(pid, _)| *pid)
                .collect()
        })
        .unwrap_or_default();
    for pid in &pids {
        // SAFETY: plain signal delivery to a child process id we started.
        unsafe {
            libc::kill(*pid as libc::pid_t, libc::SIGTERM);
        }
    }
    pids.len()
}
/// magit-process-timestamp-format: a process buffer entry's time prefix.
pub fn stamp_line(line: String) -> String {
    match super::options::string("magit-process-timestamp-format", None) {
        Some(f) => format!(
            "{} {line}",
            super::margin::strftime(&f, super::margin::now())
        ),
        None => line,
    }
}
/// magit-git-executable.
pub fn git_executable() -> String {
    super::options::string("magit-git-executable", None).unwrap_or_else(|| "git".into())
}
/// The logged background calls, oldest first, since the last take.
pub fn take_calls() -> Vec<Call> {
    CALLS
        .lock()
        .map(|mut c| std::mem::take(&mut *c))
        .unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repo {
    pub root: PathBuf,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub operation: Option<String>,
    pub branch: String,
    pub upstream: Option<String>,
    pub ahead_behind: Option<String>,
    pub entries: Vec<Entry>,
    /// Headers, stashes and log sections; only status buffers compute these.
    pub extra: super::status::Extra,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub old_path: Option<PathBuf>,
    pub staged: bool,
    pub unstaged: bool,
    pub untracked: bool,
    pub conflict: bool,
    pub xy: String,
}
fn path(bytes: &[u8]) -> PathBuf {
    OsString::from_vec(bytes.to_vec()).into()
}
fn trim_nl(mut bytes: Vec<u8>) -> Vec<u8> {
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    bytes
}
pub fn label(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .flat_map(|c| {
            if c.is_control() {
                c.escape_default().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
        .collect()
}
impl Repo {
    pub fn discover(from: &Path) -> Result<Self, String> {
        let abs = std::path::absolute(from).map_err(|e| e.to_string())?;
        // A visited file's directories may have been removed since it was opened.
        let dir = abs
            .ancestors()
            .find(|p| p.is_dir())
            .unwrap_or(Path::new("."));
        let out = Command::new(git_executable())
            .arg("-C")
            .arg(dir)
            .args(["rev-parse", "--show-toplevel"])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("git: {e}"))?;
        if !out.status.success() {
            return Err("not in a Git repository".into());
        }
        let root = path(&trim_nl(out.stdout))
            .canonicalize()
            .map_err(|e| e.to_string())?;
        Ok(Self { root })
    }
    pub fn command(&self) -> Command {
        let mut c = Command::new(git_executable());
        // magit-git-global-arguments (Fred's own defaults are built in).
        c.args(super::options::strings("magit-git-global-arguments", &[]));
        c.arg("-C").arg(&self.root);
        // Fred owns commit-message editing; continuations accept the existing message.
        c.env("GIT_EDITOR", "true");
        #[cfg(test)]
        if let Some(p) = test_global_config_snapshot() {
            c.env("GIT_CONFIG_GLOBAL", p);
        }
        c
    }
    pub fn run(&self, args: &[OsString], input: Option<&[u8]>) -> Result<Vec<u8>, String> {
        self.run_index(args, input, None)
    }
    pub(super) fn run_index(
        &self,
        args: &[OsString],
        input: Option<&[u8]>,
        index: Option<&Path>,
    ) -> Result<Vec<u8>, String> {
        CALLS_COUNT.fetch_add(1, Ordering::Relaxed);
        let (debug, record, profile) = (
            DEBUG.load(Ordering::Relaxed),
            RECORD.load(Ordering::Relaxed),
            PROFILE.load(Ordering::Relaxed),
        );
        if !(debug || record || profile) {
            return self.run_index_inner(args, input, index);
        }
        let start = std::time::Instant::now();
        let result = self.run_index_inner(args, input, index);
        if record || profile || (debug && result.is_err()) {
            let mut line: String = args
                .iter()
                .map(|a| a.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" ");
            if profile {
                line.push_str(&format!(
                    " [{:.1} ms]",
                    start.elapsed().as_secs_f64() * 1000.0
                ));
            }
            let outcome = result.as_ref().map(|_| ()).map_err(Clone::clone);
            if let Ok(mut calls) = CALLS.lock() {
                calls.push((self.root.clone(), stamp_line(line), outcome));
                let excess = calls.len().saturating_sub(1000);
                calls.drain(..excess);
            }
        }
        result
    }
    fn run_index_inner(
        &self,
        args: &[OsString],
        input: Option<&[u8]>,
        index: Option<&Path>,
    ) -> Result<Vec<u8>, String> {
        let mut cmd = self.command();
        // Background commands own no terminal: fail instead of prompting for
        // credentials (terminal-handoff commands keep interactive auth).
        cmd.env("GIT_TERMINAL_PROMPT", "0");
        cmd.args(args);
        if let Some(index) = index {
            cmd.env("GIT_INDEX_FILE", index);
        }
        cmd.stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            });
        let mut child = cmd.spawn().map_err(|e| format!("git: {e}"))?;
        let pid = child.id();
        if let Ok(mut r) = RUNNING.lock() {
            r.push((pid, self.root.clone()));
        }
        struct Done(u32);
        impl Drop for Done {
            fn drop(&mut self) {
                if let Ok(mut r) = RUNNING.lock() {
                    r.retain(|(p, _)| *p != self.0);
                }
            }
        }
        let _done = Done(pid);
        // Feed stdin concurrently: a hook may emit output before consuming input.
        let writer = input.map(|data| {
            let mut stdin = child.stdin.take().expect("piped stdin");
            let bytes = data.to_vec();
            std::thread::spawn(move || stdin.write_all(&bytes))
        });
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        if let Some(w) = writer {
            let _ = w.join();
        }
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr[..out.stderr.len().min(16384)]);
            return Err(format!("git ({}): {}", out.status, stderr.trim()));
        }
        Ok(out.stdout)
    }
    /// Run git with `LC_ALL=C` and return `(exit_code, stdout, stderr)` without
    /// treating non-zero exit codes as errors (for `magit--run-git-stash` and
    /// `git apply --3way/--reject`). Tracks `CALLS_COUNT`, `RUNNING` and `CALLS`.
    pub fn run_status(
        &self,
        args: &[&str],
        input: Option<&[u8]>,
    ) -> Result<(i32, Vec<u8>, Vec<u8>), String> {
        CALLS_COUNT.fetch_add(1, Ordering::Relaxed);
        let (debug, record, profile) = (
            DEBUG.load(Ordering::Relaxed),
            RECORD.load(Ordering::Relaxed),
            PROFILE.load(Ordering::Relaxed),
        );
        let start = (debug || record || profile).then(std::time::Instant::now);
        let mut cmd = self.command();
        cmd.env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            });
        let mut child = cmd.spawn().map_err(|e| format!("git: {e}"))?;
        let pid = child.id();
        if let Ok(mut r) = RUNNING.lock() {
            r.push((pid, self.root.clone()));
        }
        struct Done(u32);
        impl Drop for Done {
            fn drop(&mut self) {
                if let Ok(mut r) = RUNNING.lock() {
                    r.retain(|(p, _)| *p != self.0);
                }
            }
        }
        let _done = Done(pid);
        let writer = input.map(|data| {
            let mut stdin = child.stdin.take().expect("piped stdin");
            let bytes = data.to_vec();
            std::thread::spawn(move || stdin.write_all(&bytes))
        });
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        if let Some(w) = writer {
            let _ = w.join();
        }
        let code = out.status.code().unwrap_or(-1);
        if let Some(start) = start
            && (record || profile || (debug && code != 0))
        {
            let mut line = args.join(" ");
            if profile {
                line.push_str(&format!(
                    " [{:.1} ms]",
                    start.elapsed().as_secs_f64() * 1000.0
                ));
            }
            let outcome = if code == 0 {
                Ok(())
            } else {
                Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
            };
            if let Ok(mut calls) = CALLS.lock() {
                calls.push((self.root.clone(), stamp_line(line), outcome));
                let excess = calls.len().saturating_sub(1000);
                calls.drain(..excess);
            }
        }
        Ok((code, out.stdout, out.stderr))
    }
    /// A background network read: ssh may not prompt (passphrase, host key)
    /// either, so BatchMode is added to the user's own ssh command.
    pub fn read_network(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        let ssh = self
            .read(&["config", "--get", "core.sshCommand"])
            .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "ssh".into());
        let mut full = vec![
            "-c".to_owned(),
            format!("core.sshCommand={ssh} -o BatchMode=yes"),
        ];
        full.extend(args.iter().map(|s| s.to_string()));
        let mut cmd = self.command();
        cmd.env("GIT_TERMINAL_PROMPT", "0").args(&full);
        // GIT_SSH_COMMAND outranks core.sshCommand: extend it the same way.
        if let Ok(env) = std::env::var("GIT_SSH_COMMAND") {
            cmd.env("GIT_SSH_COMMAND", format!("{env} -o BatchMode=yes"));
        }
        let out = cmd
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("git: {e}"))?;
        if out.status.success() {
            Ok(out.stdout)
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
        }
    }
    pub fn read(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        self.run(&args.iter().map(OsString::from).collect::<Vec<_>>(), None)
    }
    pub fn status(&self) -> Result<Snapshot, String> {
        // magit-status-show-untracked-files: repo-local git config
        // `status.showUntrackedFiles` overrides the global option (magit-status.el:166-172).
        let git_entry = self.root.join(".git");
        let check_local = git_entry.is_file()
            || std::fs::read_to_string(git_entry.join("config")).is_ok_and(|c| {
                let lo = c.to_ascii_lowercase();
                lo.contains("showuntrackedfiles") || lo.contains("[include")
            });
        let local_git = check_local
            .then(|| {
                self.read(&["config", "--local", "--get", "status.showUntrackedFiles"])
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o).trim().to_ascii_lowercase())
            })
            .flatten();
        let untracked = match local_git.as_deref() {
            Some("no" | "off" | "false" | "0") => "--untracked-files=no",
            Some("all") => "--untracked-files=all",
            Some("normal" | "yes" | "on" | "true" | "1") => "--untracked-files=normal",
            _ => match super::options::value("magit-status-show-untracked-files") {
                Some(toml::Value::Boolean(false)) => "--untracked-files=no",
                Some(toml::Value::String(s))
                    if matches!(
                        s.to_ascii_lowercase().as_str(),
                        "no" | "off" | "false" | "0"
                    ) =>
                {
                    "--untracked-files=no"
                }
                Some(toml::Value::String(s)) if s.eq_ignore_ascii_case("all") => {
                    "--untracked-files=all"
                }
                _ => "--untracked-files=normal",
            },
        };
        let data = self.read(&["status", "--porcelain=v2", "--branch", "-z", untracked])?;
        let mut snapshot = Self::parse_status(&data)?;
        snapshot.operation = self.active_workflow()?.map(str::to_owned);
        Ok(snapshot)
    }
    pub fn parse_status(data: &[u8]) -> Result<Snapshot, String> {
        let mut records = data.split(|b| *b == 0);
        let mut s = Snapshot::default();
        while let Some(rec) = records.next() {
            if let Some(h) = rec.strip_prefix(b"# branch.head ") {
                s.branch = String::from_utf8_lossy(h).into();
            } else if let Some(h) = rec.strip_prefix(b"# branch.upstream ") {
                s.upstream = Some(String::from_utf8_lossy(h).into());
            } else if let Some(h) = rec.strip_prefix(b"# branch.ab ") {
                s.ahead_behind = Some(String::from_utf8_lossy(h).into());
            } else if matches!(rec.first(), Some(b'1' | b'2' | b'u' | b'?')) {
                let n = match rec[0] {
                    b'1' => 9,
                    b'2' => 10,
                    b'u' => 11,
                    _ => 2,
                };
                let fields: Vec<_> = rec.splitn(n, |b| *b == b' ').collect();
                if fields.len() != n {
                    return Err("invalid Git status output".into());
                }
                let untracked = rec[0] == b'?';
                let conflict = rec[0] == b'u';
                let xy = if untracked {
                    b"??".as_slice()
                } else {
                    fields[1]
                };
                if xy.len() != 2 {
                    return Err("invalid Git status flags".into());
                }
                let old_path = if rec[0] == b'2' {
                    Some(path(records.next().ok_or("missing rename source")?))
                } else {
                    None
                };
                s.entries.push(Entry {
                    path: path(fields[n - 1]),
                    old_path,
                    staged: !untracked && !conflict && xy[0] != b'.',
                    unstaged: !untracked && !conflict && xy[1] != b'.',
                    untracked,
                    conflict,
                    xy: String::from_utf8_lossy(xy).into(),
                });
            }
        }
        if s.branch == "(detached)" {
            s.branch = "detached HEAD".into();
        }
        Ok(s)
    }
    pub fn path_args(&self, args: &[&str], path: &Path) -> Vec<OsString> {
        let mut a: Vec<_> = args.iter().map(OsString::from).collect();
        a.push("--".into());
        a.push(literal_pathspec(path));
        a
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub start: usize,
    pub end: usize,
    pub line: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diff {
    pub path: PathBuf,
    pub staged: bool,
    pub args: Vec<String>,
    pub bytes: Vec<u8>,
    pub hunks: Vec<Hunk>,
}
impl Repo {
    pub fn stage_file(&self, path: &Path) -> Result<(), String> {
        self.run(&self.path_args(&["add", "-A"], path), None)
            .map(|_| ())
    }
    pub fn unstage_file(&self, path: &Path) -> Result<(), String> {
        if self.read(&["rev-parse", "--verify", "HEAD"]).is_ok() {
            let mut args = self.path_args(&["reset", "-q", "HEAD"], path);
            if let Some(old) = self
                .status()?
                .entries
                .iter()
                .find(|e| e.path == path)
                .and_then(|e| e.old_path.clone())
            {
                args.push(literal_pathspec(&old));
            }
            self.run(&args, None).map(|_| ())
        } else {
            self.run(
                &self.path_args(&["rm", "--cached", "-f", "--ignore-unmatch"], path),
                None,
            )
            .map(|_| ())
        }
    }
    pub fn diff(&self, path: &Path, staged: bool) -> Result<Diff, String> {
        self.diff_with_args(path, staged, &[])
    }
    pub fn diff_with_args(
        &self,
        path: &Path,
        staged: bool,
        extra: &[String],
    ) -> Result<Diff, String> {
        let mut a: Vec<&str> = vec![
            "-c",
            "diff.noprefix=false",
            "diff",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "--no-relative",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-renames",
        ];
        for x in extra {
            if !x.starts_with("-- ")
                && x != "--stat"
                && x != "--show-signature"
                && x != "--no-ext-diff"
                && x != "--cached"
            {
                a.push(x.as_str());
            }
        }
        if staged {
            a.push("--cached");
        }
        let bytes = self.run(&self.path_args(&a, path), None)?;
        let mut hunks: Vec<Hunk> = vec![];
        let mut offset = 0;
        for line in bytes.split_inclusive(|b| *b == b'\n') {
            if line.starts_with(b"@@ ") || line.starts_with(b"@@@ ") {
                if let Some(h) = hunks.last_mut() {
                    h.end = offset;
                }
                let header = String::from_utf8_lossy(line);
                let target = header
                    .split_whitespace()
                    .find_map(|w| w.strip_prefix('+'))
                    .and_then(|w| w.split(',').next())
                    .and_then(|n| n.parse::<usize>().ok())
                    .unwrap_or(1);
                hunks.push(Hunk {
                    start: offset,
                    end: bytes.len(),
                    line: target.saturating_sub(1),
                });
            }
            offset += line.len();
        }
        Ok(Diff {
            path: path.to_path_buf(),
            staged,
            args: extra.to_vec(),
            bytes,
            hunks,
        })
    }
    pub fn apply_hunk(&self, diff: &Diff, hunk: usize) -> Result<(), String> {
        let mut args: Vec<&str> = vec!["--cached"];
        if diff.staged {
            args.push("--reverse");
        }
        self.apply_hunk_with(diff, hunk, &args)
    }
    /// Apply one hunk of DIFF with these `git apply` arguments (--cached,
    /// --index, --reverse), after checking it still matches the repository.
    pub fn apply_hunk_with(&self, diff: &Diff, hunk: usize, mode: &[&str]) -> Result<(), String> {
        let patch = self.verified_hunk_patch(diff, &[hunk])?;
        self.run_hunk_patch(diff, &patch, mode)
    }
    /// Build and freshness-verify a patch for one or more hunks of `diff`.
    pub fn verified_hunk_patch(&self, diff: &Diff, hunks: &[usize]) -> Result<Vec<u8>, String> {
        let status = self.status()?;
        let entry = status
            .entries
            .iter()
            .find(|e| e.path == diff.path)
            .ok_or("file changed; refresh and select again")?;
        if entry.conflict || entry.old_path.is_some() {
            return Err("use whole-file staging for conflicts or renames".into());
        }
        let current = self.diff_with_args(&diff.path, diff.staged, &diff.args)?;
        if current != *diff {
            return Err("repository changed; refresh and select the hunk again".into());
        }
        let header_end = diff.hunks.first().ok_or("no hunk")?.start;
        let mut patch = diff.bytes[..header_end].to_vec();
        for &i in hunks {
            let h = diff
                .hunks
                .get(i)
                .ok_or("no textual hunk; use the whole-file operation")?;
            patch.extend_from_slice(&diff.bytes[h.start..h.end]);
        }
        Ok(patch)
    }
    /// Build and freshness-verify a partial sub-hunk patch for lines `lo..=hi`.
    pub fn verified_hunk_region_patch(
        &self,
        diff: &Diff,
        hunk: usize,
        lo: usize,
        hi: usize,
        reverse: bool,
    ) -> Result<Vec<u8>, String> {
        let status = self.status()?;
        let entry = status
            .entries
            .iter()
            .find(|e| e.path == diff.path)
            .ok_or("file changed; refresh and select again")?;
        if entry.conflict || entry.old_path.is_some() {
            return Err("use whole-file staging for conflicts or renames".into());
        }
        let current = self.diff_with_args(&diff.path, diff.staged, &diff.args)?;
        if current != *diff {
            return Err("repository changed; refresh and select the hunk again".into());
        }
        let h = diff
            .hunks
            .get(hunk)
            .ok_or("no textual hunk; use the whole-file operation")?;
        let header_end = diff.hunks.first().ok_or("no hunk")?.start;
        let raw_hunk = diff.bytes[h.start..h.end]
            .strip_suffix(b"\n")
            .unwrap_or(&diff.bytes[h.start..h.end]);
        let hunk_lines: Vec<&[u8]> = raw_hunk.split(|b| *b == b'\n').collect();
        super::diff::hunk_region_patch(&diff.bytes[..header_end], &hunk_lines, lo, hi, reverse)
    }
    /// Run `git apply` on a pre-verified patch with `mode` flags (`--reject` skips `--check`).
    pub fn run_hunk_patch(&self, diff: &Diff, patch: &[u8], mode: &[&str]) -> Result<(), String> {
        let mut args: Vec<OsString> = ["apply", "--recount", "--whitespace=nowarn"]
            .iter()
            .map(OsString::from)
            .collect();
        if diff.args.iter().any(|a| a == "-U0" || a == "--unified=0") {
            args.push("--unidiff-zero".into());
        }
        args.extend(mode.iter().map(OsString::from));
        if !mode.contains(&"--reject") {
            let mut check = args.clone();
            check.push("--check".into());
            self.run(&check, Some(patch))?;
        }
        self.run(&args, Some(patch)).map(|_| ())
    }
    /// Apply a partial line range `lo..=hi` (0-based within the hunk, 0 = `@@`)
    /// of one hunk, or multiple hunks (`hunks`) of `diff`.
    pub fn apply_hunk_region(
        &self,
        diff: &Diff,
        hunk: usize,
        lo: usize,
        hi: usize,
        mode: &[&str],
    ) -> Result<(), String> {
        let reverse = mode.contains(&"--reverse");
        let patch = self.verified_hunk_region_patch(diff, hunk, lo, hi, reverse)?;
        self.run_hunk_patch(diff, &patch, mode)
    }
    /// Apply multiple hunks of `diff` in one `git apply` invocation.
    pub fn apply_hunks(&self, diff: &Diff, hunks: &[usize], mode: &[&str]) -> Result<(), String> {
        let patch = self.verified_hunk_patch(diff, hunks)?;
        self.run_hunk_patch(diff, &patch, mode)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub id: String,
    pub subject: String,
    pub author: String,
    pub date: String,
    /// The refs at the commit, as magit-format-ref-labels shows them.
    pub refs: String,
}
/// magit-format-ref-labels over git's %D: "HEAD -> main, origin/HEAD,
/// tag: v1" shows "main v1"; a detached HEAD is "@".
pub fn ref_labels(decoration: &str) -> String {
    decoration
        .split(", ")
        .filter(|d| !d.is_empty() && !d.ends_with("/HEAD") && !d.starts_with("refs/bisect/"))
        .map(|d| match d {
            "HEAD" => "@",
            d => d
                .strip_prefix("HEAD -> ")
                .or_else(|| d.strip_prefix("tag: "))
                .unwrap_or(d),
        })
        .collect::<Vec<_>>()
        .join(" ")
}
#[derive(Clone, Debug)]
pub struct GitInvocation {
    pub expected_head: Option<String>,
    pub repo: Repo,
    pub args: Vec<OsString>,
    pub input: Option<Vec<u8>>,
    pub draft: Option<PathBuf>,
    pub draft_stamp: Option<crate::fileio::FileStamp>,
    /// Let Git open an editor (Fred itself, like with-editor) in the terminal.
    pub editor: bool,
    /// Extra environment for the command (GIT_COMMITTER_DATE ...).
    pub env: Vec<(String, String)>,
    /// Work to finish after the terminal command succeeds.
    pub after: Option<After>,
}
#[cfg(test)]
thread_local! {
    /// Per-test-thread override for `GIT_CONFIG_GLOBAL` so `--global` config tests
    /// never touch the real `~/.gitconfig` and never race across parallel tests.
    static TEST_GLOBAL_CONFIG: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
pub fn set_test_global_config(path: Option<PathBuf>) {
    TEST_GLOBAL_CONFIG.with(|c| *c.borrow_mut() = path);
}
pub fn test_global_config_snapshot() -> Option<PathBuf> {
    #[cfg(test)]
    return TEST_GLOBAL_CONFIG.with(|c| c.borrow().clone());
    #[cfg(not(test))]
    None
}
pub fn test_global_config_install(path: Option<PathBuf>) {
    #[cfg(test)]
    TEST_GLOBAL_CONFIG.with(|c| *c.borrow_mut() = path);
    #[cfg(not(test))]
    let _ = path;
}

/// What follows a successful terminal Git command.
#[derive(Clone, Debug)]
pub enum After {
    /// magit-clone-internal's sentinel.
    Clone(super::clone::After),
    /// Another terminal Git command (fetch, then checkout FETCH_HEAD).
    Git(Vec<String>),
    /// Temporary file to remove once the terminal Git command finishes (pass or fail).
    RemoveFile(PathBuf),
    /// magit-delete-remote-branch-sentinel: if `git push --delete` fails because
    /// remote branch(es) no longer exist on the remote, prune local tracking refs.
    /// Stores `(remote, Vec<(local_tracking_ref, remote_ref)>)`.
    DeleteRemoteFallback(String, Vec<(String, String)>),
    /// magit-tag-release sentinel: open `magit-refs-mode` focused on this ref.
    ShowRefs(String),
}
impl Repo {
    pub fn file_history(&self, file: &Path, follow: bool) -> Result<Vec<Commit>, String> {
        if file.as_os_str().is_empty()
            || file
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
            || self.root.join(file).is_dir()
        {
            return Err("file history requires a repository-relative file".into());
        }
        self.history_for(Some(file), follow)
    }
    pub fn history(&self) -> Result<Vec<Commit>, String> {
        self.history_for(None, false)
    }
    fn history_for(&self, file: Option<&Path>, follow: bool) -> Result<Vec<Commit>, String> {
        if self.read(&["rev-parse", "--verify", "HEAD"]).is_err() {
            return Ok(vec![]);
        }
        let mut args = vec![
            "log",
            "-100",
            "--format=%H%x00%s%x00%an%x00%ad%x00",
            "--date=short",
        ];
        if follow && file.is_some() {
            args.push("--follow");
        }
        args.push("HEAD");
        let args = if let Some(file) = file {
            self.path_args(&args, file)
        } else {
            args.iter().map(OsString::from).collect()
        };
        let bytes = self.run(&args, None)?;
        let mut fields = bytes.split(|b| *b == 0);
        let mut commits = vec![];
        while let Some(id) = fields.next() {
            let id = String::from_utf8_lossy(id).trim().to_owned();
            if id.is_empty() {
                continue;
            }
            let subject = String::from_utf8_lossy(fields.next().ok_or("invalid log")?).into();
            let author = String::from_utf8_lossy(fields.next().ok_or("invalid log")?).into();
            let date = String::from_utf8_lossy(fields.next().ok_or("invalid log")?).into();
            commits.push(Commit {
                refs: String::new(),
                id,
                subject,
                author,
                date,
            });
        }
        Ok(commits)
    }
    pub fn branches(&self) -> Result<Vec<String>, String> {
        let bytes = self.read(&["for-each-ref", "--format=%(refname:short)", "refs/heads/"])?;
        Ok(String::from_utf8_lossy(&bytes)
            .lines()
            .map(str::to_owned)
            .collect())
    }
    /// magit-revision-mode's buffer: the heading, magit-revision-headers-format,
    /// related refs, the message, notes, then the diffstat and diff.
    pub fn commit_patch(&self, id: &str) -> Result<Vec<u8>, String> {
        self.commit_patch_with_explicit_args(id, &[], true)
    }
    pub fn commit_patch_with_args(&self, id: &str, args: &[String]) -> Result<Vec<u8>, String> {
        self.commit_patch_with_explicit_args(id, args, false)
    }
    pub fn commit_patch_with_explicit_args(
        &self,
        id: &str,
        args: &[String],
        default_when_empty: bool,
    ) -> Result<Vec<u8>, String> {
        use super::options;
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("invalid commit hash".into());
        }
        let fmt = |f: &str| -> Result<String, String> {
            Ok(String::from_utf8_lossy(&self.read(&[
                "log",
                "-1",
                "--no-walk",
                &format!("--format={f}"),
                id,
                "--",
            ])?)
            .into_owned())
        };
        let mut out = String::new();
        // magit-insert-revision-headers: ref labels, then the full hash.
        let refs = ref_labels(fmt("%D")?.trim());
        let full = fmt("%H")?.trim().to_owned();
        if refs.is_empty() {
            out.push_str(&format!("{full}\n"));
        } else {
            out.push_str(&format!("{refs} {full}\n"));
        }
        let headers = options::string(
            "magit-revision-headers-format",
            Some(
                "Author:     %aN <%aE>\nAuthorDate: %ad\nCommit:     %cN <%cE>\nCommitDate: %cd\n",
            ),
        )
        .unwrap_or_default();
        if !headers.is_empty() {
            let h = fmt(&headers)?;
            out.push_str(h.trim_end_matches('\n'));
            out.push('\n');
        }
        // magit-insert-revision-headers ends with a blank line before the
        // related refs.
        let related_start = out.len();
        out.push('\n');
        // magit-revision-insert-related-refs: t, mixed, all or nil.
        let related = match options::value("magit-revision-insert-related-refs") {
            Some(toml::Value::Boolean(false)) => None,
            Some(toml::Value::String(s)) => Some(s),
            _ => Some("t".to_owned()),
        };
        if let Some(related) = related {
            let shown = |sym: &str| match options::value(
                "magit-revision-insert-related-refs-display-alist",
            ) {
                Some(toml::Value::Table(t)) => t.get(sym).and_then(|v| v.as_bool()).unwrap_or(true),
                _ => true,
            };
            if shown("parents") {
                let parents = fmt("%P")?;
                for p in parents.split_whitespace() {
                    let line = String::from_utf8_lossy(&self.read(&[
                        "log",
                        "-1",
                        "--format=%h %s",
                        p,
                        "--",
                    ])?)
                    .trim()
                    .to_owned();
                    out.push_str(&format!("Parent:     {line}\n"));
                }
            }
            let branches = |arg: &str, remote: bool| -> Vec<String> {
                let mut argv = vec!["branch", "--format=%(refname:short)", arg, id];
                if remote {
                    argv.insert(1, "-a");
                }
                self.read(&argv)
                    .map(|o| {
                        String::from_utf8_lossy(&o)
                            .lines()
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default()
            };
            for (sym, arg, title, remote) in [
                ("merged", "--merged", "Merged", related == "all"),
                (
                    "contained",
                    "--contains",
                    "Contained",
                    related == "all" || related == "mixed",
                ),
            ] {
                let refs = if shown(sym) {
                    branches(arg, remote)
                } else {
                    vec![]
                };
                if !refs.is_empty() {
                    out.push_str(&format!(
                        "{title}:{}{}\n",
                        " ".repeat(11 - title.len()),
                        refs.join(" ")
                    ));
                }
            }
            if shown("follows")
                && let Ok(d) = self.read(&["describe", "--long", "--tags", id])
            {
                let d = String::from_utf8_lossy(&d).trim().to_owned();
                let mut parts = d.rsplitn(3, '-');
                let (_, n, tag) = (parts.next(), parts.next(), parts.next());
                if let (Some(tag), Some(n)) = (tag, n) {
                    out.push_str(&format!("Follows:    {tag} ({n})\n"));
                }
            }
            if shown("precedes")
                && let Ok(d) = self.read(&["describe", "--contains", id])
            {
                let d = String::from_utf8_lossy(&d).trim().to_owned();
                let tag = d.split(['~', '^']).next().unwrap_or("").to_owned();
                let current = self
                    .read(&["describe", "--tags", "--exact-match", id])
                    .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                    .unwrap_or_default();
                if !tag.is_empty() && tag != current {
                    let n = self
                        .read(&["rev-list", "--count", &format!("{id}..{tag}")])
                        .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                        .unwrap_or_default();
                    out.push_str(&format!("Precedes:   {tag} ({n})\n"));
                }
            }
        }
        // A blank line ends the related refs, when there are any.
        if out.len() > related_start + 1 {
            out.push('\n');
        }
        // magit-insert-revision-message, with magit-revision-fill-summary-line.
        let message = fmt("%B")?;
        let mut lines = message.trim_end().lines();
        if let Some(summary) = lines.next() {
            let width = match options::value("magit-revision-fill-summary-line") {
                Some(toml::Value::Integer(n)) => Some(n.max(1) as usize),
                Some(toml::Value::Boolean(true)) => Some(70),
                _ => None,
            };
            out.push_str(&fill(summary, width));
        }
        for l in lines {
            out.push_str(l);
            out.push('\n');
        }
        // magit-insert-revision-notes: render core.notesRef and all active notes.displayRef refs.
        for nref in self.active_notes_refs() {
            let Ok(notes) = self.read(&[
                "-c",
                &format!("core.notesRef={nref}"),
                "notes",
                "show",
                "--end-of-options",
                id,
            ]) else {
                continue;
            };
            let notes = String::from_utf8_lossy(&notes);
            if !notes.trim().is_empty() {
                if nref == "refs/notes/commits" {
                    out.push_str("\nNotes:\n");
                } else {
                    let short = nref.strip_prefix("refs/notes/").unwrap_or(&nref);
                    out.push_str(&format!("\nNotes ({short}):\n"));
                }
                for l in notes.trim_end().lines() {
                    out.push_str(&format!("    {l}\n"));
                }
            }
        }
        out.push('\n');
        let mut bytes = out.into_bytes();
        // magit-insert-revision-diff (magit-show-commit's --stat by default),
        // with magit-diff-extra-stat-arguments.
        let mut show: Vec<String> = ["-c", "core.quotePath=false", "show", "--format="]
            .map(String::from)
            .to_vec();
        let files: Vec<String> = args
            .iter()
            .filter_map(|a| a.strip_prefix("-- "))
            .flat_map(|s| super::status::split_filter_paths(&self.root, s))
            .collect();
        let flags: Vec<&str> = args
            .iter()
            .filter(|a| !a.starts_with("-- "))
            .map(String::as_str)
            .collect();
        if flags.is_empty() && default_when_empty {
            show.push("--stat".into());
            show.extend(options::strings("magit-diff-extra-stat-arguments", &[]));
            show.push("--no-ext-diff".into());
        } else {
            if flags.contains(&"--stat") {
                show.push("--stat".into());
                show.extend(options::strings("magit-diff-extra-stat-arguments", &[]));
            }
            for f in &flags {
                if *f != "--stat" {
                    show.push((*f).to_owned());
                }
            }
        }
        show.extend(
            [
                "-p",
                "--no-textconv",
                "--no-color",
                "--src-prefix=a/",
                "--dst-prefix=b/",
                id,
                "--",
            ]
            .map(String::from),
        );
        for f in &files {
            show.push(format!(":(literal){f}"));
        }
        let show: Vec<&str> = show.iter().map(String::as_str).collect();
        bytes.extend(self.read(&show)?);
        Ok(bytes)
    }
    pub fn commit_invocation(
        &self,
        message: Vec<u8>,
        draft: PathBuf,
    ) -> Result<GitInvocation, String> {
        let cleanup = self
            .read(&["config", "--get", "commit.cleanup"])
            .ok()
            .map(|o| String::from_utf8_lossy(&o).trim().to_ascii_lowercase())
            .unwrap_or_default();
        let (cleanup_arg, cleaned) = match cleanup.as_str() {
            "verbatim" => {
                if message.is_empty() {
                    return Err("empty commit message".into());
                }
                ("--cleanup=verbatim", message)
            }
            "whitespace" => {
                if message.iter().all(|b| b.is_ascii_whitespace()) {
                    return Err("empty commit message".into());
                }
                ("--cleanup=whitespace", message)
            }
            "scissors" => {
                let cc = super::message::comment_char(Some(self));
                let body = match std::str::from_utf8(&message) {
                    Ok(text) => {
                        let kept: Vec<&str> = text
                            .lines()
                            .take_while(|l| !super::message::is_scissors(l, cc))
                            .collect();
                        let s = kept.join("\n");
                        if s.trim().is_empty() {
                            return Err("empty commit message".into());
                        }
                        format!("{s}\n").into_bytes()
                    }
                    Err(_) => {
                        if message.iter().all(|b| b.is_ascii_whitespace()) {
                            return Err("empty commit message".into());
                        }
                        message
                    }
                };
                ("--cleanup=scissors", body)
            }
            _ => {
                let raw_cc = self
                    .read(&["config", "--get", "core.commentChar"])
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                    .unwrap_or_default();
                let cleaned = match std::str::from_utf8(&message) {
                    Ok(text) if raw_cc.eq_ignore_ascii_case("auto") => {
                        // core.commentChar=auto: do not blindly strip `#` lines; strip
                        // from a scissors line if present, else let Git clean up.
                        let kept: Vec<&str> = text
                            .lines()
                            .take_while(|l| !super::message::is_scissors(l, '#'))
                            .collect();
                        let s = kept.join("\n");
                        if s.trim().is_empty() {
                            return Err("empty commit message".into());
                        }
                        format!("{s}\n").into_bytes()
                    }
                    Ok(text) => {
                        let cc = super::message::comment_char(Some(self));
                        let Some(body) = super::message::buffer_message_with_cc(text, cc) else {
                            return Err("empty commit message".into());
                        };
                        body.into_bytes()
                    }
                    Err(_) => {
                        if message.iter().all(|b| b.is_ascii_whitespace()) {
                            return Err("empty commit message".into());
                        }
                        message
                    }
                };
                (
                    if raw_cc.eq_ignore_ascii_case("auto") {
                        "--cleanup=whitespace"
                    } else {
                        "--cleanup=strip"
                    },
                    cleaned,
                )
            }
        };
        let draft_stamp = crate::fileio::load(&draft)?.stamp;
        Ok(GitInvocation {
            expected_head: None,
            draft_stamp,
            repo: self.clone(),
            args: ["commit", cleanup_arg, "-F", "-"]
                .iter()
                .map(OsString::from)
                .collect(),
            input: Some(cleaned),
            draft: Some(draft),
            editor: false,
            env: vec![],
            after: None,
        })
    }
}

impl GitInvocation {
    /// The actual Git subcommand, skipping leading `-c key=val` pairs.
    pub fn subcommand(&self) -> Option<&str> {
        let mut i = 0;
        while i < self.args.len() {
            if self.args[i] == "-c" {
                i += 2;
                continue;
            }
            return self.args[i].to_str();
        }
        None
    }
    pub fn validate(&self) -> Result<(), String> {
        if let Some(expected) = &self.expected_head {
            let head = self.repo.read(&["rev-parse", "--verify", "HEAD"])?;
            if String::from_utf8_lossy(&head).trim() != expected {
                return Err("HEAD changed; reopen amend/reword for the current commit".into());
            }
        }
        Ok(())
    }
}

pub fn literal_pathspec(path: &Path) -> OsString {
    let mut bytes = b":(literal)".to_vec();
    bytes.extend_from_slice(path.as_os_str().as_bytes());
    OsString::from_vec(bytes)
}

/// fill-region for a summary line: wrapped at WIDTH (None leaves it).
fn fill(line: &str, width: Option<usize>) -> String {
    let Some(width) = width else {
        return format!("{line}\n");
    };
    let mut out = String::new();
    let mut cur = String::new();
    for word in line.split_whitespace() {
        if !cur.is_empty() && cur.chars().count() + 1 + word.chars().count() > width {
            out.push_str(&cur);
            out.push('\n');
            cur.clear();
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
    }
    out.push_str(&cur);
    out.push('\n');
    out
}
