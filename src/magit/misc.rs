//! magit-git-command (magit.el), magit-reset-quickly, magit-remote-set-head
//! and -unset-head.
use super::Question;
use super::branch::Next;
use super::repo::Repo;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// Run a git subcommand: in the repository root, or this directory.
    GitCommand {
        topdir: bool,
    },
    /// The same, run in this directory relative to the toplevel (git -C).
    GitCommandIn(std::path::PathBuf),
    ResetQuickly,
    /// magit-clean: untracked (0), untracked and ignored (1), ignored only (2).
    Clean(u8),
    /// magit-find-git-config-file.
    GitConfigFile,
    RemoteSetHead,
    RemoteSetHeadAsk,
    RemoteSetHeadBranch(String),
    RemoteUnsetHead,
    /// magit-stage-files (ignored files too when true) / magit-unstage-files.
    StageFiles(bool),
    UnstageFiles,
    /// magit-show-commit-removing-file.
    RemovingFile,
    /// magit-log-move-to-revision's question (answered by the session).
    LogJump,
    /// magit-shell-command(-topdir): in the repository root, or this directory.
    ShellCommand {
        topdir: bool,
    },
    ShellCommandIn(std::path::PathBuf),
    /// magit-run's Launch group: gitk (with arguments) or git gui.
    Gitk(&'static str),
    GitGui,
    /// magit-run-git-gui-blame: file and line from the visited file.
    GitGuiBlame(std::path::PathBuf, usize),
    /// magit-debug-git-executable.
    DebugGit,
    /// magit-do-async-shell-command on this repository-relative file.
    AsyncShell(std::path::PathBuf),
    /// magit-repolist: act on all listed repositories (fetch when true)?
    RepolistAll(bool),
    /// magit-repolist-find-file-other-frame's file name.
    RepolistFile,
}

/// Quote a word for sh.
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// magit-completing-read-multiple: comma-separated repository-relative files.
fn files(answer: &str) -> Result<Vec<std::ffi::OsString>, String> {
    let mut out = vec![];
    for f in answer.split(',').map(str::trim).filter(|f| !f.is_empty()) {
        out.push(super::repo::literal_pathspec(&super::blob::relative(f)?));
    }
    if out.is_empty() {
        return Err("No file selected".into());
    }
    Ok(out)
}

/// split-string-shell-command: words, with '...' and "..." quoting and
/// backslash escapes.
pub fn split_words(s: &str) -> Result<Vec<String>, String> {
    let mut words = vec![];
    let mut word = String::new();
    let mut started = false;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                started = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => word.push(c),
                        None => return Err("unterminated '".into()),
                    }
                }
            }
            '"' => {
                started = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => word.push(chars.next().ok_or("trailing \\")?),
                        Some(c) => word.push(c),
                        None => return Err("unterminated \"".into()),
                    }
                }
            }
            '\\' => {
                started = true;
                word.push(chars.next().ok_or("trailing \\")?);
            }
            c if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => {
                started = true;
                word.push(c);
            }
        }
    }
    if started {
        words.push(word);
    }
    Ok(words)
}

impl Repo {
    pub fn misc_prompts(&self, op: &Op, at_point: Option<String>) -> (Vec<String>, Vec<String>) {
        match op {
            Op::GitCommand { .. } | Op::GitCommandIn(_) => {
                (vec!["git ".into()], vec![String::new()])
            }
            Op::ResetQuickly => {
                let here = self
                    .current_branch()
                    .unwrap_or_else(|_| "detached head".into());
                let d = at_point.unwrap_or_default();
                let suffix = if d.is_empty() {
                    String::new()
                } else {
                    format!(" (default {d})")
                };
                (vec![format!("Reset {here} to{suffix}: ")], vec![d])
            }
            Op::Clean(n) => {
                let what = ["untracked", "untracked and ignored", "ignored"][*n as usize % 3];
                (
                    vec![format!("Remove {what} files? (yes or no) ")],
                    vec![String::new()],
                )
            }
            Op::GitConfigFile
            | Op::Gitk(_)
            | Op::GitGui
            | Op::GitGuiBlame(..)
            | Op::DebugGit
            | Op::RepolistAll(_)
            | Op::RepolistFile => (vec![], vec![]),
            Op::ShellCommand { .. } | Op::ShellCommandIn(_) => {
                // magit-shell-command-verbose-prompt names the directory.
                let prompt = if super::options::flag("magit-shell-command-verbose-prompt", true) {
                    let dir = match op {
                        Op::ShellCommandIn(d) => self.root.join(d),
                        _ => self.root.clone(),
                    };
                    format!("Async shell command in {}: ", dir.display())
                } else {
                    "Async shell command: ".into()
                };
                (vec![prompt], vec![String::new()])
            }
            Op::AsyncShell(file) => (
                vec![format!("& on {}: ", file.display())],
                vec![String::new()],
            ),
            Op::RemovingFile => {
                let d = at_point.unwrap_or_default();
                let suffix = if d.is_empty() {
                    String::new()
                } else {
                    format!(" (default {d})")
                };
                (
                    vec![format!("Show commit removing file{suffix}: ")],
                    vec![d],
                )
            }
            Op::LogJump => {
                // The commit at point (its fixup target), else the branch.
                let d = at_point
                    .and_then(|c| self.fixup_target(&c))
                    .or_else(|| self.current_branch().ok())
                    .unwrap_or_default();
                (vec![format!("In log, jump to (default {d}): ")], vec![d])
            }
            Op::StageFiles(_) | Op::UnstageFiles => {
                let d = at_point.unwrap_or_default();
                let verb = match op {
                    Op::StageFiles(true) => "Stage ignored file,s",
                    Op::StageFiles(false) => "Stage file,s",
                    _ => "Unstage file,s",
                };
                let suffix = if d.is_empty() {
                    String::new()
                } else {
                    format!(" (default {d})")
                };
                (vec![format!("{verb}{suffix}: ")], vec![d])
            }
            Op::RemoteSetHead | Op::RemoteUnsetHead | Op::RemoteSetHeadAsk => {
                let d = at_point
                    .filter(|r| !r.is_empty())
                    .or_else(|| self.current_remote().ok().flatten())
                    .unwrap_or_default();
                let verb = if *op == Op::RemoteUnsetHead {
                    "Unset"
                } else {
                    "Set"
                };
                let prompt = if d.is_empty() {
                    format!("{verb} HEAD for remote: ")
                } else {
                    format!("{verb} HEAD for remote (default {d}): ")
                };
                (vec![prompt], vec![d])
            }
            Op::RemoteSetHeadBranch(_) => (vec![], vec![]),
        }
    }
    pub fn misc_step(&self, op: Op, a: &[String]) -> Result<Next, String> {
        let at = |i: usize| a.get(i).map(String::as_str).unwrap_or("").trim();
        match op {
            Op::GitCommand { .. } | Op::GitCommandIn(_) => {
                // A leading "git" is optional, as upstream's prompt shows it.
                let mut words = split_words(at(0))?;
                if words.first().map(String::as_str) == Some("git") {
                    words.remove(0);
                }
                if words.is_empty() {
                    return Err("No git subcommand".into());
                }
                // The repository stays the toplevel (so its buffers refresh);
                // a working directory is git -C relative to it.
                if let Op::GitCommandIn(dir) = &op
                    && !dir.as_os_str().is_empty()
                {
                    words.splice(0..0, ["-C".to_owned(), dir.to_string_lossy().into_owned()]);
                }
                Ok(Next::GitEditor(words))
            }
            Op::ResetQuickly => {
                let c = at(0);
                if c.is_empty() || c.starts_with('-') || c.chars().any(char::is_control) {
                    return Err(format!("invalid revision {c:?}"));
                }
                self.read(&[
                    "rev-parse",
                    "--verify",
                    "-q",
                    "--end-of-options",
                    &format!("{c}^{{commit}}"),
                ])
                .map_err(|_| format!("unknown revision {c:?}"))?;
                self.save_head_message_if_reset_to_parent(c);
                self.read(&["reset", "--mixed", "-q", c, "--"])?;
                Ok(Next::Done(Ok(format!("Reset HEAD to {c}"))))
            }
            Op::Clean(n) => {
                if at(0) != "yes" {
                    return Err("Abort".into());
                }
                let mut argv = vec!["clean", "-f", "-d"];
                match n {
                    1 => argv.push("-x"),
                    2 => argv.push("-X"),
                    _ => {}
                }
                self.read(&argv)?;
                Ok(Next::Done(Ok("Cleaned".into())))
            }
            Op::GitConfigFile => {
                let p = self.read(&["rev-parse", "--git-path", "config"])?;
                Ok(Next::Visit(
                    self.root.join(String::from_utf8_lossy(&p).trim()),
                ))
            }
            Op::RemovingFile => {
                let file = super::blob::relative(at(0))?;
                let out = self.run(
                    &[
                        "log".into(),
                        "--format=%H".into(),
                        "--diff-filter=D".into(),
                        "--full-history".into(),
                        "-n".into(),
                        "1".into(),
                        "--".into(),
                        super::repo::literal_pathspec(&file),
                    ],
                    None,
                )?;
                let id = String::from_utf8_lossy(&out).trim().to_owned();
                if id.is_empty() {
                    return Err(format!("{} has not been removed", at(0)));
                }
                Ok(Next::Show(super::diff::Target::Commit(id)))
            }
            Op::LogJump | Op::RepolistAll(_) | Op::RepolistFile => {
                Err("answered by the repository list".into())
            }
            Op::AsyncShell(file) => {
                let cmd = at(0);
                if cmd.is_empty() {
                    return Err("No command".into());
                }
                // dired-do-shell-command: "*" stands for the file, else it is
                // appended.
                let quoted = shell_quote(&file.to_string_lossy());
                let cmd = if cmd.contains('*') {
                    cmd.replace('*', &quoted)
                } else {
                    format!("{cmd} {quoted}")
                };
                Ok(Next::Shell(format!(
                    "cd {} && {cmd}",
                    shell_quote(&self.root.to_string_lossy())
                )))
            }
            Op::ShellCommand { .. } | Op::ShellCommandIn(_) => {
                let cmd = at(0);
                if cmd.is_empty() {
                    return Err("No command".into());
                }
                let dir = match &op {
                    Op::ShellCommandIn(d) => self.root.join(d),
                    _ => self.root.clone(),
                };
                Ok(Next::Shell(format!(
                    "cd {} && {cmd}",
                    shell_quote(&dir.to_string_lossy())
                )))
            }
            Op::Gitk(args) => {
                let gitk = super::options::string("magit-gitk-executable", None)
                    .unwrap_or_else(|| "gitk".into());
                self.launch(&gitk, args.split_whitespace().collect())
            }
            Op::GitGui => self.launch("git", vec!["gui"]),
            Op::GitGuiBlame(file, line) => {
                let line = format!("--line={line}");
                let file = file.to_string_lossy().into_owned();
                self.launch("git", vec!["gui", "blame", &line, "HEAD", "--", &file])
            }
            Op::DebugGit => {
                let version = self.read(&["--version"])?;
                let exec = self.read(&["--exec-path"])?;
                let which = std::env::var_os("PATH")
                    .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
                    .unwrap_or_default()
                    .into_iter()
                    .map(|d| d.join("git"))
                    .find(|p| p.is_file())
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "git (not on PATH)".into());
                Ok(Next::Done(Ok(format!(
                    "{which}: {}, exec-path {}",
                    String::from_utf8_lossy(&version).trim(),
                    String::from_utf8_lossy(&exec).trim()
                ))))
            }
            Op::StageFiles(force) => {
                let mut argv: Vec<std::ffi::OsString> = vec!["add".into()];
                if force {
                    argv.push("--force".into());
                }
                argv.push("--".into());
                argv.extend(files(at(0))?);
                self.run(&argv, None)?;
                super::options::run_hook("magit-post-stage-hook", &self.root);
                Ok(Next::Done(Ok("Staged".into())))
            }
            Op::UnstageFiles => {
                // magit-unstage-1: git rm --cached before the first commit.
                let born = self.read(&["rev-parse", "--verify", "-q", "HEAD"]).is_ok();
                let mut argv: Vec<std::ffi::OsString> = if born {
                    vec!["reset".into(), "-q".into(), "HEAD".into()]
                } else {
                    vec!["rm".into(), "--cached".into(), "-q".into()]
                };
                argv.push("--".into());
                argv.extend(files(at(0))?);
                self.run(&argv, None)?;
                super::options::run_hook("magit-post-unstage-hook", &self.root);
                Ok(Next::Done(Ok("Unstaged".into())))
            }
            Op::RemoteSetHead | Op::RemoteUnsetHead => {
                let r = at(0);
                if !self.remotes()?.iter().any(|x| x == r) {
                    return Err(format!("No remote {r:?}"));
                }
                let how = if op == Op::RemoteSetHead {
                    "--auto"
                } else {
                    "--delete"
                };
                Ok(Next::Git(vec![
                    "remote".into(),
                    "set-head".into(),
                    how.into(),
                    "--".into(),
                    r.into(),
                ]))
            }
            Op::RemoteSetHeadAsk => {
                let r = at(0).to_owned();
                if !self.remotes()?.iter().any(|x| x == &r) {
                    return Err(format!("No remote {r:?}"));
                }
                let prefix = format!("refs/remotes/{r}/");
                let branches: Vec<String> = self
                    .read(&[
                        "for-each-ref",
                        "--format=%(refname)%09%(symref)",
                        "--",
                        &prefix,
                    ])
                    .ok()
                    .map(|o| {
                        String::from_utf8_lossy(&o)
                            .lines()
                            .filter_map(|l| {
                                let (name, sym) = l.split_once('\t').unwrap_or((l, ""));
                                if !sym.is_empty() {
                                    return None;
                                }
                                name.strip_prefix(&prefix)
                                    .filter(|b| !b.is_empty())
                                    .map(str::to_owned)
                            })
                            .take(6)
                            .collect()
                    })
                    .unwrap_or_default();
                let def = branches.first().cloned().unwrap_or_default();
                let prompt = if branches.is_empty() {
                    format!("Set {r}/HEAD to branch: ")
                } else {
                    format!(
                        "Set {r}/HEAD to branch (default {def}; e.g. {}): ",
                        branches.join(" ")
                    )
                };
                Ok(Next::Ask(
                    Question::Misc(Op::RemoteSetHeadBranch(r)),
                    vec![prompt],
                    vec![def],
                ))
            }
            Op::RemoteSetHeadBranch(r) => {
                let b = at(0);
                if b.is_empty() || b.starts_with('-') || b.chars().any(char::is_control) {
                    return Err(format!("invalid branch name {b:?}"));
                }
                Ok(Next::Git(vec![
                    "remote".into(),
                    "set-head".into(),
                    "--".into(),
                    r,
                    b.into(),
                ]))
            }
        }
    }
}

impl Repo {
    /// magit-rev-fixup-target: the commit a fixup!/squash!/amend! commit
    /// targets (by its subject), else the commit itself.
    pub fn fixup_target(&self, commit: &str) -> Option<String> {
        let subject = self
            .read(&["log", "-1", "--format=%s", "--end-of-options", commit, "--"])
            .ok()?;
        let subject = String::from_utf8_lossy(&subject).trim().to_owned();
        let target = ["fixup! ", "squash! ", "amend! "]
            .iter()
            .find_map(|p| subject.strip_prefix(p));
        let Some(target) = target else {
            return Some(commit.to_owned());
        };
        let out = self
            .read(&[
                "log",
                "-1",
                "--format=%h",
                "--fixed-strings",
                &format!("--grep={target}"),
                "--end-of-options",
                &format!("{commit}~"),
                "--",
            ])
            .ok()?;
        Some(String::from_utf8_lossy(&out).trim().to_owned()).filter(|s| !s.is_empty())
    }
}

impl Repo {
    /// magit-process-file with DESTINATION 0: start a graphical tool in the
    /// repository and do not wait for it.
    fn launch(&self, program: &str, args: Vec<&str>) -> Result<Next, String> {
        std::process::Command::new(program)
            .args(&args)
            .current_dir(&self.root)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("{program}: {e}"))?;
        Ok(Next::Done(Ok(format!(
            "Started {program} {}",
            args.join(" ")
        ))))
    }
}
