use super::*;
use crate::magit::diff::{Op as DiffOp, Target};
use crate::magit::repo::{GitInvocation, Repo, label};
use crate::magit::{Action, Kind, Question, Row, RowAction, Section, View};
use std::ffi::OsString;
use std::hash::{Hash, Hasher};
use std::thread::JoinHandle;

pub(super) enum Outcome {
    NoticeView(Box<View>, String, Option<RowAction>, usize),
    ErrorView(Box<View>, String, Option<RowAction>, usize),
    View(Box<View>, Option<RowAction>, usize),
    Prompt(Repo, crate::magit::workflows::Operation, Vec<String>),
    Ask(Repo, crate::magit::Question, Vec<String>, Vec<String>),
    InitConfirm(PathBuf, String),
    /// A completed operation and the message to show.
    Done(Repo, String),
    /// An interactive rebase todo list to open for editing.
    Todo(crate::magit::rebase::Plan),
    Blame(Box<crate::magit::blame::Blame>),
    /// A blob to show at a line, a message, then optionally blame it.
    Blob(
        crate::magit::blob::Blob,
        Vec<u8>,
        usize,
        Option<String>,
        Option<crate::magit::blame::Kind>,
    ),
    /// A rename finished: result, old and new absolute paths.
    Moved(Repo, Result<(), String>, PathBuf, PathBuf),
    /// {worktree}: visit the file itself at a line.
    VisitFile(PathBuf, usize),
    Draft(Repo, crate::magit::CommitMode, Vec<u8>, Vec<String>),
    Branches(Repo, Vec<String>),
    Git(GitInvocation),
    /// A network command whose configuration was already written.
    ConfiguredGit(GitInvocation),
    Saved(Repo, Result<(), String>),
    /// Text for the unnamed register (the kill ring) and a message.
    Copy(String, String),
    /// Answer a question without asking (the commit at point).
    Answer(Repo, Question, Vec<String>, Vec<String>),
    /// A shell command for the terminal.
    Shell(String),
    /// A status-line message without changing the current buffer.
    Message(String),
    /// Open `magit-branch-configure` (`c`) scoped to this branch.
    ConfigureBranch(Repo, String),
    /// Open `magit-remote-configure` (`e`) scoped to this remote.
    ConfigureRemote(Repo, String),
    /// Install a refreshed view and show a completion notice (without re-running wip/auto-revert).
    RefreshNotice(Box<View>, String, Option<RowAction>, usize),
}
/// magit-log-select: the current branch's log, in which picking a commit
/// answers QUESTION (after ANSWERS). INITIAL is the commit to start on;
/// otherwise the first that is not a fixup!, squash! or amend! commit.
fn log_select(
    repo: Repo,
    question: Question,
    answers: Vec<String>,
    defaults: Vec<String>,
    message: String,
    initial: Option<String>,
    origin: usize,
) -> Result<Outcome, String> {
    let head = repo.current_branch().unwrap_or_else(|_| "HEAD".into());
    let mut view = View::status(repo, Default::default());
    // magit-log-select-mode's magit-log-default-arguments.
    view.kind = Kind::Log(
        vec![head],
        vec!["--graph".into(), "-n256".into(), "--decorate".into()],
    );
    view.rows.clear();
    view.return_to = origin;
    view.select = Some(Box::new(crate::magit::Select {
        question,
        answers,
        defaults,
        message,
    }));
    refresh_view(&mut view)?;
    let fallback = view
        .rows
        .iter()
        .position(|r| {
            matches!(r.action, Some(RowAction::Commit(_)))
                && !["fixup! ", "squash! ", "amend! "]
                    .iter()
                    .any(|p| r.text.contains(p))
        })
        .unwrap_or(0);
    Ok(Outcome::View(
        Box::new(view),
        initial.map(RowAction::Commit),
        fallback,
    ))
}
/// What a hunk patch at point is used for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PatchUse {
    Apply,
    Stage,
    DiscardUnstaged,
    DiscardStaged,
    Reverse,
    ReverseIndex,
}
fn status_matches_filter(view: &View, path: &Path) -> bool {
    let filters: Vec<String> = view
        .status_diff_args
        .iter()
        .filter_map(|a| a.strip_prefix("-- "))
        .flat_map(|s| crate::magit::status::split_filter_paths(&view.repo.root, s))
        .collect();
    if filters.is_empty() {
        return true;
    }
    let s = path.to_string_lossy();
    filters.iter().any(|f| {
        let f = f.trim_end_matches('/');
        s.as_ref() == f || s.starts_with(&format!("{f}/"))
    })
}
/// The patch for the hunk (or file) at LINE of a diff, commit or stash buffer.
fn diff_patch_at(view: &View, line: usize) -> Result<Vec<u8>, String> {
    // The raw output the buffer shows, and the raw line LINE shows.
    if !matches!(
        view.kind,
        Kind::Diff(..) | Kind::Patch(_) | Kind::StashPatch(..)
    ) {
        return Err("Not in a diff buffer".into());
    }
    if view.raw.len() > 1024 * 1024 {
        return Err("Diff too large to apply from here".into());
    }
    let raw = view.raw.strip_suffix(b"\n").unwrap_or(&view.raw);
    let lines: Vec<&[u8]> = raw.split(|b| *b == b'\n').collect();
    let at = view.raw_at(line).ok_or("No hunk or file at point")?;
    crate::magit::diff::hunk_patch(&lines, at)
}
fn diff_patch_region(view: &View, lo: usize, hi: usize, reverse: bool) -> Result<Vec<u8>, String> {
    if !matches!(
        view.kind,
        Kind::Diff(..) | Kind::Patch(_) | Kind::StashPatch(..)
    ) {
        return Err("Not in a diff buffer".into());
    }
    if view.raw.len() > 1024 * 1024 {
        return Err("Diff too large to apply from here".into());
    }
    let raw = view.raw.strip_suffix(b"\n").unwrap_or(&view.raw);
    let lines: Vec<&[u8]> = raw.split(|b| *b == b'\n').collect();
    let raw_lo = (lo..=hi)
        .find_map(|l| view.raw_at(l))
        .ok_or("No hunk or file in region")?;
    let raw_hi = (lo..=hi)
        .rev()
        .find_map(|l| view.raw_at(l))
        .ok_or("No hunk or file in region")?;
    crate::magit::diff::region_patch(&lines, raw_lo, raw_hi, reverse)
}
pub(super) struct Job {
    input_generation: u64,
    slot: usize,
    clock: u64,
    work: JoinHandle<Result<Outcome, String>>,
}
impl Session {
    fn magit_from(&self) -> PathBuf {
        self.ed
            .magit
            .as_ref()
            .map(|v| v.repo.root.clone())
            .or_else(|| self.ed.blob.as_ref().map(|b| b.repo.root.clone()))
            .or_else(|| self.ed.commit_repo.as_ref().map(|r| r.root.clone()))
            .or_else(|| self.ed.rebase_todo.as_ref().map(|p| p.repo.root.clone()))
            .or_else(|| self.ed.dired.as_ref().map(|d| d.dir.clone()))
            .or_else(|| self.ed.path.clone())
            .unwrap_or_else(|| PathBuf::from("."))
    }
    fn is_refresh_verbose(&self) -> bool {
        self.refresh_verbose
            .unwrap_or_else(|| crate::magit::options::flag("magit-refresh-verbose", false))
    }
    /// Seed a freshly opened transient menu from a matching Magit buffer per
    /// `magit-prefix-use-buffer-arguments` (`always` / `selected` / `current` / `never`).
    pub(super) fn seed_magit_menu_args(&mut self, menu: char) {
        if matches!(menu, 'd' | 'D' | 'l' | 'R' | 'y')
            && let Ok(repo) = Repo::discover(&self.magit_from())
            && let Some(args) =
                self.session_buffer_args(&repo, menu, "magit-prefix-use-buffer-arguments")
        {
            let am = crate::magit::arg_menu(menu);
            crate::magit::set_menu_arguments(&mut self.ed, am, &args);
            crate::pick::magit_menu(&mut self.ed, menu);
        }
        if matches!(menu, 'b' | 'c')
            && let Ok(repo) = Repo::discover(&self.magit_from())
        {
            if menu == 'b' || !self.ed.magit_branch_scope_ready {
                self.ed.magit_branch_scope = repo.current_branch().ok();
                self.ed.magit_branch_scope_ready = true;
            }
            self.ed.magit_config_labels =
                repo.live_branch_config_labels(menu, self.ed.magit_branch_scope.as_deref());
            let (desc, hidden) = repo.net_menu_state(menu);
            self.ed.magit_net_desc = desc;
            self.ed.magit_net_hidden = hidden;
            crate::pick::magit_menu(&mut self.ed, menu);
        }
        if matches!(menu, 'O' | 'e')
            && let Ok(repo) = Repo::discover(&self.magit_from())
        {
            if menu == 'O' || !self.ed.magit_remote_scope_ready {
                self.ed.magit_remote_scope = repo.current_remote().ok().flatten();
                self.ed.magit_remote_scope_ready = true;
            }
            self.ed.magit_config_labels =
                repo.live_remote_config_labels(menu, self.ed.magit_remote_scope.as_deref());
            let (desc, hidden) = repo.net_menu_state(menu);
            self.ed.magit_net_desc = desc;
            self.ed.magit_net_hidden = hidden;
            crate::pick::magit_menu(&mut self.ed, menu);
        }
        if menu == 'N'
            && let Ok(repo) = Repo::discover(&self.magit_from())
        {
            let (desc, hidden, labels) = repo.notes_menu_state();
            self.ed.magit_net_desc = desc;
            self.ed.magit_net_hidden = hidden;
            self.ed.magit_config_labels = labels;
            crate::pick::magit_menu(&mut self.ed, 'N');
        }
        if matches!(menu, 'f' | 'P' | 'p')
            && let Ok(repo) = Repo::discover(&self.magit_from())
        {
            let (desc, hidden) = repo.net_menu_state(menu);
            self.ed.magit_net_desc = desc;
            self.ed.magit_net_hidden = hidden;
            if menu == 'P' {
                self.ed.magit_branch_scope = repo.current_branch().ok();
                self.ed.magit_branch_scope_ready = true;
                self.ed.magit_config_labels =
                    repo.live_branch_config_labels('P', self.ed.magit_branch_scope.as_deref());
            }
            crate::pick::magit_menu(&mut self.ed, menu);
        }
    }
    /// Arguments for a direct (non-suffix) diff/log/refs command per
    /// `magit-direct-use-buffer-arguments`, falling back to session-set/saved/default args.
    fn direct_menu_args(&self, repo: &Repo, menu: char) -> Vec<String> {
        self.session_buffer_args(repo, menu, "magit-direct-use-buffer-arguments")
            .unwrap_or_else(|| crate::magit::saved_or_default_arguments(&self.ed, menu))
    }
    /// Arguments from a matching Magit mode buffer according to `opt`
    /// (`magit-prefix-use-buffer-arguments` or `magit-direct-use-buffer-arguments`):
    /// `"always"` (any open buffer), `"selected"` (shown in a window), `"current"`
    /// (current buffer only), or `"never"`.
    fn session_buffer_args(&self, repo: &Repo, menu: char, opt: &str) -> Option<Vec<String>> {
        // Refresh prefixes (`D` / `R`) always inherit the current buffer's own
        // arguments and file filters regardless of `magit-prefix-use-buffer-arguments`.
        let mode = if menu == 'D' || menu == 'R' {
            "current".to_owned()
        } else {
            crate::magit::options::string(opt, Some("selected"))
                .unwrap_or_else(|| "selected".into())
        };
        if mode == "never" {
            return None;
        }
        let strip_diff_limits = |args: &[String], keep_files: bool| -> Vec<String> {
            args.iter()
                .filter(|a| (keep_files || !a.starts_with("-- ")) && a.as_str() != "--cached")
                .cloned()
                .collect()
        };
        let from_view = |v: &View| -> Option<Vec<String>> {
            if v.repo != *repo {
                return None;
            }
            let keep_files = menu == 'D';
            match (menu, &v.kind) {
                ('d' | 'D', Kind::Diff(_, args) | Kind::StashPatch(_, args)) => {
                    Some(strip_diff_limits(args, keep_files))
                }
                ('d' | 'D', Kind::Patch(_)) if !v.patch_args.is_empty() => {
                    Some(strip_diff_limits(&v.patch_args, keep_files))
                }
                ('D', Kind::Status) => Some(strip_diff_limits(&v.status_diff_args, true)),
                ('R', Kind::Status) => Some(v.status_log_args.clone()),
                ('l' | 'R', Kind::Log(_, args)) => Some(
                    args.iter()
                        .filter(|a| menu == 'R' || !a.starts_with("-- "))
                        .cloned()
                        .collect(),
                ),
                ('l' | 'R', Kind::FileLog(_, _)) if v.file_log_args.is_some() => Some(
                    v.file_log_args
                        .as_deref()
                        .unwrap_or(&[])
                        .iter()
                        .filter(|a| menu == 'R' || !a.starts_with("-- "))
                        .cloned()
                        .collect(),
                ),
                ('y', Kind::Refs(_, args, _)) => Some(args.clone()),
                _ => None,
            }
        };
        if let Some(args) = self.ed.magit.as_deref().and_then(from_view) {
            return Some(args);
        }
        if mode == "current" {
            return None;
        }
        let mut best: Option<(bool, u64, usize, Vec<String>)> = None;
        for i in 0..self.bufs.len() {
            if i == self.cur {
                continue;
            }
            if mode == "selected" && !self.windows.iter().any(|w| w.buf == i) {
                continue;
            }
            let Some(p) = self.bufs[i].as_ref() else {
                continue;
            };
            if let Some(v) = p.ed.magit.as_deref()
                && let Some(args) = from_view(v)
            {
                let key = (!v.locked, p.used, i);
                if best.as_ref().is_none_or(|b| key > (b.0, b.1, b.2)) {
                    best = Some((key.0, key.1, key.2, args));
                }
            }
        }
        best.map(|(_, _, _, args)| args)
    }
    fn start_magit(&mut self, work: impl FnOnce() -> Result<Outcome, String> + Send + 'static) {
        self.ed.set_msg("Git: working…");
        self.magit_job = Some(Job {
            input_generation: self.ed.magit_input_generation,
            slot: self.cur,
            clock: self.clock,
            work: spawn_like_this_thread(work),
        });
    }
    pub fn magit_action(&mut self, action: Action) {
        crate::magit::coverage::record("action", &format!("{action:?}"));
        if action == Action::Return {
            if self.ed.blob.is_some() {
                return self.magit_action(Action::BlobQuit);
            }
            if let Some(v) = &self.ed.magit {
                let slot = v.return_to;
                if slot < self.bufs.len() && slot != self.cur {
                    self.show(slot);
                } else if let Ok(previous) = self.buffer_arg("#") {
                    self.show(previous);
                } else {
                    self.buffer(BufCmd::Delete, "", false);
                }
            }
            return;
        }
        if let Action::Saved(inner) = action {
            self.saving_done = true;
            self.magit_action(*inner);
            self.saving_done = false;
            return;
        }
        if let Action::SaveAnswered(path, save, rest, inner) = action {
            if save
                && let Some(i) =
                    (0..self.bufs.len()).find(|&i| self.ed_at(i).path.as_ref() == Some(&path))
            {
                let origin = self.cur;
                self.show(i);
                self.write(None, false, None);
                if origin != self.cur && origin < self.bufs.len() {
                    self.show(origin);
                }
            }
            return self.ask_save(rest, inner);
        }
        // magit-save-repository-buffers (magit-maybe-save-repository-buffers
        // before refreshes and Git commands).
        if !self.saving_done
            && matches!(
                action,
                Action::Status
                    | Action::Refresh
                    | Action::RefreshAll
                    | Action::Commit
                    | Action::Answered(..)
                    | Action::Submit(..)
                    | Action::Net(_)
                    | Action::GitRun(_)
                    | Action::StashPush
                    | Action::Workflow(_)
            )
        {
            let how = match crate::magit::options::value("magit-save-repository-buffers") {
                Some(toml::Value::Boolean(false)) => None,
                Some(toml::Value::String(s)) if s == "dontask" => Some(false),
                Some(_) => Some(true),
                None => self.save_buffers,
            };
            let root = Repo::discover(&self.magit_from()).ok().map(|r| r.root);
            let modified: Vec<PathBuf> = match (how, &root) {
                (Some(_), Some(root)) => (0..self.bufs.len())
                    .filter_map(|i| {
                        let ed = self.ed_at(i);
                        (ed.buf.modified
                            && ed.magit.is_none()
                            && !ed.generated()
                            && ed.commit_repo.is_none())
                        .then(|| ed.path.clone())
                        .flatten()
                        .filter(|p| swap::canonical(p).starts_with(root))
                    })
                    .collect(),
                _ => vec![],
            };
            if !modified.is_empty() {
                if how == Some(true) {
                    return self.ask_save(modified, Box::new(action));
                }
                let origin = self.cur;
                for p in &modified {
                    if let Some(i) =
                        (0..self.bufs.len()).find(|&i| self.ed_at(i).path.as_ref() == Some(p))
                    {
                        self.show(i);
                        self.write(None, false, None);
                    }
                }
                if origin != self.cur && origin < self.bufs.len() {
                    self.show(origin);
                }
            }
        }
        // magit-process-kill works while a Git process runs.
        if action == Action::ListRepositories {
            let origin = self.cur;
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default();
            self.start_magit(move || {
                let mut view = View::status(Repo { root: home }, Default::default());
                view.kind = Kind::Repos;
                view.rows.clear();
                view.return_to = origin;
                refresh_view(&mut view)?;
                Ok(Outcome::View(Box::new(view), None, 1))
            });
            return;
        }
        if let Action::RepolistMark(mark) = action {
            let line = self.ed.cur.line;
            let Some(view) = self
                .ed
                .magit
                .as_mut()
                .filter(|v| matches!(v.kind, Kind::Repos | Kind::Modules))
            else {
                return self.ed.set_err("Not in a repository list");
            };
            let Some(p) = list_repo(view, view.action_at(line).as_ref()) else {
                return;
            };
            if mark {
                view.marked.insert(p);
            } else {
                view.marked.remove(&p);
            }
            // magit-repolist--ensure-padding: two columns for the tags.
            if !view.rows.first().is_some_and(|r| r.text.starts_with("  ")) {
                for row in &mut view.rows {
                    row.text.insert_str(0, "  ");
                }
            }
            if let Some(row) = view.rows.get_mut(line) {
                row.text.replace_range(..1, if mark { "*" } else { " " });
            }
            let view = view.as_ref().clone();
            // tabulated-list-put-tag ... t: and move to the next line.
            self.install_magit(
                view,
                None,
                (line + 1).min(self.ed.line_count().saturating_sub(1)),
            );
            return;
        }
        if matches!(action, Action::RepolistFetch | Action::RepolistFindFile) {
            let Some(view) = self
                .ed
                .magit
                .as_deref()
                .filter(|v| matches!(v.kind, Kind::Repos | Kind::Modules))
            else {
                return self.ed.set_err("Not in a repository list");
            };
            // magit-repolist--get-repos: the marked ones, else all (confirmed).
            let mut repos: Vec<PathBuf> = view
                .rows
                .iter()
                .filter_map(|r| list_repo(view, r.action.as_ref()))
                .filter(|p| view.marked.contains(p))
                .collect();
            if repos.is_empty() {
                if crate::magit::options::confirm("repolist-all") {
                    let repo = view.repo.clone();
                    let q = if action == Action::RepolistFetch {
                        crate::magit::misc::Op::RepolistAll(true)
                    } else {
                        crate::magit::misc::Op::RepolistAll(false)
                    };
                    crate::magit::prompt(
                        &mut self.ed,
                        crate::magit::Prompt::Ask(
                            repo,
                            Question::Misc(q),
                            vec![],
                            vec![
                                "Nothing selected.  Act on ALL displayed repositories? (y or n) "
                                    .into(),
                            ],
                            vec![],
                        ),
                    );
                    return;
                }
                repos = view
                    .rows
                    .iter()
                    .filter_map(|r| list_repo(view, r.action.as_ref()))
                    .collect();
            }
            return self.repolist_act(action == Action::RepolistFetch, repos);
        }
        if action == Action::TodoHelp {
            return self.ed.set_msg(
                "Rebase todo: p/c pick  r/w reword  e/m edit  s squash  S fixup -c  f fixup  \
                 F/A fixup -C  d drop  C-k comment  x exec  b break  z noop  l label  t reset  \
                 M M merge  M t toggle -c/-C  M u update-ref  y insert  M-j/M-k move  RET show  \
                 ZZ/C-c C-c finish  ZQ/C-c C-k cancel  C-t/\\ text mode",
            );
        }
        if let Action::RebaseTodo(op) = action {
            crate::magit::rebase::run_todo_op(&mut self.ed, op);
            return;
        }
        if action == Action::ProcessKill {
            let n = Repo::discover(&self.magit_from())
                .map_or(0, |r| crate::magit::repo::kill_running(&r.root));
            return if n == 0 {
                self.ed.set_err("No process at point")
            } else {
                self.ed.set_msg(format!("Killed {n} Git process(es)"))
            };
        }
        if self.magit_job.is_some() || self.pending_git.is_some() || self.git_busy {
            if let Some(m) = self.ed.magit_reopen_menu.take() {
                crate::magit::reset_menu_oneshot(&mut self.ed, m);
            }
            self.ed.magit_prefix = 0;
            self.ed.magit_visual_branches = None;
            self.ed.magit_visual_commits = None;
            self.ed.magit_visual_tags = None;
            self.ed.set_err("Git operation in progress");
            return;
        }
        if let Action::WithPrefix(inner) = action {
            self.ed.magit_prefix = self.ed.magit_prefix.saturating_add(1).min(2);
            return self.magit_action(*inner);
        }
        // Consume one-shot prefix and visual selections unless the action consumes them below,
        // preventing stale `C-u` or Visual state from escalating a later unrelated command.
        let prefix = std::mem::take(&mut self.ed.magit_prefix);
        if !matches!(action, Action::Menu(_) | Action::Branch(_)) {
            self.ed.magit_visual_branches = None;
        }
        if !matches!(
            action,
            Action::Menu(_) | Action::Branch(_) | Action::Sequence(_)
        ) {
            self.ed.magit_visual_commits = None;
        }
        if !matches!(action, Action::Menu('t') | Action::Tag(_)) {
            self.ed.magit_visual_tags = None;
        }
        if action == Action::CheckoutStage {
            let from = self.magit_from();
            let file = match self
                .ed
                .magit
                .as_deref()
                .and_then(|v| v.action_at(self.ed.cur.line))
            {
                Some(RowAction::File(p, _) | RowAction::Hunk(p, ..)) => Some(p),
                _ => self
                    .hunk_defun()
                    .map(|(f, _)| PathBuf::from(f))
                    .or_else(|| {
                        self.ed
                            .path
                            .as_deref()
                            .filter(|_| !self.ed.generated())
                            .and_then(|p| {
                                Repo::discover(&from)
                                    .ok()
                                    .and_then(|r| repo_relative(&r, p).ok())
                            })
                    }),
            };
            let Ok(repo) = Repo::discover(&from) else {
                return self.ed.set_err("Not in a Git repository");
            };
            let Some(file) = file else {
                let default = repo.unmerged_files().into_iter().next().unwrap_or_default();
                let prompt = if default.is_empty() {
                    "Checkout stage for file: ".to_owned()
                } else {
                    format!("Checkout stage for file (default {default}): ")
                };
                crate::magit::prompt(
                    &mut self.ed,
                    crate::magit::Prompt::Ask(
                        repo,
                        Question::CheckoutStageFile,
                        vec![default],
                        vec![prompt],
                        vec![],
                    ),
                );
                return;
            };
            let label = crate::magit::repo::label(&file);
            crate::magit::prompt(
                &mut self.ed,
                crate::magit::Prompt::Ask(
                    repo,
                    Question::CheckoutStage(file),
                    vec![String::new()],
                    vec![format!(
                        "Checkout stage [o]urs, [t]heirs, [c]onflict for {label}: "
                    )],
                    vec![],
                ),
            );
            return;
        }
        if let Action::Answered(repo, Question::CheckoutStageFile, answers, defaults) = action {
            let merged = merge_answers(&answers, &defaults);
            let f = merged.first().map(|s| s.trim()).unwrap_or("");
            if f.is_empty() || f.chars().any(char::is_control) {
                return self.ed.set_err("A file name is required");
            }
            let file = PathBuf::from(f);
            let label = crate::magit::repo::label(&file);
            crate::magit::prompt(
                &mut self.ed,
                crate::magit::Prompt::Ask(
                    repo,
                    Question::CheckoutStage(file),
                    vec![String::new()],
                    vec![format!(
                        "Checkout stage [o]urs, [t]heirs, [c]onflict for {label}: "
                    )],
                    vec![],
                ),
            );
            return;
        }
        if let Action::Answered(repo, Question::CheckoutStage(file), answers, _) = action {
            let choice = answers.first().map(|s| s.trim()).unwrap_or("");
            let flag = match choice {
                "o" | "ours" => "--ours",
                "t" | "theirs" => "--theirs",
                "c" | "conflict" | "m" | "merge" => "--merge",
                _ => return self.ed.set_msg("Abort"),
            };
            let origin = self.cur;
            self.start_magit(move || {
                let spec = crate::magit::repo::literal_pathspec(&file);
                let spec_str = spec.to_string_lossy().into_owned();
                // Handle delete/modify conflicts (DU/UA with --ours, UD/AU with --theirs)
                // by removing the file, matching upstream `magit-checkout-stage`.
                let status_out = repo
                    .run(
                        &[
                            "status".into(),
                            "--porcelain=v1".into(),
                            "-z".into(),
                            "--".into(),
                            spec.clone(),
                        ],
                        None,
                    )
                    .unwrap_or_default();
                let xy = status_out.get(0..2).unwrap_or(&[]);
                let use_rm = (flag == "--ours" && (xy == b"DU" || xy == b"UA"))
                    || (flag == "--theirs" && (xy == b"UD" || xy == b"AU"));
                if use_rm {
                    let argv = vec!["rm".to_owned(), "--".to_owned(), spec_str];
                    return Ok(branch_outcome(
                        repo,
                        crate::magit::branch::Next::Git(argv),
                        origin,
                    ));
                }
                let argv = vec![
                    "checkout".to_owned(),
                    flag.to_owned(),
                    "--".to_owned(),
                    spec_str.clone(),
                ];
                let mut outcome =
                    branch_outcome(repo, crate::magit::branch::Next::Git(argv), origin);
                // Stage the resolved file after `--ours`/`--theirs` so rebase/merge/sequencer
                // can continue cleanly (upstream `magit-checkout-stage`).
                if matches!(flag, "--ours" | "--theirs")
                    && let Outcome::Git(ref mut inv) = outcome
                {
                    inv.after = Some(crate::magit::repo::After::Git(vec![
                        "add".into(),
                        "-u".into(),
                        "--".into(),
                        spec_str,
                    ]));
                }
                Ok(outcome)
            });
            return;
        }
        // magit-pre-refresh-hook.
        if action == Action::Refresh
            && let Some(view) = self.ed.magit.as_deref()
        {
            crate::magit::options::run_hook("magit-pre-refresh-hook", &view.repo.root);
        }
        // magit-refresh-verbose times every refresh.
        if self.is_refresh_verbose() && action == Action::Refresh && self.profile_once.is_none() {
            let calls = crate::magit::repo::CALLS_COUNT.load(std::sync::atomic::Ordering::Relaxed);
            self.profile_once = Some((std::time::Instant::now(), calls));
        }
        if let Action::Answered(repo, Question::File(op), answers, args) = action {
            return self.file_answered(repo, op, answers, args);
        }
        if let Action::Answered(repo, Question::Branch(op), answers, defaults) = action {
            if let crate::magit::branch::Op::EditPublished(commit) = op {
                let origin = self.cur;
                let rebase_args = crate::magit::effective_menu_arguments(&self.ed, 'r');
                self.start_magit(move || {
                    let merged = merge_answers(&answers, &defaults);
                    if !matches!(merged.first().map(String::as_str), Some("y" | "yes")) {
                        return Ok(Outcome::Saved(repo, Err("Abort".into())));
                    }
                    // Already confirmed under `edit-published`; skip duplicate `rebase-published` prompt.
                    let next = repo
                        .rebase_step(
                            crate::magit::rebase::Op::Published(
                                Box::new(crate::magit::rebase::Op::EditCommit),
                                commit,
                            ),
                            &["y".into()],
                            &rebase_args,
                        )
                        .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                    Ok(branch_outcome(repo, next, origin))
                });
                return;
            }
            let (origin, args) = (
                self.cur,
                crate::magit::effective_menu_arguments(&self.ed, 'b'),
            );
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo.branch_step_args(op, &merged, &defaults, &args);
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Answered(repo, Question::Tag(op, args), answers, defaults) = action {
            let origin = self.cur;
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .tag_step(op, &merged, &args)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Answered(repo, Question::Merge(op), answers, defaults) = action {
            let (origin, args) = (
                self.cur,
                crate::magit::effective_menu_arguments(&self.ed, 'M'),
            );
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .merge_step(op, &merged, &args)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Answered(repo, Question::Reset(op), answers, defaults) = action {
            let origin = self.cur;
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .reset_step(op, &merged)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Answered(repo, Question::Log(op), answers, defaults) = action {
            let menu = if matches!(
                op,
                crate::magit::log::Op::ShortlogSince | crate::magit::log::Op::ShortlogRange
            ) {
                'S'
            } else {
                'l'
            };
            let (origin, args) = (
                self.cur,
                crate::magit::effective_menu_arguments(&self.ed, menu),
            );
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .log_step(op, &merged, &args)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Answered(repo, Question::Submodule(op), answers, defaults) = action {
            let (origin, args) = (self.cur, crate::magit::menu_arguments(&self.ed, 'o'));
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .submodule_step(op, &merged, &args)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if matches!(action, Action::DiffBufferFile | Action::DiffWhileCommitting) {
            use crate::magit::diff::Target;
            let origin = self.cur;
            let mut args = Repo::discover(&self.magit_from())
                .map(|r| self.direct_menu_args(&r, 'd'))
                .unwrap_or_else(|_| crate::magit::menu_arguments(&self.ed, 'd'));
            args.retain(|a| !a.starts_with("-- "));
            if action == Action::DiffWhileCommitting {
                // Staged changes; while amending, toggle between HEAD^ (full amend)
                // and Staged (new changes only). Works from the draft OR an open diff buffer.
                let cur_repo = self.ed.magit.as_ref().map(|v| v.repo.clone());
                let draft_info = self
                    .ed
                    .commit_repo
                    .clone()
                    .map(|r| (r, self.ed.commit_mode.clone(), self.ed.commit_args.clone()))
                    .or_else(|| {
                        cur_repo.as_ref().and_then(|want| {
                            (0..self.bufs.len()).find_map(|i| {
                                let ed = self.ed_at(i);
                                ed.commit_repo.as_ref().filter(|r| *r == want).map(|r| {
                                    (r.clone(), ed.commit_mode.clone(), ed.commit_args.clone())
                                })
                            })
                        })
                    })
                    .or_else(|| {
                        (0..self.bufs.len()).find_map(|i| {
                            let ed = self.ed_at(i);
                            ed.commit_repo
                                .clone()
                                .map(|r| (r, ed.commit_mode.clone(), ed.commit_args.clone()))
                        })
                    });
                let Some((repo, mode, commit_args)) = draft_info else {
                    return self.ed.set_err("No commit in progress");
                };
                // magit-commit-diff--args: reword shows HEAD^..HEAD, amend
                // toggles between HEAD^ (or empty tree for root) and Staged, --all shows the worktree,
                // rebase-merge/rewritten-pending shows HEAD~N, and second press without alternative notifies.
                let empty_tree = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
                let viewing_diff = self.ed.magit.as_ref().and_then(|v| match &v.kind {
                    Kind::Diff(t, _) => Some(t.clone()),
                    _ => None,
                });
                let already_amend_full = matches!(
                    &viewing_diff,
                    Some(Target::Range(r)) if r == "HEAD^" || r == empty_tree
                );
                let all = commit_args.iter().any(|a| a == "--all");
                self.start_magit(move || {
                    let has_head = repo.read(&["rev-parse", "--verify", "-q", "HEAD"]).is_ok();
                    let parent = repo.read(&["rev-parse", "--verify", "-q", "HEAD^"]).is_ok();
                    let base = if parent { "HEAD^" } else { empty_tree };
                    let git_file = |name: &str| {
                        repo.read(&["rev-parse", "--git-path", name])
                            .ok()
                            .map(|o| repo.root.join(String::from_utf8_lossy(&o).trim()))
                    };
                    let squash_n = git_file("rebase-merge/rewritten-pending")
                        .and_then(|p| std::fs::read_to_string(p).ok())
                        .map(|s| s.lines().count())
                        .filter(|&n| n > 0);
                    let rebase_amend = git_file("rebase-merge/amend").is_some_and(|p| p.exists());
                    let staged = repo.read(&["diff", "--cached", "--quiet"]).is_err();
                    let unstaged = repo.read(&["diff", "--quiet"]).is_err();
                    let target = match mode {
                        crate::magit::CommitMode::Reword(_) => {
                            let want = Target::Range(format!("{base}..HEAD"));
                            if viewing_diff.as_ref() == Some(&want) {
                                return Ok(Outcome::Message(
                                    "No alternative diff while committing".into(),
                                ));
                            }
                            want
                        }
                        crate::magit::CommitMode::Amend(_) if already_amend_full => {
                            if all && has_head {
                                Target::Range("HEAD".into())
                            } else {
                                Target::Staged
                            }
                        }
                        crate::magit::CommitMode::Amend(_) if all => Target::Range(base.into()),
                        crate::magit::CommitMode::Amend(_) => {
                            args.push("--cached".into());
                            Target::Range(base.into())
                        }
                        _ => {
                            let want = if let Some(n) = squash_n {
                                if viewing_diff
                                    .as_ref()
                                    .is_some_and(|t| *t == Target::Range(format!("HEAD~{n}")))
                                {
                                    args.push("--cached".into());
                                    Target::Range(base.into())
                                } else {
                                    args.push("--cached".into());
                                    Target::Range(format!("HEAD~{n}"))
                                }
                            } else if rebase_amend {
                                if already_amend_full {
                                    Target::Staged
                                } else {
                                    args.push("--cached".into());
                                    Target::Range(base.into())
                                }
                            } else if all && has_head {
                                Target::Range("HEAD".into())
                            } else if !staged && !unstaged && parent {
                                Target::Range(format!("{base}..HEAD"))
                            } else {
                                Target::Staged
                            };
                            if viewing_diff.as_ref() == Some(&want) {
                                return Ok(Outcome::Message(
                                    "No alternative diff while committing".into(),
                                ));
                            }
                            want
                        }
                    };
                    diff_view(repo, target, args, origin)
                });
                return;
            }
            // magit-diff-buffer-file: save a modified file buffer before diffing (upstream :1544).
            if self.ed.blob.is_none()
                && self.ed.buf.modified
                && self.ed.path.is_some()
                && !self.ed.generated()
            {
                self.ed.run_ex("w");
            }
            // A blob shows its commit (or Staged for {index}); a file its changes since HEAD.
            let blob = self
                .ed
                .blob
                .as_ref()
                .map(|b| (b.repo.clone(), b.rev.clone(), b.file.clone()));
            let (from, path, cur_line) =
                (self.magit_from(), self.ed.path.clone(), self.ed.cur.line);
            self.start_magit(move || {
                let is_blob = blob.is_some();
                let (repo, target, file) = match blob {
                    Some((repo, rev, file)) if rev == crate::magit::blob::INDEX => {
                        (repo, Target::Staged, file)
                    }
                    Some((repo, rev, file)) => {
                        let id = repo
                            .read(&[
                                "rev-parse",
                                "--verify",
                                "-q",
                                "--end-of-options",
                                &format!("{rev}^{{commit}}"),
                            ])
                            .map_err(|_| format!("{rev} is not a commit"))?;
                        (
                            repo,
                            Target::Commit(String::from_utf8_lossy(&id).trim().into()),
                            file,
                        )
                    }
                    None => {
                        let repo = Repo::discover(&from)?;
                        let file = path
                            .as_deref()
                            .ok_or("Buffer isn't visiting a file")
                            .and_then(|p| {
                                repo_relative(&repo, p).map_err(|_| "Buffer isn't visiting a file")
                            })?;
                        (repo, Target::Range("HEAD".into()), file)
                    }
                };
                args.push(format!("-- {}", file.to_string_lossy()));
                // magit-diff-buffer-file-locked: its own buffer per file (for file diffs).
                let mut outcome = diff_view(repo, target, args, origin)?;
                if let Outcome::View(view, _, fallback) = &mut outcome {
                    if !is_blob {
                        view.locked =
                            crate::magit::options::flag("magit-diff-buffer-file-locked", true);
                    }
                    // Jump near cursor's line in the diff, skipping file headers and '-' lines.
                    let raw = view.raw_text().into_owned();
                    let raw_lines: Vec<&str> = raw.lines().collect();
                    let want = cur_line + 1;
                    if let Some(row) = (0..view.rows.len()).find(|&r| {
                        let txt = &view.rows[r].text;
                        !view.diff_files.contains_key(&r)
                            && (txt.starts_with('+') || txt.starts_with(' '))
                            && view
                                .raw_at(r)
                                .and_then(|rl| crate::magit::diff::location(&raw_lines, rl))
                                .is_some_and(|loc| loc.line >= want)
                    }) {
                        *fallback = row;
                    }
                }
                Ok(outcome)
            });
            return;
        }
        if let Action::Menu(menu) = action {
            if menu == 'c' {
                let detached = Repo::discover(&self.magit_from())
                    .ok()
                    .and_then(|r| r.current_branch().ok())
                    .is_none();
                if prefix > 0 || detached {
                    return self
                        .magit_action(Action::Branch(crate::magit::branch::Op::ConfigureScope));
                }
                self.ed.magit_branch_scope = None;
                self.ed.magit_branch_scope_ready = false;
            } else if menu == 'b' {
                self.ed.magit_branch_scope = None;
                self.ed.magit_branch_scope_ready = false;
            } else if menu == 'e' {
                let no_remote = Repo::discover(&self.magit_from())
                    .ok()
                    .and_then(|r| r.current_remote().ok().flatten())
                    .is_none();
                if prefix > 0 || no_remote {
                    return self
                        .magit_action(Action::Remote(crate::magit::remote::Op::ConfigureScope));
                }
                self.ed.magit_remote_scope = None;
                self.ed.magit_remote_scope_ready = false;
            } else if menu == 'O' {
                self.ed.magit_remote_scope = None;
                self.ed.magit_remote_scope_ready = false;
            }
            self.ed.magit_net_desc.clear();
            self.ed.magit_net_hidden.clear();
            self.ed.magit_config_labels.clear();
            crate::magit::open_menu(&mut self.ed, menu);
            self.ed.magit_menu_fresh = false;
            self.seed_magit_menu_args(menu);
            return;
        }
        if let Action::GitRun(words) = action {
            let (origin, from) = (self.cur, self.magit_from());
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let argv = words.iter().map(|w| w.to_string()).collect();
                Ok(branch_outcome(
                    repo,
                    crate::magit::branch::Next::Git(argv),
                    origin,
                ))
            });
            return;
        }
        if let Action::Answered(
            repo,
            Question::Misc(crate::magit::misc::Op::LogJump),
            answers,
            defaults,
        ) = action
        {
            return self.log_jump(repo, merge_answers(&answers, &defaults));
        }
        if let Action::Answered(
            _,
            Question::Misc(op @ crate::magit::misc::Op::RepolistAll(_)),
            answers,
            _,
        ) = action
        {
            if !matches!(answers.first().map(|a| a.trim()), Some("y" | "yes")) {
                return self.ed.set_msg("Abort");
            }
            let repos = self
                .ed
                .magit
                .as_deref()
                .map(|v| {
                    v.rows
                        .iter()
                        .filter_map(|r| match &r.action {
                            Some(RowAction::Repo(p)) => Some(p.clone()),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            return self.repolist_act(op == crate::magit::misc::Op::RepolistAll(true), repos);
        }
        if let Action::Answered(
            _,
            Question::Misc(crate::magit::misc::Op::RepolistFile),
            answers,
            _,
        ) = action
        {
            let file = answers
                .first()
                .map(|a| a.trim().to_owned())
                .unwrap_or_default();
            let repos = self.repolist_files.take().unwrap_or_default();
            if file.is_empty() {
                return self.ed.set_err("No file");
            }
            let mut opened = 0;
            for r in repos {
                let p = r.join(&file);
                if p.is_file() {
                    self.open_pick(p, None);
                    opened += 1;
                }
            }
            return self
                .ed
                .set_msg(format!("Opened {file} in {opened} repositories"));
        }
        if let Action::Answered(repo, Question::Misc(op), answers, defaults) = action {
            let origin = self.cur;
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .misc_step(op, &merged)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Misc(op) = action {
            let (origin, from) = (self.cur, self.magit_from());
            // magit-git-command runs in the current file's directory.
            let here = self
                .ed
                .path
                .as_ref()
                .filter(|_| self.ed.magit.is_none())
                .and_then(|p| p.parent().map(Path::to_path_buf));
            let files = matches!(
                op,
                crate::magit::misc::Op::StageFiles(_)
                    | crate::magit::misc::Op::UnstageFiles
                    | crate::magit::misc::Op::RemovingFile
            );
            let op = match op {
                crate::magit::misc::Op::RemoteSetHead if prefix > 0 => {
                    crate::magit::misc::Op::RemoteSetHeadAsk
                }
                op => op,
            };
            let remote_op = matches!(
                op,
                crate::magit::misc::Op::RemoteSetHead
                    | crate::magit::misc::Op::RemoteSetHeadAsk
                    | crate::magit::misc::Op::RemoteUnsetHead
            );
            let at_point = self.ed.magit.as_ref().and_then(|v| {
                if remote_op {
                    return v.remote_headings.get(&self.ed.cur.line).cloned();
                }
                match v.action_at(self.ed.cur.line) {
                    Some(RowAction::Commit(id)) if !files => Some(id),
                    Some(RowAction::File(p, _) | RowAction::Hunk(p, ..)) if files => {
                        Some(p.to_string_lossy().into_owned())
                    }
                    _ => None,
                }
            });
            // The visited file is the default file (magit-file-relative-name).
            let visited = self
                .ed
                .path
                .clone()
                .filter(|_| files && !self.ed.generated());
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let at_point = at_point.or_else(|| {
                    visited
                        .and_then(|p| repo_relative(&repo, &p).ok())
                        .map(|p| p.to_string_lossy().into_owned())
                });
                let op = match (op, here) {
                    (crate::magit::misc::Op::GitCommand { topdir: false }, Some(dir)) => {
                        crate::magit::misc::Op::GitCommandIn(
                            repo_relative(&repo, &dir).unwrap_or_default(),
                        )
                    }
                    (crate::magit::misc::Op::ShellCommand { topdir: false }, Some(dir)) => {
                        crate::magit::misc::Op::ShellCommandIn(
                            repo_relative(&repo, &dir).unwrap_or_default(),
                        )
                    }
                    (op, _) => op,
                };
                let (prompts, defaults) = repo.misc_prompts(&op, at_point);
                if prompts.is_empty() {
                    let next = repo
                        .misc_step(op, &[])
                        .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                    return Ok(branch_outcome(repo, next, origin));
                }
                Ok(Outcome::Ask(repo, Question::Misc(op), defaults, prompts))
            });
            return;
        }
        if matches!(
            action,
            Action::TraceDefinition
                | Action::EditLineCommit
                | Action::DiffTrace
                | Action::DiffEditHunk
        ) {
            let origin = self.cur;
            // The visited file (or blob) and the line / name at point.
            let mut blob = self
                .ed
                .blob
                .as_ref()
                .map(|b| (b.repo.clone(), b.rev.clone(), b.file.clone()));
            let (from, path) = (self.magit_from(), self.ed.path.clone());
            let mut line = self.ed.cur.line + 1;
            let text = self.ed.buf.line(self.ed.cur.line);
            let col = self.ed.cur.byte.min(text.len());
            let is_word = |c: char| c.is_alphanumeric() || c == '_';
            let start = text[..col]
                .rfind(|c: char| !is_word(c))
                .map_or(0, |i| i + 1);
            let end = text[col..]
                .find(|c: char| !is_word(c))
                .map_or(text.len(), |i| col + i);
            let mut name = text.get(start..end).unwrap_or("").to_owned();
            // From a hunk: the side of the file it shows (magit-diff-visit-file)
            // and the function the hunk changes.
            let action = match action {
                Action::DiffTrace | Action::DiffEditHunk => {
                    let Some(view) = self.ed.magit.as_deref() else {
                        return;
                    };
                    let Some((rev, file, l)) = diff_visit(view, self.ed.cur.line, false) else {
                        return self.ed.set_err("No hunk at point");
                    };
                    name = self.hunk_defun().and_then(|(_, d)| d).unwrap_or_default();
                    blob = Some((view.repo.clone(), rev, file));
                    line = l + 1;
                    if action == Action::DiffTrace {
                        Action::TraceDefinition
                    } else {
                        Action::EditLineCommit
                    }
                }
                a => a,
            };
            let log_args = crate::magit::effective_menu_arguments(&self.ed, 'l');
            let rebase_args = crate::magit::effective_menu_arguments(&self.ed, 'r');
            self.start_magit(move || {
                let (repo, rev, file) = match blob {
                    // The worktree (or index) side: blame the file itself.
                    Some((repo, rev, file))
                        if rev == crate::magit::blob::WORKTREE
                            || rev == crate::magit::blob::INDEX =>
                    {
                        (repo, None, file)
                    }
                    Some((repo, rev, file)) => (repo, Some(rev), file),
                    None => {
                        let repo = Repo::discover(&from)?;
                        let file = path
                            .as_deref()
                            .ok_or("Buffer isn't visiting a file")
                            .and_then(|p| {
                                repo_relative(&repo, p).map_err(|_| "Buffer isn't visiting a file")
                            })?;
                        (repo, None, file)
                    }
                };
                let file_s = file.to_string_lossy().into_owned();
                if action == Action::TraceDefinition {
                    if name.is_empty() {
                        return Err("No function at point found".into());
                    }
                    // regexp-quote, and ":" escaped for -L.
                    let quoted: String = name
                        .chars()
                        .flat_map(|c| {
                            if "\\.*+?[](){}^$|:".contains(c) {
                                vec!['\\', c]
                            } else {
                                vec![c]
                            }
                        })
                        .collect();
                    let commit = rev
                        .clone()
                        .unwrap_or_else(|| repo.current_branch().unwrap_or_else(|_| "HEAD".into()));
                    let mut args: Vec<String> = log_args
                        .into_iter()
                        .filter(|a| !a.starts_with("-L") && !a.starts_with("-- ") && a != "--graph")
                        .collect();
                    args.insert(0, format!("-L:{quoted}:{file_s}"));
                    let next = crate::magit::branch::Next::View(Kind::Log(vec![commit], args));
                    return Ok(branch_outcome(repo, next, origin));
                }
                // magit-edit-line-commit: the commit that added this line.
                let mut argv = vec![
                    "blame".to_owned(),
                    "--porcelain".into(),
                    "-L".into(),
                    format!("{line},{line}"),
                ];
                if let Some(r) = &rev {
                    argv.push(r.clone());
                }
                argv.extend(["--".into(), file_s]);
                let refs: Vec<&str> = argv.iter().map(String::as_str).collect();
                let out = repo.read(&refs)?;
                let commit = String::from_utf8_lossy(&out)
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_owned();
                if commit.is_empty() || commit.bytes().all(|b| b == b'0') {
                    return Err("This line has not been committed yet".into());
                }
                let next = if repo
                    .read(&["merge-base", "--is-ancestor", &commit, "HEAD"])
                    .is_ok()
                {
                    // Check `edit-published` against `magit-published-branches` only when rebasing.
                    if let Some(prompt) = repo.edit_published_confirm(&commit) {
                        return Ok(Outcome::Ask(
                            repo,
                            Question::Branch(crate::magit::branch::Op::EditPublished(commit)),
                            vec![String::new()],
                            vec![prompt],
                        ));
                    }
                    // Already checked `edit-published` (or suppressed by magit-no-confirm); skip duplicate `rebase-published`.
                    repo.rebase_step(
                        crate::magit::rebase::Op::Published(
                            Box::new(crate::magit::rebase::Op::EditCommit),
                            commit,
                        ),
                        &["y".into()],
                        &rebase_args,
                    )
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)))
                } else {
                    repo.read(&["checkout", "-q", &commit, "--"])?;
                    crate::magit::branch::Next::Done(Ok(format!(
                        "Checked out {}",
                        &commit[..8.min(commit.len())]
                    )))
                };
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Jump(name) = action {
            // magit-jump-to-*: match by Section variant for unpulled/unpushed
            // (whose heading includes the concrete ref name), else by title prefix.
            let target_section = match name {
                "Unpulled from @{upstream}" => Some(Section::UnpulledUpstream),
                "Unpulled from <push-remote>" => Some(Section::UnpulledPush),
                "Unpushed to @{upstream}" => Some(Section::UnpushedUpstream),
                "Unpushed to <push-remote>" => Some(Section::UnpushedPush),
                "Tracked files" => Some(Section::Tracked),
                "Untracked files" => Some(Section::Untracked),
                "Ignored files" => Some(Section::Ignored),
                "Unstaged changes" => Some(Section::Unstaged),
                "Staged changes" => Some(Section::Staged),
                "Assume-unchanged files" => Some(Section::AssumeUnchanged),
                "Skip-worktree files" => Some(Section::SkipWorktree),
                "Stashes" => Some(Section::Stashes),
                _ => None,
            };
            let row = self.ed.magit.as_ref().and_then(|v| {
                v.rows
                    .iter()
                    .position(|r| match (&r.action, target_section) {
                        (Some(RowAction::Section(s)), Some(t)) => *s == t,
                        (Some(RowAction::Section(_)), None) => r.text.starts_with(name),
                        _ => false,
                    })
            });
            match row {
                Some(line) => self.ed.set_cursor(line, 0),
                None => self.ed.set_msg(format!("Section \"{name}\" wasn't found")),
            }
            return;
        }
        if action == Action::ParentStatus {
            let origin = self.cur;
            let from = self.magit_from();
            let prior: Vec<_> = (0..self.bufs.len())
                .filter_map(|i| {
                    let ed = self.ed_at(i);
                    ed.magit
                        .as_deref()
                        .filter(|v| v.kind == Kind::Status)
                        .cloned()
                        .map(|view| (view, ed.cur.line))
                })
                .collect();
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                // A submodule's superproject, else the repository around it.
                let sup = repo
                    .read(&["rev-parse", "--show-superproject-working-tree"])
                    .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                    .unwrap_or_default();
                let parent = if sup.is_empty() {
                    let up = repo.root.parent().ok_or("No parent repository")?;
                    Repo::discover(up)
                        .map_err(|_| "No parent repository".to_owned())?
                        .root
                } else {
                    Repo::discover(Path::new(&sup))
                        .map(|r| r.root)
                        .unwrap_or_else(|_| PathBuf::from(sup))
                };
                if let Some((mut view, line)) =
                    prior.into_iter().find(|(v, _)| v.repo.root == parent)
                {
                    let selected = view.action_at(line);
                    refresh_view(&mut view)?;
                    return Ok(Outcome::View(Box::new(view), selected, line));
                }
                Ok(branch_outcome(
                    repo,
                    crate::magit::branch::Next::Status(parent),
                    origin,
                ))
            });
            return;
        }
        if let Action::Answered(repo, Question::Wip(op), answers, _) = action {
            let origin = self.cur;
            self.start_magit(move || {
                let next = repo
                    .wip_step(op, &answers)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if action == Action::DiredAm {
            let Some(d) = self.ed.dired.as_ref() else {
                return self.ed.set_err("Not in a dired buffer");
            };
            let dir = d.dir.clone();
            let files = crate::dired::selection(&self.ed);
            let (origin, args) = (self.cur, crate::magit::menu_arguments(&self.ed, 'w'));
            self.start_magit(move || {
                let repo = Repo::discover(&dir)?;
                if files.is_empty() {
                    return Err("No patch files selected".into());
                }
                let mut argv = vec!["am".to_owned()];
                argv.extend(args);
                argv.push("--".into());
                argv.extend(files.iter().map(|f| f.to_string_lossy().into_owned()));
                Ok(branch_outcome(
                    repo,
                    crate::magit::branch::Next::GitEditor(argv),
                    origin,
                ))
            });
            return;
        }
        if let Action::Answered(repo, Question::EdiffStageFile, answers, _) = action {
            let file = answers.first().map(|s| s.trim()).unwrap_or("").to_owned();
            if file.is_empty() || file.chars().any(char::is_control) {
                return self.ed.set_err("A tracked file name is required");
            }
            let origin = self.cur;
            self.start_magit(move || {
                let spec = crate::magit::repo::literal_pathspec(Path::new(&file));
                if repo
                    .run(
                        &[
                            "ls-files".into(),
                            "--error-unmatch".into(),
                            "--".into(),
                            spec.clone(),
                        ],
                        None,
                    )
                    .is_err()
                {
                    return Err(format!("{file} is not a tracked file"));
                }
                let argv = vec![
                    "add".into(),
                    "--patch".into(),
                    "--".into(),
                    spec.to_string_lossy().into_owned(),
                ];
                Ok(branch_outcome(
                    repo,
                    crate::magit::branch::Next::GitEditor(argv),
                    origin,
                ))
            });
            return;
        }
        if matches!(action, Action::AsyncShell | Action::EdiffStage) {
            let from = self.magit_from();
            let file = match self
                .ed
                .magit
                .as_deref()
                .and_then(|v| v.action_at(self.ed.cur.line))
            {
                Some(RowAction::File(p, _) | RowAction::Hunk(p, ..)) => Some(p),
                _ => self
                    .hunk_defun()
                    .map(|(f, _)| PathBuf::from(f))
                    .or_else(|| {
                        (action == Action::EdiffStage)
                            .then(|| {
                                self.ed
                                    .path
                                    .as_deref()
                                    .filter(|_| !self.ed.generated())
                                    .and_then(|p| {
                                        Repo::discover(&from)
                                            .ok()
                                            .and_then(|r| repo_relative(&r, p).ok())
                                    })
                            })
                            .flatten()
                    }),
            };
            if action == Action::AsyncShell {
                let Some(file) = file else {
                    return self.ed.set_err("No file at point");
                };
                return self.magit_action(Action::Misc(crate::magit::misc::Op::AsyncShell(file)));
            }
            let Some(file) = file else {
                let Ok(repo) = Repo::discover(&from) else {
                    return self.ed.set_err("Not in a Git repository");
                };
                crate::magit::prompt(
                    &mut self.ed,
                    crate::magit::Prompt::Ask(
                        repo,
                        Question::EdiffStageFile,
                        vec![String::new()],
                        vec!["Stage file: ".into()],
                        vec![],
                    ),
                );
                return;
            };
            let origin = self.cur;
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let spec = crate::magit::repo::literal_pathspec(&file);
                if repo
                    .run(
                        &[
                            "ls-files".into(),
                            "--error-unmatch".into(),
                            "--".into(),
                            spec.clone(),
                        ],
                        None,
                    )
                    .is_err()
                {
                    return Err(format!("{} is not a tracked file", file.display()));
                }
                let argv = vec![
                    "add".into(),
                    "--patch".into(),
                    "--".into(),
                    spec.to_string_lossy().into_owned(),
                ];
                Ok(branch_outcome(
                    repo,
                    crate::magit::branch::Next::GitEditor(argv),
                    origin,
                ))
            });
            return;
        }
        if action == Action::UpdateIndex {
            let Some(b) = self
                .ed
                .blob
                .as_ref()
                .filter(|b| b.rev == crate::magit::blob::INDEX)
            else {
                return self.ed.set_err("Not visiting the index blob of a file");
            };
            let (repo, file) = (b.repo.clone(), b.file.clone());
            let text = self.ed.buf.to_bytes();
            self.ed.buf.modified = false;
            let origin = self.cur;
            self.start_magit(move || {
                let path = crate::magit::repo::literal_pathspec(&file);
                let staged =
                    repo.run(&["ls-files".into(), "-s".into(), "--".into(), path], None)?;
                let mode = String::from_utf8_lossy(&staged)
                    .split_whitespace()
                    .next()
                    .map(str::to_owned)
                    .ok_or("File is not in the index")?;
                let mut hash_path = OsString::from("--path=");
                hash_path.push(file.as_os_str());
                let id = repo.run(
                    &[
                        "hash-object".into(),
                        "-t".into(),
                        "blob".into(),
                        "-w".into(),
                        hash_path,
                        "--stdin".into(),
                    ],
                    Some(&text),
                )?;
                let id = String::from_utf8_lossy(&id).trim().to_owned();
                repo.run(
                    &[
                        "update-index".into(),
                        "--cacheinfo".into(),
                        mode.into(),
                        id.into(),
                        file.as_os_str().to_owned(),
                    ],
                    None,
                )?;
                Ok(branch_outcome(
                    repo,
                    crate::magit::branch::Next::Done(Ok(format!(
                        "Updated index entry of {}",
                        file.display()
                    ))),
                    origin,
                ))
            });
            return;
        }
        if let Action::Thing(what) = action {
            // Placeholders upstream: only a URL at point can be browsed.
            let line = self.ed.buf.line(self.ed.cur.line);
            let col = self.ed.cur.byte.min(line.len());
            let url = line
                .match_indices("http")
                .map(|(i, _)| i)
                .filter(|&i| i <= col)
                .filter_map(|i| {
                    let end = line[i..]
                        .find(|c: char| c.is_whitespace() || "<>\"')".contains(c))
                        .map_or(line.len(), |e| i + e);
                    let u = &line[i..end];
                    (end >= col && (u.starts_with("http://") || u.starts_with("https://")))
                        .then(|| u.to_owned())
                })
                .last();
            return match (what, url) {
                ('o', Some(u)) => self.browse(&u),
                ('o', None) => self
                    .ed
                    .set_err("There is no thing at point that could be browsed"),
                ('e', _) => self
                    .ed
                    .set_err("There is no thing at point that could be edited"),
                _ => self
                    .ed
                    .set_err("There is no thing at point that we know how to copy"),
            };
        }
        if action == Action::Info {
            return self.browse("https://magit.vc/manual/magit/");
        }
        if action == Action::AutoRevertMode {
            self.auto_revert = !self.auto_revert;
            let on = if self.auto_revert {
                "enabled"
            } else {
                "disabled"
            };
            return self.ed.set_msg(format!("Magit-Auto-Revert mode {on}"));
        }
        if action == Action::WipMode {
            self.wip_mode = !self.wip_mode;
            let on = if self.wip_mode { "enabled" } else { "disabled" };
            return self.ed.set_msg(format!("Magit-Wip mode {on}"));
        }
        if action == Action::WipCommitFile {
            let Some(path) = self.ed.path.clone().filter(|_| !self.ed.generated()) else {
                return self.ed.set_err("Not visiting a file");
            };
            let file = match Repo::discover(&path).and_then(|r| repo_relative(&r, &path)) {
                Ok(f) => f,
                Err(e) => return self.ed.set_err(e),
            };
            return self.magit_action(Action::Wip(crate::magit::wip::Op::CommitFile(file)));
        }
        if let Action::Wip(op) = action {
            let (origin, from) = (self.cur, self.magit_from());
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let next = repo
                    .wip_step(op, &[])
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Answered(_, Question::ReverseDiff(line, index), answers, _) = action {
            if !matches!(answers.first().map(|a| a.trim()), Some("y" | "yes")) {
                return self.ed.set_msg("Abort");
            }
            let how = if index {
                PatchUse::ReverseIndex
            } else {
                PatchUse::Reverse
            };
            return self.apply_diff(how, line);
        }
        if let Action::Answered(_, Question::DiscardDiff(lo, hi), answers, _) = action {
            if !matches!(answers.first().map(|a| a.trim()), Some("y" | "yes")) {
                return self.ed.set_msg("Abort");
            }
            let staged = matches!(
                self.ed.magit.as_ref().map(|v| &v.kind),
                Some(Kind::Diff(crate::magit::diff::Target::Staged, _))
            );
            let how = if staged {
                PatchUse::DiscardStaged
            } else {
                PatchUse::DiscardUnstaged
            };
            return match hi {
                Some(hi) => self.apply_diff_region(how, lo, hi),
                None => self.apply_diff(how, lo),
            };
        }
        if let Action::Answered(_, Question::ReverseRegion(lo, hi, index), answers, _) = action {
            if !matches!(answers.first().map(|a| a.trim()), Some("y" | "yes")) {
                return self.ed.set_msg("Abort");
            }
            let how = if index {
                PatchUse::ReverseIndex
            } else {
                PatchUse::Reverse
            };
            return self.apply_diff_region(how, lo, hi);
        }
        if let Action::Answered(repo, Question::SmergeSide(rel, line), answers, _) = action {
            let how = match answers.first().map(|a| a.trim()) {
                Some("o" | "ours" | "u" | "upper") => crate::magit::smerge::Keep::Upper,
                Some("b" | "base") => crate::magit::smerge::Keep::Base,
                Some("t" | "theirs" | "l" | "lower") => crate::magit::smerge::Keep::Lower,
                _ => return self.ed.set_msg("Abort"),
            };
            return self.resolve_smerge_file(&repo, &rel, line, how, true);
        }
        if let Action::Smerge(how) = action {
            return self.handle_smerge(how);
        }
        if let Action::Region(kind, lo, hi) = action {
            return self.handle_region(kind, lo, hi);
        }
        if action == Action::CopyDiff {
            return self.copy_diff();
        }
        if let Action::Margin(what) = action {
            let Some(view) = self.ed.magit.as_mut() else {
                return self
                    .ed
                    .set_err("Magit margin isn't supported in this buffer");
            };
            if view.margin.is_none() {
                view.margin = crate::magit::margin::Margin::for_kind(&view.kind);
            }
            let Some(m) = view.margin.as_mut() else {
                return self
                    .ed
                    .set_err("Magit margin isn't supported in this buffer");
            };
            if what == 'x' && !matches!(view.kind, Kind::Log(..) | Kind::FileLog(..)) {
                return self
                    .ed
                    .set_err("Shortstat margin is only supported in log buffers");
            }
            match what {
                'L' => m.shown = !m.shown,
                'l' => m.cycle_style(),
                'd' => m.details = !m.details,
                _ => m.shortstat = !m.shortstat,
            }
            // Load stamps (and shortstats) the buffer does not have yet.
            return self.magit_action(Action::Refresh);
        }
        if let Action::DiffToggle(what) = action {
            let Some(view) = self.ed.magit.as_mut() else {
                return;
            };
            let on = if what == 't' {
                view.refine = !view.refine;
                view.refine
            } else {
                view.fontify = !view.fontify;
                view.fontify
            };
            let name = if what == 't' {
                "Hunk refinement"
            } else {
                "Hunk fontification"
            };
            return self
                .ed
                .set_msg(format!("{name} {}", if on { "on" } else { "off" }));
        }
        if action == Action::GitGuiBlame {
            // The visited file at this line, else (upstream reads them) HEAD's.
            let Some(path) = self.ed.path.clone().filter(|_| !self.ed.generated()) else {
                return self.ed.set_err("Not visiting a file");
            };
            let repo = match Repo::discover(&path) {
                Ok(r) => r,
                Err(e) => return self.ed.set_err(e),
            };
            let file = match repo_relative(&repo, &path) {
                Ok(f) => f,
                Err(e) => return self.ed.set_err(e),
            };
            let line = self.ed.cur.line + 1;
            return self.magit_action(Action::Misc(crate::magit::misc::Op::GitGuiBlame(
                file, line,
            )));
        }
        if action == Action::AbortDwim {
            use crate::magit::{merge, patch, rebase, sequence};
            let repo = match Repo::discover(&self.magit_from()) {
                Ok(r) => r,
                Err(e) => return self.ed.set_err(e),
            };
            // magit-abort-dwim's order: merge, rebase, am, sequencer, bisect.
            let workflow = repo.active_workflow().ok().flatten();
            let next = if workflow == Some("merge") {
                Action::Merge(merge::Op::Abort)
            } else if repo.am_in_progress() {
                Action::Patch(patch::Op::AmAbort)
            } else if workflow == Some("rebase") {
                Action::Rebase(rebase::Op::Abort)
            } else if matches!(workflow, Some("cherry-pick" | "revert")) {
                Action::Sequence(sequence::Op::Abort)
            } else if repo.bisecting() {
                Action::Bisect(crate::magit::bisect::Op::Reset)
            } else {
                return self.ed.set_msg("Nothing to abort");
            };
            return self.magit_action(next);
        }
        if let Action::DebugToggle(which) = action {
            use crate::magit::repo::{DEBUG, PROFILE, RECORD};
            use std::sync::atomic::Ordering;
            let (flag, name) = match which {
                'd' => (&DEBUG, "Git debug"),
                'r' => (&RECORD, "Subprocess recording"),
                'p' => (&PROFILE, "Profiling"),
                _ => {
                    let next = !self.is_refresh_verbose();
                    self.refresh_verbose = Some(next);
                    let on = if next { "on" } else { "off" };
                    return self.ed.set_msg(format!("Verbose refresh {on}"));
                }
            };
            let on = !flag.fetch_xor(true, Ordering::Relaxed);
            return self.ed.set_msg(format!(
                "{name} {} (see the process buffer)",
                if on { "on" } else { "off" }
            ));
        }
        if action == Action::ProfileRefresh {
            if self.ed.magit.is_none() {
                return self.ed.set_err("Not in a Magit buffer");
            }
            let calls = crate::magit::repo::CALLS_COUNT.load(std::sync::atomic::Ordering::Relaxed);
            self.profile_once = Some((std::time::Instant::now(), calls));
            return self.magit_action(Action::Refresh);
        }
        if action == Action::ZapCaches {
            for ed in self.editors_mut() {
                if let Some(v) = &mut ed.magit {
                    v.stamps.clear();
                    v.dirty = true;
                }
            }
            if self.ed.magit.is_some() {
                return self.magit_action(Action::Refresh);
            }
            return self.ed.set_msg("Zapped caches");
        }
        if action == Action::SaveRepositoryBuffers {
            let Ok(repo) = Repo::discover(&self.magit_from()) else {
                return self.ed.set_err("not in a Git repository");
            };
            let origin = self.cur;
            let slots: Vec<usize> = (0..self.bufs.len())
                .filter(|&i| {
                    let ed = self.ed_at(i);
                    ed.buf.modified
                        && ed.magit.is_none()
                        && !ed.generated()
                        && ed
                            .path
                            .as_ref()
                            .is_some_and(|p| swap::canonical(p).starts_with(&repo.root))
                })
                .collect();
            let mut saved = 0;
            for i in &slots {
                self.show(*i);
                if self.write(None, false, None) {
                    saved += 1;
                }
            }
            if self.cur != origin && origin < self.bufs.len() {
                self.show(origin);
            }
            return self.ed.set_msg(format!(
                "Saved {saved} buffer(s) in {}",
                repo.root.display()
            ));
        }
        if action == Action::LogMoveTo {
            return self.magit_action(Action::Misc(crate::magit::misc::Op::LogJump));
        }
        if let Action::NextReference(previous) = action {
            return self.next_reference(previous);
        }
        if action == Action::CycleDiffs {
            return self.cycle_diffs();
        }
        if let Action::Go(backward) = action {
            let Some(mut view) = self.ed.magit.as_deref().cloned() else {
                return;
            };
            let (from, to) = if backward {
                (&mut view.back, &mut view.forward)
            } else {
                (&mut view.forward, &mut view.back)
            };
            let Some(kind) = from.pop() else {
                return self.ed.set_err(if backward {
                    "No previous entry in buffer's history"
                } else {
                    "No next entry in buffer's history"
                });
            };
            to.push(std::mem::replace(&mut view.kind, kind));
            view.rows.clear();
            self.start_magit(move || {
                refresh_view(&mut view)?;
                Ok(Outcome::View(Box::new(view), None, 0))
            });
            return;
        }
        if let Action::DescribeSection(full) = action {
            let Some(view) = self.ed.magit.as_deref() else {
                return self.ed.set_err("Not in a Magit buffer");
            };
            let line = self.ed.cur.line;
            let text = match view.action_at(line) {
                Some(a) if full => format!("{a:?} at line {} in {:?}", line + 1, view.kind),
                Some(a) => format!("{a:?}"),
                None => format!("No section at line {}", line + 1),
            };
            return self.ed.set_msg(text);
        }
        if matches!(action, Action::SelectPick | Action::SelectQuit) {
            let Some(view) = self.ed.magit.as_deref() else {
                return;
            };
            let Some(select) = view.select.clone() else {
                return self.ed.set_err("Not selecting a commit");
            };
            let repo = view.repo.clone();
            let picked = match view.action_at(self.ed.cur.line) {
                Some(RowAction::Commit(id)) => Some(id),
                _ => None,
            };
            if action == Action::SelectPick && picked.is_none() {
                return self.ed.set_err("No commit at point");
            }
            // magit-mode-bury-buffer 'kill: back to where the selection
            // started, then delete the selection buffer.
            let (back, me) = (view.return_to, self.cur);
            if back < self.bufs.len() && back != me {
                self.show(back);
            }
            self.buffer(BufCmd::Delete, &(me + 1).to_string(), true);
            let Some(id) = picked.filter(|_| action == Action::SelectPick) else {
                return self.ed.set_msg("Abort");
            };
            let mut answers = select.answers;
            answers.push(id);
            return self.magit_action(Action::Answered(
                repo,
                select.question,
                answers,
                select.defaults,
            ));
        }
        if action == Action::BufferLock {
            let Some(view) = self.ed.magit.as_mut() else {
                return;
            };
            // Upstream cannot lock a status buffer either.
            if matches!(view.kind, Kind::Status) {
                return self.ed.set_err("Buffer locking is not supported here");
            }
            view.locked = !view.locked;
            let msg = if view.locked {
                "Locked buffer to its value"
            } else {
                "Unlocked buffer"
            };
            return self.ed.set_msg(msg);
        }
        if action == Action::SaveMessage {
            return crate::magit::message::save_message(&mut self.ed);
        }
        if let Action::CommitHistory(older) = action {
            return crate::magit::message::cycle(&mut self.ed, older);
        }
        if let Action::CommitHistorySearch(older) = action {
            return crate::magit::message::prompt_search(&mut self.ed, older);
        }
        if action == Action::GitCommitMode {
            if self.ed.commit_repo.is_some() {
                self.ed.commit_repo = None;
                self.ed.commit_external = false;
                self.ed.commit_comment_char = '#';
                self.ed.set_msg("Git-Commit mode disabled");
            } else {
                let from = self.magit_from();
                match Repo::discover(&from) {
                    Ok(repo) => {
                        self.ed.commit_comment_char =
                            crate::magit::message::comment_char(Some(&repo));
                        self.ed.commit_repo = Some(repo);
                        self.ed.commit_external = false;
                        self.ed.commit_mode = crate::magit::CommitMode::New;
                        self.ed.set_msg("Git-Commit mode enabled");
                    }
                    Err(e) => self.ed.set_err(e),
                }
            }
            return;
        }
        if action == Action::GlobalGitCommitMode {
            let cur = self
                .global_git_commit_mode
                .unwrap_or_else(|| crate::magit::options::flag("global-git-commit-mode", true));
            let next = !cur;
            self.global_git_commit_mode = Some(next);
            self.ed.set_msg(if next {
                "Global Git-Commit mode enabled"
            } else {
                "Global Git-Commit mode disabled"
            });
            return;
        }
        if action == Action::CommitAbort {
            let Some(draft_repo) = self.ed.commit_repo.clone() else {
                return self.ed.set_err("Not in a commit message draft");
            };
            self.pending_add_log = None;
            let saved = crate::magit::message::save_message_quiet(&self.ed);
            self.close_commit_diff_win();
            let cancel_msg = if saved {
                "Commit canceled.  Message saved"
            } else {
                "Commit canceled"
            };
            if self.ed.commit_external {
                let other_dirty =
                    (0..self.bufs.len()).any(|i| i != self.cur && self.ed_at(i).buf.modified);
                if !other_dirty {
                    self.exit_code = 1;
                    self.quit = true;
                } else {
                    self.ed.buf.modified = false;
                    self.buffer(crate::ex::BufCmd::Delete, "", true);
                }
                self.ed.set_msg(cancel_msg);
                return;
            }
            let own_draft = self
                .ed
                .path
                .as_deref()
                .is_some_and(|p| self.is_own_draft(p));
            if !own_draft {
                // Manually toggled `:Magit git-commit-mode` on a normal buffer:
                // disable commit mode without wiping or deleting the file.
                self.ed.commit_repo = None;
                self.ed.commit_external = false;
                self.ed.commit_comment_char = '#';
                self.ed.set_msg(cancel_msg);
                return;
            }
            if let Some(p) = self.ed.path.clone() {
                self.magit_drafts.remove(&swap::canonical(&p));
                let _ = std::fs::remove_file(&p);
            }
            self.ed.buf = crate::buffer::Buffer::default();
            self.ed.buf.modified = false;
            self.ed.commit_repo = None;
            self.ed.commit_external = false;
            self.ed.commit_comment_char = '#';
            let draft_slot = self.cur;
            if self.bufs.len() > 1 {
                let status_slot = (0..self.bufs.len()).find(|&i| {
                    i != draft_slot
                        && self
                            .ed_at(i)
                            .magit
                            .as_ref()
                            .is_some_and(|v| v.kind == Kind::Status && v.repo == draft_repo)
                });
                let prev_slot = self.win().prev.filter(|&i| {
                    i < self.bufs.len()
                        && i != draft_slot
                        && !self
                            .ed_at(i)
                            .magit
                            .as_ref()
                            .is_some_and(|v| matches!(v.kind, Kind::Diff(..)))
                });
                let non_diff_slot = (0..self.bufs.len()).rev().find(|&i| {
                    i != draft_slot
                        && !self
                            .ed_at(i)
                            .magit
                            .as_ref()
                            .is_some_and(|v| matches!(v.kind, Kind::Diff(..)))
                });
                let fallback = (0..self.bufs.len()).rev().find(|&i| i != draft_slot);
                if let Some(target) = status_slot.or(prev_slot).or(non_diff_slot).or(fallback) {
                    self.close_windows_on(draft_slot);
                    self.show(target);
                    self.drop_buffer(draft_slot);
                }
            }
            self.ed.set_msg(cancel_msg);
            return;
        }
        if let Action::Changelog(gnu) = action {
            return crate::magit::message::insert_changelog(&mut self.ed, gnu);
        }
        if matches!(action, Action::CommitAddLog | Action::AddChangeLogEntry) {
            let Some((file, defun)) = self.hunk_defun() else {
                return self.ed.set_err("No file or hunk at point");
            };
            if action == Action::AddChangeLogEntry {
                return self.add_change_log_entry(file, defun);
            }
            // magit-commit-add-log: reuse an already-open commit message buffer for this repo!
            let repo = self
                .ed
                .magit
                .as_ref()
                .map(|v| v.repo.clone())
                .or_else(|| Repo::discover(&self.magit_from()).ok());
            if let Some(repo) = repo
                && let Some(slot) = (0..self.bufs.len()).find(|&i| {
                    self.ed_at(i)
                        .commit_repo
                        .as_ref()
                        .is_some_and(|r| *r == repo)
                })
            {
                self.show(slot);
                let cc = crate::magit::message::comment_char(Some(&repo));
                let (text, line) = crate::magit::message::add_log_insert_with(
                    &self.ed.buf.text(),
                    &file,
                    defun.as_deref(),
                    cc,
                );
                crate::magit::message::replace_text(&mut self.ed, &text);
                let len = self.ed.buf.line(line).len();
                self.ed.set_cursor(line, len);
                return;
            }
            self.pending_add_log = Some((file, defun));
            return self.magit_action(Action::Commit);
        }
        if action == Action::ReverseInIndex {
            let Some(view) = self.ed.magit.as_deref() else {
                return;
            };
            // magit-unstage-committed: only committed changes are reversed here.
            if !crate::magit::options::flag("magit-unstage-committed", true) {
                return self.ed.set_err("Cannot unstage committed changes");
            }
            if !crate::magit::committed_diff(&view.kind) {
                return self.ed.set_err("Cannot reverse this change in the index");
            }
            let (repo, line) = (view.repo.clone(), self.ed.cur.line);
            crate::magit::prompt(
                &mut self.ed,
                crate::magit::Prompt::Ask(
                    repo,
                    Question::ReverseDiff(line, true),
                    vec![],
                    vec!["Reverse this change in the index? (y or n) ".into()],
                    vec![],
                ),
            );
            return;
        }
        if let Action::ApplyDiff(reverse) = action {
            use crate::magit::diff::Target;
            let Some(view) = self.ed.magit.as_deref() else {
                return;
            };
            // magit-apply / magit-reverse refusals.
            let refuse = match (&view.kind, reverse) {
                (Kind::Status, false) => Some("Change is already in the working tree"),
                (Kind::Diff(Target::Unstaged, _), true) => Some("Cannot reverse unstaged changes"),
                (Kind::Diff(Target::Unstaged | Target::Staged, _), false) => {
                    Some("Change is already in the working tree")
                }
                (Kind::Diff(Target::Paths(..), _), _) => Some("Cannot apply a diff between files"),
                _ => None,
            };
            if let Some(e) = refuse {
                return self.ed.set_err(e);
            }
            let line = self.ed.cur.line;
            if reverse {
                // magit-confirm 'reverse.
                let repo = view.repo.clone();
                crate::magit::prompt(
                    &mut self.ed,
                    crate::magit::Prompt::Ask(
                        repo,
                        Question::ReverseDiff(line, false),
                        vec![],
                        vec!["Reverse this change in the worktree? (y or n) ".into()],
                        vec![],
                    ),
                );
                return;
            }
            return self.apply_diff(PatchUse::Apply, line);
        }
        if let Action::Trailer(key) = action {
            if self.ed.commit_repo.is_none() {
                return self.ed.set_err("Not in a commit message draft");
            }
            crate::magit::prompt(&mut self.ed, crate::magit::Prompt::Trailer(key));
            return;
        }
        if let Action::TrailerSelf(key) = action {
            if self.ed.commit_repo.is_none() {
                return self.ed.set_err("Not in a commit message draft");
            }
            return crate::magit::message::insert_trailer(&mut self.ed, key, "");
        }
        if let Action::Answered(repo, Question::Ediff(op), answers, defaults) = action {
            let (origin, args) = (
                self.cur,
                crate::magit::effective_menu_arguments(&self.ed, 'V'),
            );
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .ediff_step(op, &merged, &args)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if matches!(action, Action::Ediff(_) | Action::EdiffDwim) {
            use crate::magit::ediff::Op as E;
            let from = self.magit_from();
            let view = self.ed.magit.as_ref();
            let at = view.and_then(|v| v.action_at(self.ed.cur.line));
            let kind = view.map(|v| &v.kind);
            let mut file = match &at {
                Some(RowAction::File(p, _) | RowAction::Hunk(p, ..)) => {
                    Some(p.to_string_lossy().into_owned())
                }
                _ => self.hunk_defun().map(|(f, _)| f),
            };
            if file.is_none()
                && view.is_none()
                && let Some(p) = self.ed.path.as_deref().filter(|_| !self.ed.generated())
                && let Ok(r) = Repo::discover(&from)
                && let Ok(rel) = repo_relative(&r, p)
            {
                file = Some(rel.to_string_lossy().into_owned());
            }
            let commit = match (&at, kind) {
                (Some(RowAction::Commit(id)), _) => Some(id.clone()),
                (_, Some(Kind::Patch(id) | Kind::Diff(Target::Commit(id), _))) => Some(id.clone()),
                _ => None,
            };
            let stash = match (&at, kind) {
                (Some(RowAction::Stash(s)), _) => Some(s.selector.clone()),
                (_, Some(Kind::StashPatch(s, _))) => Some(s.selector.clone()),
                _ => None,
            };
            // magit-ediff-dwim: by the section/view at point, else open menu 'U'.
            let at_conflict_hunk = matches!(&at, Some(RowAction::Hunk(p, false, ..)) if self
                .ed
                .magit
                .as_ref()
                .is_some_and(|v| v.repo.unmerged_files().iter().any(|u| Path::new(u) == p.as_path())));
            let diff_range = match kind {
                Some(Kind::Diff(Target::Range(r), _)) => Some(r.clone()),
                _ => None,
            };
            let op = match (action, &at, kind) {
                (Action::Ediff(op), _, _) => op,
                (_, Some(RowAction::File(_, Section::Conflicts)), _) => E::ResolveRest,
                (_, Some(RowAction::Hunk(_, false, ..)), _) if at_conflict_hunk => E::ResolveRest,
                (_, Some(RowAction::File(_, Section::Untracked)), _) => {
                    return crate::magit::open_menu(&mut self.ed, 'U');
                }
                (
                    _,
                    Some(RowAction::File(_, Section::Staged) | RowAction::Hunk(_, true, ..)),
                    _,
                ) => E::ShowStaged,
                (_, Some(RowAction::File(..) | RowAction::Hunk(..)), _) => E::ShowUnstaged,
                (_, Some(RowAction::Commit(_)), _) => E::ShowCommit,
                (_, Some(RowAction::Stash(_)), _) | (_, _, Some(Kind::StashPatch(..))) => {
                    E::ShowStash
                }
                (_, _, Some(Kind::Patch(_) | Kind::Diff(Target::Commit(_), _))) => E::ShowCommit,
                (_, _, Some(Kind::Diff(Target::Range(_), _))) => E::Compare,
                (_, _, Some(Kind::Diff(Target::Staged, _))) if file.is_some() => E::ShowStaged,
                (_, _, Some(Kind::Diff(Target::Unstaged, _))) if file.is_some() => E::ShowUnstaged,
                _ => return crate::magit::open_menu(&mut self.ed, 'U'),
            };
            let commit = commit.or(diff_range);
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let (prompts, defaults) = repo.ediff_prompts(&op, file, commit, stash)?;
                Ok(Outcome::Ask(repo, Question::Ediff(op), defaults, prompts))
            });
            return;
        }
        // magit-dired-log: the marked files, or the directory.
        if action == Action::FileLog && self.ed.dired.is_some() {
            let marked = crate::dired::marked(&self.ed);
            let dir = self
                .ed
                .dired
                .as_ref()
                .map(|d| d.dir.clone())
                .unwrap_or_default();
            let files = if marked.is_empty() { vec![dir] } else { marked };
            let (origin, from) = (self.cur, self.magit_from());
            let args = crate::magit::effective_menu_arguments(&self.ed, 'l');
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let mut args = args;
                for f in &files {
                    let rel = repo_relative(&repo, f).unwrap_or_default();
                    let rel = rel.to_string_lossy();
                    args.push(format!("-- {}", if rel.is_empty() { "." } else { &rel }));
                }
                let rev = repo.current_branch().unwrap_or_else(|_| "HEAD".into());
                Ok(branch_outcome(
                    repo,
                    crate::magit::branch::Next::View(Kind::Log(vec![rev], args)),
                    origin,
                ))
            });
            return;
        }
        if action == Action::DiredJump {
            // magit-dired-jump: dired at the file at point, else the toplevel.
            let Some(view) = self.ed.magit.as_ref() else {
                return self.ed.set_err("Not in a Magit buffer");
            };
            let file = match view.action_at(self.ed.cur.line) {
                Some(RowAction::File(p, _) | RowAction::Hunk(p, ..)) => {
                    Some(view.repo.root.join(p))
                }
                _ => None,
            };
            let dir = file
                .as_ref()
                .and_then(|f| f.parent().map(Path::to_path_buf))
                .unwrap_or(view.repo.root.clone());
            // ponytail: opens the directory; point is not moved to the file.
            self.open_pick(dir, None);
            return;
        }
        if action == Action::DiffUnmerged {
            let (origin, from) = (self.cur, self.magit_from());
            let args = Repo::discover(&from)
                .map(|r| self.direct_menu_args(&r, 'd'))
                .unwrap_or_else(|_| crate::magit::menu_arguments(&self.ed, 'd'));
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                if !repo.merge_in_progress() {
                    return Err("No merge is in progress".into());
                }
                // magit--merge-range: merge base .. MERGE_HEAD.
                diff_view(
                    repo,
                    crate::magit::diff::Target::Range("HEAD...MERGE_HEAD".into()),
                    args,
                    origin,
                )
            });
            return;
        }
        if let Action::DiffContext(delta, count) = action {
            let Some(view) = self.ed.magit.as_mut() else {
                return;
            };
            let base = view
                .repo
                .read(&["config", "--get", "diff.context"])
                .ok()
                .and_then(|o| String::from_utf8_lossy(&o).trim().parse::<usize>().ok())
                .unwrap_or(3);
            let args: Option<&mut Vec<String>> = match &mut view.kind {
                Kind::Diff(_, a) | Kind::StashPatch(_, a) => Some(a),
                Kind::Patch(_) => Some(&mut view.patch_args),
                Kind::Status => Some(&mut view.status_diff_args),
                _ => None,
            };
            if let Some(args) = args {
                let current = args
                    .iter()
                    .find_map(|a| {
                        a.strip_prefix("-U")
                            .or_else(|| a.strip_prefix("--unified="))
                            .and_then(|n| n.parse::<usize>().ok())
                    })
                    .unwrap_or(base);
                let next = match delta.cmp(&0) {
                    std::cmp::Ordering::Greater => Some(current.saturating_add(count)),
                    std::cmp::Ordering::Less => Some(current.saturating_sub(count)),
                    std::cmp::Ordering::Equal => None,
                };
                args.retain(|a| !a.starts_with("-U") && !a.starts_with("--unified="));
                if let Some(n) = next {
                    args.push(format!("-U{n}"));
                }
                self.magit_action(Action::Refresh);
            }
            return;
        }
        if let Action::RevisionJump(part) = action {
            // A commit buffer: headers, optional related refs, message,
            // notes, diffstat, and diff.
            let Some(view) = self.ed.magit.as_ref() else {
                return;
            };
            let rows: Vec<&str> = view.rows.iter().map(|r| r.text.as_str()).collect();
            let is_related = |l: &str| {
                ["Parent:", "Merged:", "Contained:", "Follows:", "Precedes:"]
                    .iter()
                    .any(|p| l.starts_with(p))
            };
            let target = match part {
                "headers" => Some(0),
                "message" => {
                    // Skip headers -> blank -> optional related refs -> blank -> message.
                    let mut i = rows.iter().position(|l| l.trim().is_empty()).map(|b| b + 1);
                    if let Some(mut idx) = i {
                        if rows.get(idx).is_some_and(|l| is_related(l)) {
                            while rows.get(idx).is_some_and(|l| !l.trim().is_empty()) {
                                idx += 1;
                            }
                            while rows.get(idx).is_some_and(|l| l.trim().is_empty()) {
                                idx += 1;
                            }
                        }
                        i = (idx < rows.len()).then_some(idx);
                    }
                    i
                }
                "notes" => rows
                    .iter()
                    .position(|l| *l == "Notes:" || l.starts_with("Notes (")),
                "toggle" => {
                    let raw = view.raw_text();
                    let raw_lines: Vec<&str> = raw.lines().collect();
                    view.raw_at(self.ed.cur.line)
                        .and_then(|rl| crate::magit::diff::stat_or_diff(&raw_lines, rl))
                        .and_then(|target_raw| view.row_of_raw(target_raw))
                }
                // Prefer current file's diffstat line if cursor is on a file/hunk, else summary.
                "diffstat" => {
                    let raw = view.raw_text();
                    let raw_lines: Vec<&str> = raw.lines().collect();
                    let file_stat = view.raw_at(self.ed.cur.line).and_then(|rl| {
                        let loc = crate::magit::diff::location(&raw_lines, rl)?;
                        let f = loc.file.to_string_lossy();
                        rows.iter().position(|l| {
                            l.split_once(" | ").is_some_and(|(p, _)| {
                                crate::magit::diff::expand_stat_path(p.trim()) == f.as_ref()
                            })
                        })
                    });
                    file_stat.or_else(|| {
                        rows.iter()
                            .position(|l| crate::magit::diff::is_stat_summary(l))
                    })
                }
                _ => view.diff_files.keys().min().copied(),
            };
            match target {
                Some(i) => self.ed.set_cursor(i, 0),
                None => self.ed.set_msg(format!("No {part} section")),
            }
            return;
        }
        if action == Action::BlameVisitFile {
            let Some(b) = self.ed.blame.as_ref() else {
                return self.ed.set_err("Not in a blame buffer");
            };
            let Some(c) = b.chunk_at(self.ed.cur.line) else {
                return self.ed.set_err("No blame chunk here");
            };
            let (repo, rev, file, line) = (
                b.repo.clone(),
                c.rev.clone(),
                c.orig_file.clone(),
                c.orig_line,
            );
            self.start_magit(move || blob_outcome(repo, rev, file, line, None, None));
            return;
        }
        if action == Action::LogHalfLimit {
            let Some(view) = self.ed.magit.as_mut() else {
                return self.ed.set_err("Not in a log buffer");
            };
            match &mut view.kind {
                Kind::Log(_, args) => {
                    let n = crate::magit::log::limit(args).map(|n| (n / 2).max(1));
                    *args = crate::magit::log::with_limit(args, n);
                }
                Kind::FileLog(_, follow) => {
                    let cur = view.file_log_args.get_or_insert_with(|| {
                        if *follow {
                            vec!["-n256".into(), "--follow".into()]
                        } else {
                            vec!["-n256".into(), "--graph".into(), "--decorate".into()]
                        }
                    });
                    let n = crate::magit::log::limit(cur).map(|n| (n / 2).max(1));
                    *cur = crate::magit::log::with_limit(cur, n);
                }
                Kind::Reflog(_) => {
                    let def = crate::magit::options::int("magit-reflog-limit", 256).max(1) as usize;
                    match view.reflog_limit {
                        Some(None) => {}
                        Some(Some(cur)) => view.reflog_limit = Some(Some((cur / 2).max(1))),
                        None => view.reflog_limit = Some(Some((def / 2).max(1))),
                    }
                }
                Kind::Stashes => {
                    if let Some(cur) = view.stashes_limit {
                        view.stashes_limit = Some((cur / 2).max(1));
                    }
                }
                _ => return self.ed.set_err("Not in a log buffer"),
            }
            self.magit_action(Action::Refresh);
            return;
        }
        if action == Action::Version {
            return self
                .ed
                .set_msg(concat!("Magit port in fred ", env!("CARGO_PKG_VERSION")));
        }
        if action == Action::LogRefresh {
            let args = crate::magit::effective_menu_arguments(&self.ed, 'l');
            match self.ed.magit.as_mut() {
                Some(view) if view.kind == Kind::Status => view.status_log_args = args,
                Some(view) => match &mut view.kind {
                    Kind::Log(_, buffer_args) => *buffer_args = args,
                    Kind::FileLog(_, follow) => {
                        *follow = args.iter().any(|a| a == "--follow");
                        view.file_log_args = Some(args);
                    }
                    Kind::Reflog(_) => {
                        return self
                            .ed
                            .set_err("Cannot change log arguments in reflog buffers");
                    }
                    Kind::Cherry(..) => {
                        return self
                            .ed
                            .set_err("Cannot change log arguments in cherry buffers");
                    }
                    _ => return self.ed.set_err("Not in a log buffer"),
                },
                None => return self.ed.set_err("Not in a log buffer"),
            }
            self.magit_action(Action::Refresh);
            return;
        }
        if action == Action::ProcessBuffer {
            self.git_log.extend(crate::magit::repo::take_calls());
            let excess = self.git_log.len().saturating_sub(1000);
            self.git_log.drain(..excess);
            // magit-process-buffer: this repository's Git commands, newest last.
            let Ok(repo) = Repo::discover(&self.magit_from()) else {
                return self.ed.set_err("not in a Git repository");
            };
            let mut view = View::status(repo.clone(), Default::default());
            view.kind = Kind::Process;
            view.return_to = self.cur;
            view.rows = vec![Row {
                text: format!("Git commands in {} (q return)", repo.root.display()),
                action: None,
            }];
            for (root, line, result) in &self.git_log {
                if *root != repo.root {
                    continue;
                }
                view.rows.push(Row {
                    text: format!("{} git {line}", if result.is_ok() { "  0" } else { "  1" }),
                    action: None,
                });
                if let Err(e) = result {
                    for l in e.lines() {
                        view.rows.push(Row {
                            text: format!("    {}", label(Path::new(l))),
                            action: None,
                        });
                    }
                }
            }
            if view.rows.len() == 1 {
                view.rows.push(Row {
                    text: "No Git commands run yet".into(),
                    action: None,
                });
            }
            let last = view.rows.len() - 1;
            self.install_magit(view, None, last);
            return;
        }
        if action == Action::StashPush {
            let (origin, from) = (self.cur, self.magit_from());
            let args = crate::magit::menu_arguments(&self.ed, 'Q');
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                // Options, then the file limit after "--" as a literal pathspec.
                let mut argv: Vec<OsString> = vec!["stash".into(), "push".into()];
                argv.extend(
                    args.iter()
                        .filter(|a| !a.starts_with("-- "))
                        .map(OsString::from),
                );
                argv.push("--".into());
                for f in args.iter().filter_map(|a| a.strip_prefix("-- ")) {
                    argv.push(format!(":(literal){f}").into());
                }
                let next = match repo.run(&argv, None) {
                    Ok(out) => {
                        let text = String::from_utf8_lossy(&out);
                        let msg = if text.contains("No local changes to save") {
                            "No local changes to save"
                        } else {
                            "Stashed"
                        };
                        crate::magit::branch::Next::Done(Ok(msg.into()))
                    }
                    Err(e) => crate::magit::branch::Next::Done(Err(e)),
                };
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if action == Action::RefreshAll {
            let Some(repo) = self.ed.magit.as_ref().map(|v| v.repo.clone()) else {
                return;
            };
            for ed in self.editors_mut() {
                if let Some(view) = &mut ed.magit
                    && view.repo == repo
                {
                    view.dirty = true;
                }
            }
            self.magit_action(Action::Refresh);
            return;
        }
        if action == Action::ToggleTextMode {
            if let Some(view) = self.ed.magit.as_mut() {
                view.text_mode = !view.text_mode;
                let on = view.text_mode;
                self.ed.set_msg(if on {
                    "Magit text mode enabled (C-t or \\ to return)"
                } else {
                    "Magit mode restored"
                });
            }
            return;
        }
        if let Action::Fold(how) = action {
            use crate::magit::Fold;
            let Some(mut view) = self.ed.magit.as_deref().cloned() else {
                return;
            };
            // Diff, revision and stash buffers support file/hunk levels & cycles.
            if matches!(
                view.kind,
                Kind::Diff(..) | Kind::Patch(_) | Kind::StashPatch(..)
            ) {
                let raw_text = view.raw_text().into_owned();
                let raw_lines: Vec<&str> = raw_text.lines().collect();
                let sections = crate::magit::diff::file_sections(&raw_lines);
                let all_hunks: Vec<usize> = sections
                    .iter()
                    .flat_map(|(_, _, _, _, hunks)| hunks.iter().copied())
                    .collect();
                let cur_raw = view.raw_at(self.ed.cur.line);
                let on_file_heading = view.diff_files.contains_key(&self.ed.cur.line);
                let cur_file_idx = cur_raw.and_then(|r| {
                    sections
                        .iter()
                        .position(|(_, _, start, end, _)| r >= *start && r < *end)
                });
                let cur_hunk = (!on_file_heading)
                    .then(|| {
                        cur_raw.and_then(|r| {
                            cur_file_idx
                                .and_then(|fi| sections[fi].4.iter().copied().rfind(|&h| h <= r))
                        })
                    })
                    .flatten();
                let is_file_folded =
                    |v: &View, file: &str, deleted: bool| deleted != v.diff_toggled.contains(file);
                let set_file_folded = |v: &mut View, file: &str, deleted: bool, fold: bool| {
                    if fold != deleted {
                        v.diff_toggled.insert(file.to_owned());
                    } else {
                        v.diff_toggled.remove(file);
                    }
                };
                let set_all_files_folded = |v: &mut View, fold: bool| {
                    v.diff_toggled.clear();
                    for (f, deleted, ..) in &sections {
                        if fold != *deleted {
                            v.diff_toggled.insert(f.clone());
                        }
                    }
                };
                let mut target_raw: Option<usize> = None;
                let effective = match how {
                    Fold::CycleGlobal => {
                        let any_file_folded = sections
                            .iter()
                            .any(|(f, del, ..)| is_file_folded(&view, f, *del));
                        if any_file_folded {
                            if all_hunks.is_empty() {
                                Fold::Level(4)
                            } else {
                                Fold::Level(3)
                            }
                        } else if !view.diff_closed_hunks.is_empty() {
                            Fold::Level(4)
                        } else {
                            Fold::Level(1)
                        }
                    }
                    other => other,
                };
                match effective {
                    Fold::Cycle => {
                        if on_file_heading && let Some(fi) = cur_file_idx {
                            let (file, del, start, _, hunks) = &sections[fi];
                            if is_file_folded(&view, file, *del) {
                                set_file_folded(&mut view, file, *del, false);
                                for &h in hunks {
                                    view.diff_closed_hunks.insert(h);
                                }
                            } else if hunks.iter().any(|h| view.diff_closed_hunks.contains(h)) {
                                for h in hunks {
                                    view.diff_closed_hunks.remove(h);
                                }
                            } else {
                                set_file_folded(&mut view, file, *del, true);
                                for h in hunks {
                                    view.diff_closed_hunks.remove(h);
                                }
                            }
                            target_raw = Some(*start);
                        } else if let Some(h) = cur_hunk {
                            if !view.diff_closed_hunks.remove(&h) {
                                view.diff_closed_hunks.insert(h);
                            }
                            target_raw = Some(h);
                        } else if let Some(fi) = cur_file_idx {
                            let (file, del, start, _, _) = &sections[fi];
                            let folded = is_file_folded(&view, file, *del);
                            set_file_folded(&mut view, file, *del, !folded);
                            target_raw = Some(*start);
                        }
                    }
                    Fold::ToggleChildren => {
                        if let Some(fi) = cur_file_idx {
                            let (file, del, start, _, hunks) = &sections[fi];
                            let any_closed = is_file_folded(&view, file, *del)
                                || hunks.iter().any(|h| view.diff_closed_hunks.contains(h));
                            set_file_folded(&mut view, file, *del, false);
                            if any_closed {
                                for h in hunks {
                                    view.diff_closed_hunks.remove(h);
                                }
                            } else if !hunks.is_empty() {
                                for &h in hunks {
                                    view.diff_closed_hunks.insert(h);
                                }
                                target_raw = Some(*start);
                            }
                        }
                    }
                    Fold::ShowHeadings => {
                        if let Some(fi) = cur_file_idx {
                            let (file, del, start, _, hunks) = &sections[fi];
                            set_file_folded(&mut view, file, *del, false);
                            for &h in hunks {
                                view.diff_closed_hunks.insert(h);
                            }
                            target_raw = Some(*start);
                        } else {
                            set_all_files_folded(&mut view, false);
                            view.diff_closed_hunks = all_hunks.into_iter().collect();
                        }
                    }
                    Fold::Hide => {
                        if let Some(h) = cur_hunk {
                            view.diff_closed_hunks.insert(h);
                            target_raw = Some(h);
                        } else if let Some(fi) = cur_file_idx {
                            let (file, del, start, _, _) = &sections[fi];
                            set_file_folded(&mut view, file, *del, true);
                            target_raw = Some(*start);
                        }
                    }
                    Fold::Show => {
                        if let Some(h) = cur_hunk {
                            view.diff_closed_hunks.remove(&h);
                        } else if let Some(fi) = cur_file_idx {
                            let (file, del, ..) = &sections[fi];
                            set_file_folded(&mut view, file, *del, false);
                        }
                    }
                    Fold::HideChildren => {
                        if let Some(fi) = cur_file_idx {
                            let (_, _, start, _, hunks) = &sections[fi];
                            for &h in hunks {
                                view.diff_closed_hunks.insert(h);
                            }
                            target_raw = cur_hunk.or(Some(*start));
                        }
                    }
                    Fold::ShowChildren => {
                        if let Some(fi) = cur_file_idx {
                            let (file, del, _, _, hunks) = &sections[fi];
                            set_file_folded(&mut view, file, *del, false);
                            for h in hunks {
                                view.diff_closed_hunks.remove(h);
                            }
                        }
                    }
                    Fold::LevelHere(n) => {
                        if let Some(fi) = cur_file_idx {
                            let (file, del, start, _, hunks) = &sections[fi];
                            match n {
                                1 | 2 => {
                                    set_file_folded(&mut view, file, *del, true);
                                    for h in hunks {
                                        view.diff_closed_hunks.remove(h);
                                    }
                                    target_raw = Some(*start);
                                }
                                3 => {
                                    set_file_folded(&mut view, file, *del, false);
                                    for &h in hunks {
                                        view.diff_closed_hunks.insert(h);
                                    }
                                    target_raw = Some(*start);
                                }
                                _ => {
                                    set_file_folded(&mut view, file, *del, false);
                                    for h in hunks {
                                        view.diff_closed_hunks.remove(h);
                                    }
                                }
                            }
                        }
                    }
                    Fold::Level(1 | 2) => {
                        set_all_files_folded(&mut view, true);
                        view.diff_closed_hunks.clear();
                    }
                    Fold::Level(3) => {
                        set_all_files_folded(&mut view, false);
                        view.diff_closed_hunks = all_hunks.into_iter().collect();
                    }
                    Fold::Level(_) | Fold::CycleGlobal => {
                        set_all_files_folded(&mut view, false);
                        view.diff_closed_hunks.clear();
                    }
                }
                let raw = std::mem::take(&mut view.raw);
                view.set_diff(raw);
                let target = target_raw
                    .and_then(|r| view.row_of_raw(r))
                    .unwrap_or(self.ed.cur.line);
                self.install_magit(view, None, target);
                return;
            }
            if view.kind != Kind::Status {
                return self.ed.set_err("Folding needs a status or diff buffer");
            }
            let selected = view.action_at(self.ed.cur.line);
            let fallback = self.ed.cur.line;
            // Files whose diffs to load and show.
            let files_of = |view: &crate::magit::View, s: Section| -> Vec<(PathBuf, bool)> {
                if !matches!(s, Section::Unstaged | Section::Staged) {
                    return vec![];
                }
                view.snapshot
                    .entries
                    .iter()
                    .filter(|e| s.contains(e))
                    .map(|e| (e.path.clone(), s == Section::Staged))
                    .collect()
            };
            let mut load = vec![];
            let mut fold_loaded_hunks = false;
            let mut heading = None;
            let mut hunk_header: Option<(PathBuf, bool, usize)> = None;
            let effective = match how {
                Fold::CycleGlobal => {
                    // Three-state global cycle:
                    // 1) any visible section closed -> Level(2) (all sections open, files collapsed)
                    // 2) any unstaged/staged file not expanded, any hunk closed, or any bisect item
                    //    collapsed -> Level(4)
                    // 3) all expanded -> Level(1) (all sections collapsed)
                    let any_section_closed = view.rows.iter().any(|r| {
                        matches!(r.action, Some(RowAction::Section(s)) if view.closed.contains(&s))
                    });
                    let expandable: Vec<(PathBuf, bool)> = files_of(&view, Section::Unstaged)
                        .into_iter()
                        .chain(files_of(&view, Section::Staged))
                        .collect();
                    let any_bisect_closed =
                        view.open_bisect_items.len() < view.snapshot.extra.bisect_log.len();
                    if any_section_closed {
                        Fold::Level(2)
                    } else if expandable.iter().any(|k| !view.expanded.contains(k))
                        || !view.closed_hunks.is_empty()
                        || any_bisect_closed
                    {
                        Fold::Level(4)
                    } else {
                        Fold::Level(1)
                    }
                }
                other => other,
            };
            match (effective, &selected) {
                (Fold::Level(n), _) => {
                    view.expanded.clear();
                    view.closed.clear();
                    view.closed_hunks.clear();
                    view.open_bisect_items.clear();
                    if n == 1 {
                        for r in &view.rows {
                            if let Some(RowAction::Section(s)) = r.action {
                                view.closed.insert(s);
                            }
                        }
                    }
                    if n >= 3 {
                        load.extend(files_of(&view, Section::Unstaged));
                        load.extend(files_of(&view, Section::Staged));
                        fold_loaded_hunks = n == 3;
                    }
                    if n >= 4 {
                        for i in 0..view.snapshot.extra.bisect_log.len() {
                            view.open_bisect_items.insert(i);
                        }
                    }
                }
                (Fold::LevelHere(n), Some(_)) => {
                    // The top-level section around point: the nearest heading
                    // above (commits and stashes included); point moves to it.
                    let s = view.rows[..=fallback.min(view.rows.len().saturating_sub(1))]
                        .iter()
                        .rev()
                        .find_map(|r| match r.action {
                            Some(RowAction::Section(s)) => Some(s),
                            _ => None,
                        });
                    if let Some(s) = s {
                        heading = Some(RowAction::Section(s));
                        let staged = s == Section::Staged;
                        if n == 1 {
                            view.closed.insert(s);
                            if s == Section::BisectLog {
                                view.open_bisect_items.clear();
                            }
                        } else {
                            view.closed.remove(&s);
                            if matches!(s, Section::Unstaged | Section::Staged) {
                                view.expanded.retain(|(_, st)| *st != staged);
                                view.closed_hunks.retain(|(_, st, _)| *st != staged);
                            }
                            if s == Section::BisectLog {
                                view.open_bisect_items.clear();
                                if n >= 3 {
                                    for i in 0..view.snapshot.extra.bisect_log.len() {
                                        view.open_bisect_items.insert(i);
                                    }
                                }
                            }
                        }
                        if n >= 3 {
                            load.extend(files_of(&view, s));
                            fold_loaded_hunks = n == 3;
                        }
                    }
                }
                (Fold::ShowHeadings, Some(RowAction::Section(s))) => {
                    view.closed.remove(s);
                    if matches!(s, Section::Unstaged | Section::Staged) {
                        load.extend(files_of(&view, *s));
                        fold_loaded_hunks = true;
                    } else if *s == Section::BisectLog {
                        view.open_bisect_items.clear();
                    }
                }
                (Fold::ShowHeadings, Some(RowAction::File(p, s)))
                    if matches!(s, Section::Unstaged | Section::Staged) =>
                {
                    load.push((p.clone(), *s == Section::Staged));
                    fold_loaded_hunks = true;
                }
                (Fold::Cycle, Some(RowAction::Section(s))) => {
                    if view.closed.remove(s) {
                        // State 1 -> 2: open section with children collapsed.
                        if matches!(s, Section::Unstaged | Section::Staged) {
                            let staged = *s == Section::Staged;
                            view.expanded.retain(|(_, st)| *st != staged);
                        }
                        if *s == Section::BisectLog {
                            view.open_bisect_items.clear();
                        }
                    } else if matches!(s, Section::Unstaged | Section::Staged) {
                        let files = files_of(&view, *s);
                        let staged = *s == Section::Staged;
                        let all_open = files.iter().all(|k| view.expanded.contains(k))
                            && !view.closed_hunks.iter().any(|(_, st, _)| *st == staged);
                        if !files.is_empty() && !all_open {
                            // State 2 -> 3: expand all files & hunks in this section.
                            view.closed_hunks.retain(|(_, st, _)| *st != staged);
                            load.extend(files);
                        } else {
                            // State 3 -> 1: hide section.
                            view.closed.insert(*s);
                        }
                    } else if *s == Section::BisectLog
                        && !view.snapshot.extra.bisect_log.is_empty()
                        && view.open_bisect_items.len() < view.snapshot.extra.bisect_log.len()
                    {
                        for i in 0..view.snapshot.extra.bisect_log.len() {
                            view.open_bisect_items.insert(i);
                        }
                    } else {
                        view.closed.insert(*s);
                    }
                }
                (Fold::Cycle, Some(RowAction::File(p, s)))
                    if matches!(s, Section::Unstaged | Section::Staged) =>
                {
                    let key = (p.clone(), *s == Section::Staged);
                    if !view.expanded.contains(&key) {
                        // State 1 -> 2: expand file with hunks collapsed.
                        load.push(key);
                        fold_loaded_hunks = true;
                    } else if view
                        .closed_hunks
                        .iter()
                        .any(|(hp, hs, _)| hp == p && *hs == key.1)
                    {
                        // State 2 -> 3: open all hunks in this file.
                        view.closed_hunks
                            .retain(|(hp, hs, _)| !(hp == p && *hs == key.1));
                    } else {
                        // State 3 -> 1: collapse file.
                        view.expanded.remove(&key);
                    }
                }
                (Fold::Cycle, Some(RowAction::Hunk(p, staged, hunk, _))) => {
                    let key = (p.clone(), *staged, *hunk);
                    if !view.closed_hunks.remove(&key) {
                        view.closed_hunks.insert(key);
                        hunk_header = Some((p.clone(), *staged, *hunk));
                    }
                }
                (Fold::Cycle, Some(RowAction::BisectItem(idx))) => {
                    if !view.open_bisect_items.remove(idx) {
                        view.open_bisect_items.insert(*idx);
                    }
                }
                (Fold::ToggleChildren, Some(RowAction::Section(s))) => {
                    if matches!(s, Section::Unstaged | Section::Staged) {
                        let staged = *s == Section::Staged;
                        let files = files_of(&view, *s);
                        if files.iter().any(|k| view.expanded.contains(k)) {
                            view.expanded.retain(|(_, st)| *st != staged);
                        } else {
                            view.closed.remove(s);
                            load.extend(files);
                        }
                    } else if *s == Section::BisectLog {
                        if view.open_bisect_items.is_empty() {
                            view.closed.remove(s);
                            for i in 0..view.snapshot.extra.bisect_log.len() {
                                view.open_bisect_items.insert(i);
                            }
                        } else {
                            view.open_bisect_items.clear();
                        }
                    }
                }
                (Fold::ToggleChildren, Some(RowAction::File(p, s)))
                    if matches!(s, Section::Unstaged | Section::Staged) =>
                {
                    let key = (p.clone(), *s == Section::Staged);
                    let any_closed = !view.expanded.contains(&key)
                        || view
                            .closed_hunks
                            .iter()
                            .any(|(hp, hs, _)| hp == p && *hs == key.1);
                    if any_closed {
                        view.closed_hunks
                            .retain(|(hp, hs, _)| !(hp == p && *hs == key.1));
                        load.push(key);
                    } else if let Some(d) = view.diffs.get(&key) {
                        for h in 0..d.hunks.len() {
                            view.closed_hunks.insert((p.clone(), key.1, h));
                        }
                    }
                }
                (Fold::Show, Some(RowAction::Section(s))) => {
                    view.closed.remove(s);
                }
                (Fold::Hide, Some(RowAction::Section(s))) => {
                    view.closed.insert(*s);
                }
                (Fold::ShowChildren, Some(RowAction::Section(s))) => {
                    view.closed.remove(s);
                    if matches!(s, Section::Unstaged | Section::Staged) {
                        let staged = *s == Section::Staged;
                        view.closed_hunks.retain(|(_, st, _)| *st != staged);
                        load.extend(files_of(&view, *s));
                    } else if *s == Section::BisectLog {
                        for i in 0..view.snapshot.extra.bisect_log.len() {
                            view.open_bisect_items.insert(i);
                        }
                    }
                }
                (Fold::HideChildren, Some(RowAction::Section(s))) => {
                    if matches!(s, Section::Unstaged | Section::Staged) {
                        let staged = *s == Section::Staged;
                        view.expanded.retain(|(_, st)| *st != staged);
                    } else if *s == Section::BisectLog {
                        view.open_bisect_items.clear();
                    }
                }
                (Fold::Show | Fold::ShowChildren, Some(RowAction::File(p, s)))
                    if matches!(s, Section::Unstaged | Section::Staged) =>
                {
                    view.closed_hunks
                        .retain(|(hp, hs, _)| !(hp == p && *hs == (*s == Section::Staged)));
                    load.push((p.clone(), *s == Section::Staged));
                }
                (Fold::Hide, Some(RowAction::File(p, s))) => {
                    view.expanded.remove(&(p.clone(), *s == Section::Staged));
                }
                (Fold::HideChildren, Some(RowAction::File(p, s)))
                    if matches!(s, Section::Unstaged | Section::Staged) =>
                {
                    let key = (p.clone(), *s == Section::Staged);
                    if let Some(d) = view.diffs.get(&key) {
                        for h in 0..d.hunks.len() {
                            view.closed_hunks.insert((p.clone(), key.1, h));
                        }
                    }
                }
                (Fold::Show, Some(RowAction::Hunk(p, staged, hunk, _))) => {
                    view.closed_hunks.remove(&(p.clone(), *staged, *hunk));
                }
                (Fold::Hide, Some(RowAction::Hunk(p, staged, hunk, _))) => {
                    view.closed_hunks.insert((p.clone(), *staged, *hunk));
                    hunk_header = Some((p.clone(), *staged, *hunk));
                }
                (Fold::HideChildren, Some(RowAction::Hunk(p, staged, ..))) => {
                    view.expanded.remove(&(p.clone(), *staged));
                }
                (Fold::Show, Some(RowAction::BisectItem(idx))) => {
                    view.open_bisect_items.insert(*idx);
                }
                (Fold::Hide, Some(RowAction::BisectItem(idx))) => {
                    view.open_bisect_items.remove(idx);
                }
                _ => {}
            }
            let selected = heading.or(selected);
            if load.is_empty() {
                view.rebuild();
                if let Some((hp, hs, hh)) = hunk_header {
                    let target = view
                        .rows
                        .iter()
                        .position(|r| {
                            matches!(
                                &r.action,
                                Some(RowAction::Hunk(p, s, h, _))
                                    if *p == hp && *s == hs && *h == hh
                            )
                        })
                        .unwrap_or(fallback);
                    self.install_magit(view, None, target);
                } else {
                    self.install_magit(view, selected, fallback);
                }
                return;
            }
            self.start_magit(move || {
                for key in load {
                    let diff = view
                        .repo
                        .diff_with_args(&key.0, key.1, &view.status_diff_args)?;
                    let hunk_count = diff.hunks.len();
                    view.diffs.insert(key.clone(), diff);
                    view.expanded.insert(key.clone());
                    if fold_loaded_hunks {
                        for h in 0..hunk_count {
                            view.closed_hunks.insert((key.0.clone(), key.1, h));
                        }
                    } else {
                        view.closed_hunks
                            .retain(|(p, s, _)| !(p == &key.0 && *s == key.1));
                    }
                }
                view.rebuild();
                Ok(Outcome::View(Box::new(view), selected, fallback))
            });
            return;
        }
        if action == Action::RebaseShowCommit || matches!(action, Action::RebaseScrollCommit(_)) {
            let Some(plan) = self.ed.rebase_todo.clone() else {
                return self.ed.set_err("Not in a rebase todo buffer");
            };
            let text = self.ed.buf.line(self.ed.cur.line);
            let cc = crate::magit::message::comment_char(Some(&plan.repo));
            let Some(id) =
                crate::magit::rebase::line_commit_with_cc(&text, Some(cc)).map(str::to_owned)
            else {
                return self.ed.set_err("No commit on this line");
            };
            // git-rebase-show-or-scroll-up/down: if another window already displays
            // this commit, scroll that window instead of replacing the todo buffer.
            if let Action::RebaseScrollCommit(down) = action {
                let target_buf = self.windows.iter().find_map(|w| {
                    if w.buf == self.cur {
                        return None;
                    }
                    let ed = self.ed_at(w.buf);
                    let v = ed.magit.as_ref()?;
                    let shown_id = match &v.kind {
                        Kind::Diff(Target::Commit(c), _) | Kind::Patch(c) => c,
                        _ => return None,
                    };
                    (shown_id.starts_with(&id) || id.starts_with(shown_id)).then_some(w.buf)
                });
                if let Some(b) = target_buf
                    && let Some(slot) = self.bufs.get_mut(b).and_then(Option::as_mut)
                {
                    let page = (self.area.height as usize).saturating_sub(4).max(1);
                    let max_line = slot.ed.buf.len_lines().saturating_sub(1);
                    let cur_line = slot.ed.cur.line;
                    let next = if down {
                        (cur_line + page).min(max_line)
                    } else {
                        cur_line.saturating_sub(page)
                    };
                    slot.ed.set_cursor(next, 0);
                    return;
                }
            }
            let diff_args = self.direct_menu_args(&plan.repo, 'd');
            let origin = self.cur;
            self.start_magit(move || {
                let full = plan
                    .repo
                    .read(&[
                        "rev-parse",
                        "--verify",
                        "-q",
                        "--end-of-options",
                        &format!("{id}^{{commit}}"),
                    ])
                    .map_err(|_| format!("unknown commit {id}"))?;
                let full = String::from_utf8_lossy(&full).trim().to_owned();
                diff_view(
                    plan.repo,
                    crate::magit::diff::Target::Commit(full),
                    diff_args,
                    origin,
                )
            });
            return;
        }
        if let Action::DiffRefresh(how) = action {
            use crate::magit::diff::Refresh;
            // magit-diff-toggle-file-filter: swap the "-- file" limit with
            // the suspended one.
            if how == Refresh::FileFilter {
                let toggled = match self.ed.magit.as_mut() {
                    Some(view) => match &mut view.kind {
                        Kind::Diff(_, args) | Kind::StashPatch(_, args) => {
                            let current: Vec<String> = args
                                .iter()
                                .filter(|a| a.starts_with("-- "))
                                .cloned()
                                .collect();
                            if current.is_empty() && view.suspended.is_empty() {
                                Err("No file filter to toggle; set one with -- in the diff menu")
                            } else {
                                args.retain(|a| !a.starts_with("-- "));
                                args.extend(std::mem::take(&mut view.suspended));
                                view.suspended = current;
                                Ok(())
                            }
                        }
                        Kind::Patch(_) => {
                            let current: Vec<String> = view
                                .patch_args
                                .iter()
                                .filter(|a| a.starts_with("-- "))
                                .cloned()
                                .collect();
                            if current.is_empty() && view.suspended.is_empty() {
                                Err("No file filter to toggle; set one with -- in the diff menu")
                            } else {
                                view.patch_args.retain(|a| !a.starts_with("-- "));
                                view.patch_args.extend(std::mem::take(&mut view.suspended));
                                view.suspended = current;
                                Ok(())
                            }
                        }
                        Kind::Status => {
                            let current: Vec<String> = view
                                .status_diff_args
                                .iter()
                                .filter(|a| a.starts_with("-- "))
                                .cloned()
                                .collect();
                            if current.is_empty() && view.suspended.is_empty() {
                                Err("No file filter to toggle; set one with -- in the diff menu")
                            } else {
                                view.status_diff_args.retain(|a| !a.starts_with("-- "));
                                view.status_diff_args
                                    .extend(std::mem::take(&mut view.suspended));
                                view.suspended = current;
                                Ok(())
                            }
                        }
                        _ => Err("Not in a diff buffer"),
                    },
                    None => Err("Not in a diff buffer"),
                };
                match toggled {
                    Ok(()) => self.magit_action(Action::Refresh),
                    Err(e) => self.ed.set_err(e),
                }
                return;
            }
            let args = crate::magit::menu_arguments(&self.ed, 'd');
            let changed = match self.ed.magit.as_mut() {
                Some(view) => match &mut view.kind {
                    Kind::Diff(target, buffer_args) => match how {
                        Refresh::Buffer => {
                            // --cached is part of what the buffer shows, not a menu option.
                            let cached = buffer_args.iter().any(|a| a == "--cached");
                            *buffer_args = args;
                            if cached {
                                buffer_args.push("--cached".into());
                            }
                            Ok(())
                        }
                        how => target.refreshed(how).map(|t| *target = t),
                    },
                    Kind::StashPatch(_, buffer_args) if how == Refresh::Buffer => {
                        *buffer_args = stash_diff_args(args);
                        Ok(())
                    }
                    Kind::Patch(_) if how == Refresh::Buffer => {
                        view.patch_args = args;
                        Ok(())
                    }
                    Kind::Status if how == Refresh::Buffer => {
                        view.status_diff_args = args;
                        Ok(())
                    }
                    _ => Err("Not in a diff buffer".into()),
                },
                None => Err("Not in a diff buffer".into()),
            };
            match changed {
                Ok(()) => self.magit_action(Action::Refresh),
                Err(e) => self.ed.set_err(e),
            }
            return;
        }
        if let Action::Answered(repo, Question::Apply(op), answers, _) = action {
            let origin = self.cur;
            self.start_magit(move || {
                let next = repo
                    .apply_step(op, answers.first().map(String::as_str).unwrap_or(""))
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::ApplyOp(kind) = action {
            use crate::magit::apply::{Kind as AK, Op, Thing};
            let Some(view) = self.ed.magit.as_deref() else {
                return;
            };
            // magit-stage-modified / magit-unstage-all: honor buffer file filters
            // and upstream's confirmation predicates (using live repo status in non-Status buffers).
            if matches!(kind, AK::StageModified | AK::UnstageAll) {
                let snap = if view.kind == Kind::Status {
                    view.snapshot.clone()
                } else {
                    view.repo.status().unwrap_or_else(|_| view.snapshot.clone())
                };
                let any_staged = snap.entries.iter().any(|e| e.staged);
                if kind == AK::UnstageAll && !any_staged {
                    return self.ed.set_err("Nothing to unstage");
                }
                let confirm = if kind == AK::StageModified {
                    any_staged
                } else {
                    snap.entries.iter().any(|e| e.unstaged || e.untracked)
                };
                let arg_slice: &[String] = match &view.kind {
                    Kind::Diff(_, a) | Kind::StashPatch(_, a) => a,
                    Kind::Patch(_) => &view.patch_args,
                    _ => &view.status_diff_args,
                };
                let files: Vec<PathBuf> = arg_slice
                    .iter()
                    .filter_map(|a| a.strip_prefix("-- "))
                    .flat_map(|s| crate::magit::status::split_filter_paths(&view.repo.root, s))
                    .map(PathBuf::from)
                    .collect();
                let (repo, origin) = (view.repo.clone(), self.cur);
                let op = Op {
                    kind,
                    thing: Some(Thing::All { confirm, files }),
                };
                match op.question() {
                    Err(e) => self.ed.set_err(e),
                    Ok(Some(q)) => crate::magit::prompt(
                        &mut self.ed,
                        crate::magit::Prompt::Ask(
                            repo,
                            Question::Apply(op),
                            vec![],
                            vec![q],
                            vec![],
                        ),
                    ),
                    Ok(None) => self.start_magit(move || {
                        let next = repo
                            .apply_step(op, "")
                            .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                        Ok(branch_outcome(repo, next, origin))
                    }),
                }
                return;
            }
            // magit-discard in magit-diff-unstaged / magit-diff-staged buffers.
            if kind == AK::Discard
                && matches!(
                    view.kind,
                    Kind::Diff(
                        crate::magit::diff::Target::Unstaged | crate::magit::diff::Target::Staged,
                        _
                    )
                )
            {
                let line = self.ed.cur.line;
                if let Err(e) = diff_patch_at(view, line) {
                    return self.ed.set_err(e);
                }
                let side = if matches!(view.kind, Kind::Diff(crate::magit::diff::Target::Staged, _))
                {
                    "staged"
                } else {
                    "unstaged"
                };
                let repo = view.repo.clone();
                crate::magit::prompt(
                    &mut self.ed,
                    crate::magit::Prompt::Ask(
                        repo,
                        Question::DiscardDiff(line, None),
                        vec![],
                        vec![format!("Discard {side} change? (y or n) ")],
                        vec![],
                    ),
                );
                return;
            }
            // magit-discard-hunk on a UU conflict hunk: resolve via smerge!
            if kind == AK::Discard
                && let Some(RowAction::Hunk(p, false, _, file_line)) =
                    view.action_at(self.ed.cur.line)
                && view
                    .snapshot
                    .entries
                    .iter()
                    .any(|e| e.path == p && e.conflict && e.xy == "UU")
            {
                let repo = view.repo.clone();
                if self.try_smerge_current_in_file(&repo, &p, file_line) {
                    return;
                }
                crate::magit::prompt(
                    &mut self.ed,
                    crate::magit::Prompt::Ask(
                        repo,
                        Question::SmergeSide(p, file_line),
                        vec![],
                        vec!["Keep side: [o]urs/upper, [b]ase, [t]heirs/lower? ".into()],
                        vec![],
                    ),
                );
                return;
            }
            // The files and statuses this buffer showed (honoring -- <file> filters).
            let shown = |s: Section| -> Vec<PathBuf> {
                view.snapshot
                    .entries
                    .iter()
                    .filter(|e| s.contains(e) && status_matches_filter(view, &e.path))
                    .map(|e| e.path.clone())
                    .collect()
            };
            let thing = match view.action_at(self.ed.cur.line) {
                Some(RowAction::Section(s)) => Some(Thing::Section(s, shown(s))),
                Some(RowAction::File(p, s)) => {
                    let xy = view
                        .snapshot
                        .entries
                        .iter()
                        .find(|e| e.path == p)
                        .map(|e| e.xy.clone())
                        .unwrap_or_default();
                    Some(Thing::File(p, s, xy))
                }
                Some(RowAction::Hunk(p, staged, i, _)) => view
                    .diffs
                    .get(&(p, staged))
                    .map(|d| Thing::Hunk(d.clone(), i)),
                _ => None,
            };
            let (repo, origin) = (view.repo.clone(), self.cur);
            let op = Op { kind, thing };
            match op.question() {
                Err(e) => self.ed.set_err(e),
                Ok(Some(q)) => crate::magit::prompt(
                    &mut self.ed,
                    crate::magit::Prompt::Ask(repo, Question::Apply(op), vec![], vec![q], vec![]),
                ),
                Ok(None) => self.start_magit(move || {
                    let next = repo
                        .apply_step(op, "")
                        .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                    Ok(branch_outcome(repo, next, origin))
                }),
            }
            return;
        }
        if let Action::Answered(repo, Question::Configure(op), answers, defaults) = action {
            let origin = self.cur;
            let scope = if is_remote_configure(&op) {
                self.ed
                    .magit_remote_scope_ready
                    .then(|| self.ed.magit_remote_scope.clone())
                    .flatten()
            } else {
                self.ed
                    .magit_branch_scope_ready
                    .then(|| self.ed.magit_branch_scope.clone())
                    .flatten()
            };
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .configure_step_with(op, &merged, &defaults, scope.as_deref(), 0)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Configure(op) = action {
            let (origin, from) = (self.cur, self.magit_from());
            let remote_cfg = is_remote_configure(&op);
            let scope = if remote_cfg {
                self.ed
                    .magit_remote_scope_ready
                    .then(|| self.ed.magit_remote_scope.clone())
                    .flatten()
            } else {
                self.ed
                    .magit_branch_scope_ready
                    .then(|| self.ed.magit_branch_scope.clone())
                    .flatten()
            };
            if self.ed.magit_reopen_menu.is_none()
                && !matches!(
                    op,
                    crate::magit::configure::Op::Upstream
                        | crate::magit::configure::Op::Description
                        | crate::magit::configure::Op::RemoteUrl
                        | crate::magit::configure::Op::RemoteFetch
                        | crate::magit::configure::Op::RemotePushurl
                        | crate::magit::configure::Op::RemotePush
                )
            {
                if remote_cfg {
                    self.ed.magit_remote_scope = None;
                    self.ed.magit_remote_scope_ready = false;
                } else {
                    self.ed.magit_branch_scope = None;
                    self.ed.magit_branch_scope_ready = false;
                }
            }
            let at_point = self.ed.magit.as_ref().and_then(|v| match &op {
                crate::magit::configure::Op::Orphan => v.start_point_at(self.ed.cur.line),
                crate::magit::configure::Op::Unshelve => v.shelved_at(self.ed.cur.line),
                crate::magit::configure::Op::Shelve | crate::magit::configure::Op::Upstream => {
                    v.branch_at(self.ed.cur.line)
                }
                crate::magit::configure::Op::Unshallow => {
                    v.remote_headings.get(&self.ed.cur.line).cloned()
                }
                _ => None,
            });
            let op = match op {
                crate::magit::configure::Op::Orphan if crate::magit::branch::upstream_first() => {
                    crate::magit::configure::Op::OrphanStartFirst
                }
                op => op,
            };
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                // Direct `:Magit magit-remote.<remote>.*` without current remote: prompt scope if remotes exist.
                if remote_cfg
                    && !matches!(
                        op,
                        crate::magit::configure::Op::Unshallow
                            | crate::magit::configure::Op::UnshallowRefspec(_)
                    )
                    && scope.is_none()
                    && repo.current_remote()?.is_none()
                    && !repo.remotes()?.is_empty()
                {
                    let (prompts, defaults) =
                        repo.remote_prompts(&crate::magit::remote::Op::ConfigureScope)?;
                    return Ok(Outcome::Ask(
                        repo,
                        Question::Remote(crate::magit::remote::Op::ConfigureScope),
                        defaults,
                        prompts,
                    ));
                }
                let effective_scope = if matches!(op, crate::magit::configure::Op::Unshallow) {
                    scope.as_deref().or(at_point.as_deref())
                } else {
                    scope.as_deref()
                };
                let (prompts, defaults) =
                    repo.configure_prompts_with(&op, effective_scope, at_point.as_deref(), prefix)?;
                if prompts.is_empty() {
                    let next =
                        repo.configure_step_with(op, &[], &defaults, effective_scope, prefix)?;
                    return Ok(branch_outcome(repo, next, origin));
                }
                let ask_op = if prefix == 1
                    && matches!(
                        op,
                        crate::magit::configure::Op::BranchRebase
                            | crate::magit::configure::Op::BranchPushRemote
                            | crate::magit::configure::Op::PullRebase
                            | crate::magit::configure::Op::PushDefault
                            | crate::magit::configure::Op::AutoSetupMerge
                            | crate::magit::configure::Op::AutoSetupRebase
                            | crate::magit::configure::Op::RemoteTagopt
                            | crate::magit::configure::Op::RemoteFollowHead
                    ) {
                    crate::magit::configure::Op::ReadVar(Box::new(op), false)
                } else if prefix >= 2
                    && matches!(
                        op,
                        crate::magit::configure::Op::RemoteUrl
                            | crate::magit::configure::Op::RemoteFetch
                            | crate::magit::configure::Op::RemotePushurl
                            | crate::magit::configure::Op::RemotePush
                    )
                {
                    crate::magit::configure::Op::ReadVar(Box::new(op), true)
                } else {
                    op
                };
                Ok(Outcome::Ask(
                    repo,
                    Question::Configure(ask_op),
                    defaults,
                    prompts,
                ))
            });
            return;
        }
        if let Action::Answered(repo, Question::Ignore(op), answers, defaults) = action {
            let (origin, args) = (self.cur, crate::magit::menu_arguments(&self.ed, '>'));
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .ignore_step(op, &merged, &args)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Ignore(op) = action {
            let (origin, from) = (self.cur, self.magit_from());
            let args = crate::magit::menu_arguments(&self.ed, '>');
            // magit-current-file: the file at point, or the visited file.
            let file = self
                .ed
                .magit
                .as_ref()
                .and_then(|v| match v.action_at(self.ed.cur.line) {
                    Some(RowAction::File(p, _)) | Some(RowAction::Hunk(p, ..)) => {
                        Some(p.to_string_lossy().into_owned())
                    }
                    _ => None,
                });
            let visited = self.ed.path.clone();
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let file = file.or_else(|| {
                    visited
                        .and_then(|p| repo_relative(&repo, &p).ok())
                        .map(|p| p.to_string_lossy().into_owned())
                });
                let (prompts, defaults) = repo.ignore_prompts(&op, file);
                if prompts.is_empty() {
                    let next = repo.ignore_step(op, &[], &args)?;
                    return Ok(branch_outcome(repo, next, origin));
                }
                Ok(Outcome::Ask(repo, Question::Ignore(op), defaults, prompts))
            });
            return;
        }
        if let Action::Answered(repo, Question::Refs(op), answers, defaults) = action {
            let (origin, args) = (
                self.cur,
                crate::magit::effective_menu_arguments(&self.ed, 'y'),
            );
            let count = match self.ed.magit.as_ref().map(|v| &v.kind) {
                Some(Kind::Refs(_, _, count)) => *count,
                _ => crate::magit::refs::initial_count(),
            };
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .refs_focus(&op, merged.first().map(String::as_str))
                    .map(|focus| crate::magit::branch::Next::View(Kind::Refs(focus, args, count)))
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Refs(op) = action {
            use crate::magit::refs::Op as Y;
            let (origin, from) = (self.cur, self.magit_from());
            let args = crate::magit::effective_menu_arguments(&self.ed, 'y');
            let ref_default = self.ed.magit.as_ref().and_then(|v| {
                v.refnames
                    .get(&self.ed.cur.line)
                    .map(|r| {
                        r.strip_prefix("refs/heads/")
                            .or_else(|| r.strip_prefix("refs/remotes/"))
                            .or_else(|| r.strip_prefix("refs/tags/"))
                            .unwrap_or(r)
                            .to_owned()
                    })
                    .or_else(|| v.start_point_at(self.ed.cur.line))
            });
            if op == Y::Count {
                // magit-refs-set-show-commit-count: only in refs buffers.
                let next = match self.ed.magit.as_mut().map(|v| &mut v.kind) {
                    Some(Kind::Refs(_, _, count)) => {
                        *count = count.next();
                        Some(*count)
                    }
                    _ => None,
                };
                match next {
                    Some(count) => {
                        self.magit_action(Action::Refresh);
                        self.ed.set_msg(format!("Show commit counts for {count:?}"));
                    }
                    None => self.ed.set_err("Not in a refs buffer"),
                }
                return;
            }
            let count = match self.ed.magit.as_ref().map(|v| &v.kind) {
                Some(Kind::Refs(_, _, count)) => *count,
                _ => crate::magit::refs::initial_count(),
            };
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                if op == Y::Other {
                    let def = ref_default.unwrap_or_default();
                    let prompt = if def.is_empty() {
                        "Compare with: ".into()
                    } else {
                        format!("Compare with (default {def}): ")
                    };
                    return Ok(Outcome::Ask(
                        repo,
                        Question::Refs(op),
                        vec![def],
                        vec![prompt],
                    ));
                }
                let focus = repo.refs_focus(&op, None)?;
                Ok(branch_outcome(
                    repo,
                    crate::magit::branch::Next::View(Kind::Refs(focus, args, count)),
                    origin,
                ))
            });
            return;
        }
        if let Action::Answered(repo, Question::Bundle(op), answers, defaults) = action {
            let (origin, args) = (self.cur, crate::magit::menu_arguments(&self.ed, 'j'));
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .bundle_step(op, &merged, &args)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Bundle(op) = action {
            let from = self.magit_from();
            let at_point =
                self.ed
                    .magit
                    .as_ref()
                    .and_then(|v| match v.action_at(self.ed.cur.line) {
                        Some(RowAction::File(p, _)) => Some(p.to_string_lossy().into_owned()),
                        _ => None,
                    });
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let (prompts, defaults) = repo.bundle_prompts(&op, at_point);
                Ok(Outcome::Ask(repo, Question::Bundle(op), defaults, prompts))
            });
            return;
        }
        if let Action::Answered(base, Question::Clone(op), answers, defaults) = action {
            let (origin, args) = (self.cur, crate::magit::menu_arguments(&self.ed, 'k'));
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = base
                    .clone_step(op, &merged, &args)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(base, next, origin))
            });
            return;
        }
        if let Action::Clone(op) = action {
            // magit-clone reads relative to the current buffer's directory.
            let from = self.magit_from();
            let base = if from.is_dir() {
                from
            } else {
                from.parent().map(Path::to_path_buf).unwrap_or_default()
            };
            let base = std::path::absolute(&base).unwrap_or(base);
            let (prompts, defaults) = Repo::clone_prompts(&op);
            crate::magit::prompt(
                &mut self.ed,
                crate::magit::Prompt::Ask(
                    Repo { root: base },
                    Question::Clone(op),
                    defaults,
                    prompts,
                    vec![],
                ),
            );
            return;
        }
        if let Action::Answered(repo, Question::Patch(op), answers, defaults) = action {
            let (origin, args) = (
                self.cur,
                crate::magit::effective_menu_arguments(&self.ed, op.menu()),
            );
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .patch_step(op, &merged, &args)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Patch(op) = action {
            use crate::magit::patch::Op as W;
            let (origin, from) = (self.cur, self.magit_from());
            let view = self.ed.magit.as_ref();
            // magit-patch-save works on the diff buffer's range and arguments.
            // Revision and stash buffers are diff buffers upstream too.
            let op = match (op, view.map(|v| &v.kind)) {
                (W::Save, Some(Kind::Diff(target, args))) => {
                    W::SaveDiff(target.clone(), args.clone())
                }
                (W::Save, Some(Kind::Patch(id))) => {
                    W::SaveDiff(crate::magit::diff::Target::Commit(id.clone()), vec![])
                }
                (W::Save, Some(Kind::StashPatch(stash, _))) => W::SaveDiff(
                    crate::magit::diff::Target::Range(format!("{0}^1..{0}", stash.id)),
                    vec![],
                ),
                (op, _) => op,
            };
            // The am menu's idle "a" is magit-patch-apply's own menu.
            // ponytail: synchronous git-path check; local and fast.
            if op == W::AmApply && !Repo::discover(&from).is_ok_and(|r| r.am_in_progress()) {
                crate::magit::open_menu(&mut self.ed, 'a');
                return;
            }
            let commit = view.and_then(|v| match v.action_at(self.ed.cur.line) {
                Some(RowAction::Commit(id)) => Some(id),
                _ => None,
            });
            let file = view.and_then(|v| match v.action_at(self.ed.cur.line) {
                Some(RowAction::File(p, _)) | Some(RowAction::Hunk(p, ..)) => v
                    .repo
                    .root
                    .join(&p)
                    .is_file()
                    .then(|| p.to_string_lossy().into_owned()),
                _ => None,
            });
            let args = crate::magit::effective_menu_arguments(&self.ed, op.menu());
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let op = repo.patch_resolve(op)?;
                let (prompts, defaults) = repo.patch_prompts(&op, commit, file);
                if prompts.is_empty() {
                    let next = repo.patch_step(op, &[], &args)?;
                    return Ok(branch_outcome(repo, next, origin));
                }
                Ok(Outcome::Ask(repo, Question::Patch(op), defaults, prompts))
            });
            return;
        }
        if let Action::Answered(repo, Question::Subtree(op), answers, defaults) = action {
            let (origin, args) = (self.cur, crate::magit::menu_arguments(&self.ed, op.menu()));
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .subtree_step(op, &merged, &args)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Subtree(op) = action {
            let from = self.magit_from();
            let args = crate::magit::menu_arguments(&self.ed, op.menu());
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let (prompts, defaults) = repo.subtree_prompts(&op, &args);
                Ok(Outcome::Ask(repo, Question::Subtree(op), defaults, prompts))
            });
            return;
        }
        if let Action::Submodule(op) = action {
            let (origin, from) = (self.cur, self.magit_from());
            let args = crate::magit::menu_arguments(&self.ed, 'o');
            let at_point =
                self.ed
                    .magit
                    .as_ref()
                    .and_then(|v| match v.action_at(self.ed.cur.line) {
                        Some(RowAction::Module(m)) => Some(m),
                        Some(RowAction::File(p, _)) => Some(p.to_string_lossy().into_owned()),
                        _ => None,
                    });
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let at_point =
                    at_point.filter(|m| repo.module_paths().is_ok_and(|v| v.contains(m)));
                let (prompts, defaults) = repo.submodule_prompts(&op, at_point);
                if prompts.is_empty() {
                    let next = repo.submodule_step(op, &[], &args)?;
                    return Ok(branch_outcome(repo, next, origin));
                }
                Ok(Outcome::Ask(
                    repo,
                    Question::Submodule(op),
                    defaults,
                    prompts,
                ))
            });
            return;
        }
        if let Action::LogOp(op) = action {
            let (origin, from) = (self.cur, self.magit_from());
            let menu = if matches!(
                op,
                crate::magit::log::Op::ShortlogSince | crate::magit::log::Op::ShortlogRange
            ) {
                'S'
            } else {
                'l'
            };
            let args = crate::magit::effective_menu_arguments(&self.ed, menu);
            let at_point =
                self.ed
                    .magit
                    .as_ref()
                    .and_then(|v| match v.action_at(self.ed.cur.line) {
                        Some(RowAction::Commit(id)) => Some(id),
                        _ => None,
                    });
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let (prompts, defaults) = repo.log_prompts(&op, at_point);
                if prompts.is_empty() {
                    let next = repo.log_step(op, &[], &args)?;
                    return Ok(branch_outcome(repo, next, origin));
                }
                Ok(Outcome::Ask(repo, Question::Log(op), defaults, prompts))
            });
            return;
        }
        if let Action::Answered(repo, Question::Bisect(op), answers, defaults) = action {
            let (origin, args) = (self.cur, crate::magit::menu_arguments(&self.ed, 'G'));
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .bisect_step(op, &merged, &args)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Bisect(op) = action {
            use crate::magit::bisect::Op as G;
            let (origin, from) = (self.cur, self.magit_from());
            let args = crate::magit::menu_arguments(&self.ed, 'G');
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let op = match (repo.bisecting(), op) {
                    (true, G::Start) => G::Bad,
                    (false, G::Good | G::Mark | G::Skip | G::Reset) => {
                        return Err("Not bisecting".into());
                    }
                    (_, op) => op,
                };
                let (prompts, defaults) = repo.bisect_prompts(&op);
                if prompts.is_empty() {
                    let next = repo
                        .bisect_step(op, &[], &args)
                        .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                    return Ok(branch_outcome(repo, next, origin));
                }
                Ok(Outcome::Ask(repo, Question::Bisect(op), defaults, prompts))
            });
            return;
        }
        if let Action::Answered(repo, Question::Notes(op, args, nprefix), answers, defaults) =
            action
        {
            let origin = self.cur;
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .notes_step_with(op, &merged, &args, nprefix)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Notes(op) = action {
            use crate::magit::notes::Op as N;
            let (origin, from) = (self.cur, self.magit_from());
            let args = crate::magit::effective_menu_arguments(&self.ed, 'N');
            let is_merge_commit_c = op == N::NotesRefOrCommit
                && self.ed.magit_net_desc.get(&('N', "c")).map(String::as_str)
                    == Some("Commit merge");
            if is_merge_commit_c
                || matches!(
                    op,
                    N::Edit | N::Remove | N::Merge | N::Prune | N::MergeCommit | N::MergeAbort
                )
            {
                crate::magit::reset_menu_oneshot(&mut self.ed, 'N');
            }
            let at_point = self.ed.magit.as_ref().and_then(|v| {
                let line = self.ed.cur.line;
                match v.action_at(line) {
                    Some(RowAction::Stash(s)) => Some(s.id),
                    _ => match &v.kind {
                        Kind::StashPatch(s, _) => Some(s.id.clone()),
                        _ => v.start_point_at(line),
                    },
                }
            });
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let op = match (repo.notes_merging(), op) {
                    (true, N::NotesRefOrCommit) => {
                        crate::magit::coverage::record(
                            "action",
                            &format!("{:?}", Action::Notes(N::MergeCommit)),
                        );
                        N::MergeCommit
                    }
                    (false, N::NotesRefOrCommit) => {
                        crate::magit::coverage::record(
                            "action",
                            &format!("{:?}", Action::Notes(N::NotesRef(false))),
                        );
                        N::NotesRef(false)
                    }
                    (
                        true,
                        op @ (N::MergeAbort | N::MergeCommit | N::NotesRef(_) | N::DisplayRef(_)),
                    ) => op,
                    (true, _) => {
                        return Err("A notes merge is in progress: c commit, a abort".into());
                    }
                    (false, N::MergeAbort | N::MergeCommit) => {
                        return Err("No notes merge in progress".into());
                    }
                    (false, op) => op,
                };
                let (prompts, defaults) = repo.notes_prompts_with(op, at_point, prefix)?;
                if prompts.is_empty() {
                    let next = repo
                        .notes_step_with(op, &[], &args, prefix)
                        .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                    return Ok(branch_outcome(repo, next, origin));
                }
                Ok(Outcome::Ask(
                    repo,
                    Question::Notes(op, args, prefix),
                    defaults,
                    prompts,
                ))
            });
            return;
        }
        if let Action::Answered(repo, Question::Worktree(op), answers, defaults) = action {
            let origin = self.cur;
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .worktree_step(op, &merged)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Worktree(op) = action {
            let from = self.magit_from();
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let (prompts, defaults) = repo.worktree_prompts(&op, None);
                Ok(Outcome::Ask(
                    repo,
                    Question::Worktree(op),
                    defaults,
                    prompts,
                ))
            });
            return;
        }
        if let Action::Answered(repo, Question::Reflog, answers, defaults) = action {
            let origin = self.cur;
            let merged = merge_answers(&answers, &defaults);
            let target = merged.first().cloned().unwrap_or_default();
            self.start_magit(move || reflog_view(repo, target, origin));
            return;
        }
        if let Action::Reflog(target) = action {
            let (origin, from) = (self.cur, self.magit_from());
            let at_point = self
                .ed
                .magit
                .as_ref()
                .and_then(|v| v.start_point_at(self.ed.cur.line));
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                match target {
                    None => {
                        let def = at_point
                            .or_else(|| repo.current_branch().ok())
                            .unwrap_or_else(|| "HEAD".into());
                        Ok(Outcome::Ask(
                            repo,
                            Question::Reflog,
                            vec![def.clone()],
                            vec![format!("Show reflog for (default {def}): ")],
                        ))
                    }
                    // magit-reflog-current: the branch, or HEAD when detached.
                    Some(r) if r.is_empty() => {
                        let r = repo.current_branch().unwrap_or_else(|_| "HEAD".into());
                        reflog_view(repo, r, origin)
                    }
                    Some(r) => reflog_view(repo, r, origin),
                }
            });
            return;
        }
        if let Action::Answered(
            repo,
            Question::Stash(crate::magit::stash::Op::MergeConfirm(operation, args)),
            answers,
            _,
        ) = action
        {
            if matches!(answers.first().map(|a| a.trim()), Some("y" | "yes")) {
                crate::magit::prompt(
                    &mut self.ed,
                    crate::magit::Prompt::Workflow(repo, operation, args),
                );
            } else {
                self.ed.set_err("Abort");
            }
            return;
        }
        if let Action::Answered(repo, Question::Stash(op), answers, defaults) = action {
            let origin = self.cur;
            let current = self
                .ed
                .magit
                .as_deref()
                .filter(|v| v.repo == repo)
                .map(|v| (v.clone(), v.action_at(self.ed.cur.line), self.ed.cur.line));
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .stash_step(op, &merged)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                if let (
                    crate::magit::branch::Next::Done(result),
                    Some((mut view, selected, fallback)),
                ) = (&next, current)
                    && refresh_view(&mut view).is_ok()
                {
                    return Ok(match result {
                        Ok(message) => {
                            Outcome::NoticeView(Box::new(view), message.clone(), selected, fallback)
                        }
                        Err(error) => {
                            Outcome::ErrorView(Box::new(view), error.clone(), selected, fallback)
                        }
                    });
                }
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::StashOp(op) = action {
            let from = self.magit_from();
            let at_point =
                self.ed
                    .magit
                    .as_ref()
                    .and_then(|v| match v.action_at(self.ed.cur.line) {
                        Some(RowAction::Stash(stash)) => Some(stash),
                        _ => match &v.kind {
                            Kind::StashPatch(stash, _) => Some(stash.clone()),
                            _ => None,
                        },
                    });
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let (prompts, defaults) = repo.stash_prompts(&op, at_point);
                Ok(Outcome::Ask(repo, Question::Stash(op), defaults, prompts))
            });
            return;
        }
        if let Action::Answered(
            repo,
            Question::Commit(
                op @ (crate::magit::commit::Op::DraftAll { .. }
                | crate::magit::commit::Op::DraftMergeUnstaged { .. }
                | crate::magit::commit::Op::ExtendStageAll
                | crate::magit::commit::Op::ExtendPublished
                | crate::magit::commit::Op::AmendPublished
                | crate::magit::commit::Op::RewordPublished),
            ),
            answers,
            defaults,
        ) = action
        {
            use crate::magit::commit::Op as C;
            if matches!(op, C::DraftAll { .. } | C::ExtendStageAll) {
                self.close_commit_diff_win();
            }
            if !matches!(answers.first().map(|a| a.trim()), Some("y" | "yes")) {
                self.pending_add_log = None;
                return self
                    .ed
                    .set_msg(if matches!(op, C::DraftAll { .. } | C::ExtendStageAll) {
                        "Nothing staged"
                    } else {
                        "Abort"
                    });
            }
            let commit_args = crate::magit::commit_arguments(&self.ed);
            match op {
                C::DraftAll { reuse, reedit } => {
                    let mut rest = commit_args;
                    if !rest.iter().any(|a| a == "--all") {
                        rest.push("--all".into());
                    }
                    self.start_magit(move || finish_commit_create(repo, rest, reuse, reedit));
                }
                C::DraftMergeUnstaged {
                    extend: false,
                    reuse,
                    reedit,
                } => {
                    let mut rest = commit_args;
                    rest.retain(|a| a != "--");
                    self.start_magit(move || finish_commit_create(repo, rest, reuse, reedit));
                }
                C::DraftMergeUnstaged { extend: true, .. } | C::ExtendStageAll => {
                    let add_all = matches!(op, C::ExtendStageAll);
                    self.start_magit(move || {
                        if let Some(q) = repo.amend_published_confirm("HEAD") {
                            return Ok(Outcome::Ask(
                                repo,
                                Question::Commit(C::ExtendPublished),
                                if add_all || commit_args.iter().any(|a| a == "--all") {
                                    vec!["--all".into()]
                                } else {
                                    vec![]
                                },
                                vec![q],
                            ));
                        }
                        let mut inv =
                            repo.operation(crate::magit::workflows::Operation::Amend, "")?;
                        if add_all && !commit_args.iter().any(|a| a == "--all") {
                            inv.args.push("--all".into());
                        }
                        inv.args.extend(commit_args.into_iter().map(OsString::from));
                        if !crate::magit::options::flag("magit-commit-extend-override-date", true) {
                            inv.env.extend(keep_committer_date(&repo));
                        }
                        Ok(Outcome::Git(inv))
                    });
                }
                C::ExtendPublished => {
                    let add_all = defaults.first().is_some_and(|a| a == "--all");
                    self.start_magit(move || {
                        let mut inv =
                            repo.operation(crate::magit::workflows::Operation::Amend, "")?;
                        if add_all && !commit_args.iter().any(|a| a == "--all") {
                            inv.args.push("--all".into());
                        }
                        inv.args.extend(commit_args.into_iter().map(OsString::from));
                        if !crate::magit::options::flag("magit-commit-extend-override-date", true) {
                            inv.env.extend(keep_committer_date(&repo));
                        }
                        Ok(Outcome::Git(inv))
                    });
                }
                C::AmendPublished | C::RewordPublished => {
                    let is_amend = matches!(op, C::AmendPublished);
                    self.start_magit(move || {
                        let head = String::from_utf8_lossy(&repo.read(&[
                            "rev-parse",
                            "--verify",
                            "HEAD",
                        ])?)
                        .trim()
                        .to_owned();
                        let message = repo.read(&["log", "-1", "--format=%B", &head])?;
                        let mode = if is_amend {
                            crate::magit::CommitMode::Amend(head)
                        } else {
                            crate::magit::CommitMode::Reword(head)
                        };
                        Ok(Outcome::Draft(repo, mode, message, commit_args))
                    });
                }
                _ => {}
            }
            return;
        }
        if let Action::Answered(repo, Question::Commit(op), answers, defaults) = action {
            if let crate::magit::commit::Op::NotAncestor(ref inner, _, _) = op
                && answers.first().map(|a| a.trim()) == Some("s")
            {
                // `[s]elect other`: reopen magit-log-select for the original commit edit op!
                let inner_op = (**inner).clone();
                let origin = self.cur;
                let msg = format!(
                    "Type . or C-c C-c on a commit to {} it, or q to abort",
                    op_verb(&inner_op)
                );
                self.start_magit(move || {
                    log_select(
                        repo,
                        Question::Commit(inner_op),
                        vec![],
                        vec![String::new()],
                        msg,
                        None,
                        origin,
                    )
                });
                return;
            }
            let args = match op.arg_menu() {
                Some(menu) => crate::magit::menu_arguments(&self.ed, menu),
                None => crate::magit::commit_arguments(&self.ed),
            };
            let origin = self.cur;
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .commit_step(op, &merged, &args)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::CommitEdit(op) = action {
            let from = self.magit_from();
            let commit_args = crate::magit::commit_arguments(&self.ed);
            let at_point =
                self.ed
                    .magit
                    .as_ref()
                    .and_then(|v| match v.action_at(self.ed.cur.line) {
                        Some(RowAction::Commit(id)) => Some(id),
                        _ => match &v.kind {
                            Kind::Patch(id) | Kind::Diff(Target::Commit(id), _) => Some(id.clone()),
                            _ => None,
                        },
                    });
            let origin = self.cur;
            self.start_magit(move || {
                use crate::magit::commit::{CommitReady, Op as C};
                let repo = Repo::discover(&from)?;
                let (prompts, defaults) = repo.commit_prompts(&op, at_point.clone());
                let pick =
                    |verb: &str| format!("Type . or C-c C-c on a commit to {verb}, or q to abort");
                match &op {
                    // magit-commit-squash-internal: check commit_ready BEFORE opening log-select,
                    // then use commit at point unless magit-commit-squash-confirm (or instant).
                    C::Fixup
                    | C::Squash
                    | C::Alter
                    | C::Augment
                    | C::Revise
                    | C::InstantFixup
                    | C::InstantSquash => {
                        let nopatch = matches!(op, C::Revise);
                        let edit = matches!(op, C::Alter | C::Augment | C::Revise);
                        if !nopatch {
                            match repo.commit_ready(&commit_args, !edit)? {
                                CommitReady::Ready => {}
                                CommitReady::RebaseContinue => {
                                    return Ok(Outcome::Ask(
                                        repo,
                                        Question::Commit(C::RebaseContinue),
                                        vec![String::new()],
                                        vec!["Nothing staged.  Continue in-progress rebase? (y or n) ".into()],
                                    ));
                                }
                                CommitReady::NeedStageAll
                                    if matches!(
                                        crate::magit::commit::ask_to_stage(),
                                        crate::magit::commit::AskToStage::Never
                                    ) =>
                                {
                                    return Err("Nothing staged".into());
                                }
                                CommitReady::NeedStageAll | CommitReady::MergeUnstaged => {}
                            }
                        }
                        let instant = matches!(op, C::InstantFixup | C::InstantSquash);
                        let confirm = instant
                            || crate::magit::options::flag("magit-commit-squash-confirm", true);
                        match at_point {
                            Some(id) if !confirm => Ok(Outcome::Answer(
                                repo,
                                Question::Commit(op),
                                vec![id.clone()],
                                vec![id],
                            )),
                            initial => {
                                let msg = pick(&format!("{} it", op_verb(&op)));
                                log_select(
                                    repo,
                                    Question::Commit(op),
                                    vec![],
                                    defaults,
                                    msg,
                                    initial,
                                    origin,
                                )
                            }
                        }
                    }
                    // Absorb into commits since the one picked, starting at the
                    // upstream's merge base (pre-checking tool/changes before log-select!).
                    C::Autofixup | C::Absorb | C::AbsorbModules => {
                        if matches!(op, C::Absorb | C::Autofixup) {
                            let tool = if matches!(op, C::Absorb) {
                                "git-absorb"
                            } else {
                                "git-autofixup"
                            };
                            if !crate::magit::commit::git_exec_exists(&repo, tool) {
                                return Err(format!("This command requires `{tool}`"));
                            }
                            let staged = repo.read(&["diff", "--cached", "--quiet"]).is_err();
                            let unstaged = repo.read(&["diff", "--quiet"]).is_err();
                            if !staged && !unstaged {
                                return Err(
                                    "There are no changes that could be absorbed".into(),
                                );
                            }
                        } else if matches!(op, C::AbsorbModules) {
                            let modules = repo.module_paths()?;
                            let has_mod = modules.iter().any(|m| {
                                repo.read(&[
                                    "diff",
                                    "--quiet",
                                    "--ignore-submodules=dirty",
                                    "HEAD",
                                    "--",
                                    m,
                                ])
                                .is_err()
                            });
                            if !has_mod {
                                return Err(
                                    "There are no modified modules that could be absorbed".into(),
                                );
                            }
                        }
                        let initial = defaults
                            .first()
                            .filter(|d| !d.is_empty())
                            .and_then(|d| {
                                repo.read(&["merge-base", "--end-of-options", d, "HEAD"])
                                    .ok()
                            })
                            .map(|o| String::from_utf8_lossy(&o).trim().to_owned());
                        let msg = pick("absorb into commits since it");
                        log_select(
                            repo,
                            Question::Commit(op),
                            vec![],
                            defaults,
                            msg,
                            initial,
                            origin,
                        )
                    }
                    C::ReshelveSince => {
                        let msg = pick("reshelve it and the commits above it");
                        log_select(
                            repo,
                            Question::Commit(op),
                            vec![],
                            vec![String::new()],
                            msg,
                            None,
                            origin,
                        )
                    }
                    _ => Ok(Outcome::Ask(repo, Question::Commit(op), defaults, prompts)),
                }
            });
            return;
        }
        if let Action::Answered(repo, Question::Rebase(op), answers, defaults) = action {
            use crate::magit::rebase::Op as R;
            let origin = self.cur;
            let args = crate::magit::effective_menu_arguments(&self.ed, 'r');
            // MergesInRange `[s]elect other`: reopen log-select for the original rebase op!
            if let R::MergesInRange(ref inner, _) = op
                && answers.first().map(|a| a.trim()) == Some("s")
            {
                let inner_op = (**inner).clone();
                let verb = match inner_op {
                    R::Interactive => "rebase it and all commits above it",
                    R::EditCommit => "edit it",
                    R::RewordCommit => "reword its message",
                    _ => "remove it",
                };
                let msg = format!("Type . or C-c C-c on a commit to {verb}, or q to abort");
                self.start_magit(move || {
                    log_select(
                        repo,
                        Question::Rebase(inner_op),
                        vec![],
                        vec![String::new()],
                        msg,
                        None,
                        origin,
                    )
                });
                return;
            }
            // After answering `onto` in `magit-rebase-subset`, open `log-select` for the start commit!
            if matches!(op, R::Subset | R::StrictSubset) {
                let merged = merge_answers(&answers, &defaults);
                let onto = merged.first().cloned().unwrap_or_default();
                self.start_magit(move || {
                    let onto = onto.trim().to_owned();
                    if onto.is_empty()
                        || onto.starts_with('-')
                        || onto.chars().any(char::is_control)
                    {
                        return Err(format!("invalid revision {onto:?}"));
                    }
                    repo.read(&[
                        "rev-parse",
                        "--verify",
                        "-q",
                        "--end-of-options",
                        &format!("{onto}^{{commit}}"),
                    ])
                    .map_err(|_| format!("unknown revision {onto:?}"))?;
                    let msg =
                        "Type . or C-c C-c on the first commit to rebase, or q to abort".to_owned();
                    log_select(
                        repo,
                        Question::Rebase(R::SubsetStart(onto)),
                        vec![],
                        vec![String::new()],
                        msg,
                        None,
                        origin,
                    )
                });
                return;
            }
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .rebase_step(op, &merged, &args)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Rebase(op) = action {
            use crate::magit::rebase::Op as R;
            let (origin, from) = (self.cur, self.magit_from());
            let args = crate::magit::effective_menu_arguments(&self.ed, 'r');
            let at_point =
                self.ed
                    .magit
                    .as_ref()
                    .and_then(|v| match v.action_at(self.ed.cur.line) {
                        Some(RowAction::Commit(id)) => Some(id),
                        _ => match &v.kind {
                            Kind::Patch(id) | Kind::Diff(Target::Commit(id), _) => Some(id.clone()),
                            _ => None,
                        },
                    });
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                // Upstream's in-progress group: r continue, s skip, e edit todo, a abort.
                // Strict* variants from direct `:Magit` never silently remap!
                let op = match (repo.rebase_in_progress(), op) {
                    (true, op @ (R::Continue | R::Skip | R::EditTodo | R::Abort)) => op,
                    (true, R::Subset) => R::Skip,
                    (true, R::Elsewhere) => R::EditTodo,
                    (true, _) => {
                        return Err(
                            "A rebase is in progress: r continue, s skip, e edit, a abort".into(),
                        );
                    }
                    (false, R::Continue | R::Skip | R::EditTodo | R::Abort) => {
                        return Err("No rebase in progress".into());
                    }
                    (false, op) => op,
                };
                // magit-rebase-autosquash: when no upstream is configured, open log-select!
                if op == R::Autosquash && repo.read(&["merge-base", "@{upstream}", "HEAD"]).is_err()
                {
                    let msg =
                        "Type . or C-c C-c on the base commit to autosquash into, or q to abort"
                            .to_owned();
                    return log_select(
                        repo,
                        Question::Rebase(R::AutosquashBase),
                        vec![],
                        vec![String::new()],
                        msg,
                        at_point,
                        origin,
                    );
                }
                // magit-rebase-interactive-1: RemoveCommit always confirms via log-select;
                // others use commit at point else log-select.
                if matches!(
                    op,
                    R::Interactive | R::EditCommit | R::RewordCommit | R::RemoveCommit
                ) {
                    let always_confirm = op == R::RemoveCommit;
                    return match at_point {
                        Some(id) if !always_confirm => Ok(Outcome::Answer(
                            repo,
                            Question::Rebase(op),
                            vec![id.clone()],
                            vec![id],
                        )),
                        initial => {
                            let verb = match op {
                                R::Interactive => "rebase it and all commits above it",
                                R::EditCommit => "edit it",
                                R::RewordCommit => "reword its message",
                                _ => "remove it",
                            };
                            let msg =
                                format!("Type . or C-c C-c on a commit to {verb}, or q to abort");
                            log_select(
                                repo,
                                Question::Rebase(op),
                                vec![],
                                vec![String::new()],
                                msg,
                                initial,
                                origin,
                            )
                        }
                    };
                }
                let (prompts, defaults) = repo.rebase_prompts(&op, at_point)?;
                if prompts.is_empty() {
                    let next = repo
                        .rebase_step(op, &[], &args)
                        .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                    return Ok(branch_outcome(repo, next, origin));
                }
                Ok(Outcome::Ask(repo, Question::Rebase(op), defaults, prompts))
            });
            return;
        }
        // git-rebase-confirm-cancel: an edited todo list asks first.
        if action == Action::RebaseCancel
            && self.ed.rebase_todo.is_some()
            && self.ed.buf.modified
            && crate::magit::options::flag("git-rebase-confirm-cancel", true)
            && crate::magit::options::confirm("abort-rebase")
        {
            return crate::magit::prompt(&mut self.ed, crate::magit::Prompt::TodoCancel);
        }
        let action = if action == Action::RebaseCancelConfirmed {
            Action::RebaseCancel
        } else {
            action
        };
        if action == Action::RebaseFinish || action == Action::RebaseCancel {
            let Some(plan) = self.ed.rebase_todo.take() else {
                return self.ed.set_err("Not a rebase todo buffer");
            };
            if plan.external {
                if action == Action::RebaseCancel {
                    let other_dirty =
                        (0..self.bufs.len()).any(|i| i != self.cur && self.ed_at(i).buf.modified);
                    if !other_dirty {
                        self.exit_code = 1;
                        self.quit = true;
                    } else {
                        self.ed.buf.modified = false;
                        self.buffer(BufCmd::Delete, "", true);
                    }
                    return self.ed.set_msg("Rebase cancelled");
                }
                self.perform(crate::ex::ExEffect::Write {
                    path: None,
                    force: false,
                    range: None,
                    then_quit: true,
                });
                if !self.quit {
                    self.ed.rebase_todo = Some(plan);
                }
                return;
            }
            if action == Action::RebaseCancel {
                let _ = std::fs::remove_file(&plan.todo);
                self.buffer(BufCmd::Delete, "", true);
                return self.ed.set_msg("Rebase cancelled");
            }
            // with-editor-finish: save the list, then let Git run it.
            if let Err(e) = std::fs::write(&plan.todo, self.ed.buf.to_bytes()) {
                self.ed.rebase_todo = Some(plan);
                return self.ed.set_err(e.to_string());
            }
            self.ed.buf.modified = false;
            match plan.replay() {
                Ok(inv) => {
                    self.buffer(BufCmd::Delete, "", true);
                    self.pending_git = Some(inv);
                }
                Err(e) => {
                    self.ed.rebase_todo = Some(plan);
                    self.ed.set_err(e);
                }
            }
            return;
        }
        if let Action::Answered(repo, Question::Sequence(op), answers, defaults) = action {
            let menu = sequence_menu(&op);
            let (origin, args) = (
                self.cur,
                crate::magit::effective_menu_arguments(&self.ed, menu),
            );
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .sequence_step(op, &merged, &args)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Sequence(op) = action {
            use crate::magit::sequence::Op as S;
            let origin = self.cur;
            let from = self.magit_from();
            let is_revert = matches!(op, S::Revert | S::StrictRevert | S::RevertNoCommit);
            let mut visual_ids = self.ed.magit_visual_commits.take().or_else(|| {
                self.ed.visual_lines().and_then(|(lo, hi)| {
                    let v = self.ed.magit.as_ref()?;
                    let ids: Vec<String> = (lo..=hi)
                        .filter_map(|l| match v.action_at(l) {
                            Some(RowAction::Commit(id)) => Some(id),
                            _ => None,
                        })
                        .collect();
                    (!ids.is_empty()).then_some(ids)
                })
            });
            if let Some(ref mut ids) = visual_ids {
                self.ed.mode = Mode::Normal;
                // Log buffers list newest first: cherry-pick wants oldest first,
                // revert wants newest first (upstream magit-sequence.el:178, 397).
                if !is_revert {
                    ids.reverse();
                }
            }
            let visual_commits = visual_ids.map(|ids| ids.join(" "));
            let direct_visual = visual_commits.clone();
            let seq_args =
                crate::magit::effective_menu_arguments(&self.ed, if is_revert { 'v' } else { 'x' });
            let at_point = visual_commits.or_else(|| {
                self.ed
                    .magit
                    .as_ref()
                    .and_then(|v| match v.action_at(self.ed.cur.line) {
                        Some(RowAction::Commit(id)) => Some(id),
                        _ => match &v.kind {
                            Kind::Patch(id) | Kind::Diff(Target::Commit(id), _) => Some(id.clone()),
                            _ => None,
                        },
                    })
            });
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                // Upstream's in-progress group shares keys with the suffixes.
                // Strict* variants from direct `:Magit` NEVER silently remap!
                let op = match (repo.sequencer(), op) {
                    (Some(_), S::Pick | S::Revert | S::Continue) => S::Continue,
                    (Some(_), S::Spinoff | S::Skip) => S::Skip,
                    (Some(_), S::Apply | S::Abort) => S::Abort,
                    (Some(kind), _) => {
                        return Err(format!(
                            "A {kind} is in progress: continue, skip or abort it first"
                        ));
                    }
                    (None, S::Continue | S::Skip | S::Abort) => {
                        return Err("No cherry-pick or revert in progress".into());
                    }
                    (None, op) => op,
                };
                if matches!(op, S::Continue | S::Skip) {
                    let next = repo
                        .sequence_step(op, &[], &[])
                        .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                    return Ok(branch_outcome(repo, next, origin));
                }
                // Upstream acts directly on a Visual commit selection without re-prompting.
                if let Some(ref commits) = direct_visual
                    && matches!(
                        op,
                        S::Pick
                            | S::StrictPick
                            | S::Apply
                            | S::StrictApply
                            | S::Revert
                            | S::StrictRevert
                            | S::RevertNoCommit
                    )
                {
                    let next = repo
                        .sequence_step(op, std::slice::from_ref(commits), &seq_args)
                        .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                    return Ok(branch_outcome(repo, next, origin));
                }
                let (prompts, defaults) = repo.sequence_prompts(&op, at_point)?;
                Ok(Outcome::Ask(
                    repo,
                    Question::Sequence(op),
                    defaults,
                    prompts,
                ))
            });
            return;
        }
        if let Action::Answered(repo, Question::Remote(op), answers, defaults) = action {
            let (origin, args) = (self.cur, self.pending_remote_args.clone());
            self.start_magit(move || {
                let merged = merge_answers(&answers, &defaults);
                let next = repo
                    .remote_step(op, &merged, &args)
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Action::Remote(op) = action {
            let from = self.magit_from();
            self.pending_remote_args = crate::magit::effective_menu_arguments(&self.ed, 'O');
            crate::magit::reset_menu_oneshot(&mut self.ed, 'O');
            let op = match op {
                crate::magit::remote::Op::Rename => crate::magit::remote::Op::RenameAsk,
                op => op,
            };
            let at_point = self
                .ed
                .magit
                .as_ref()
                .and_then(|v| v.remote_headings.get(&self.ed.cur.line).cloned());
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let (prompts, defaults) = repo.remote_prompts_with(&op, at_point)?;
                Ok(Outcome::Ask(repo, Question::Remote(op), defaults, prompts))
            });
            return;
        }
        if let Action::Reset(op) = action {
            let from = self.magit_from();
            // magit-read-branch-or-commit defaults to the commit at point.
            let at_point =
                self.ed
                    .magit
                    .as_ref()
                    .and_then(|v| match v.action_at(self.ed.cur.line) {
                        Some(RowAction::Commit(id)) => Some(id),
                        _ => match &v.kind {
                            Kind::Patch(id) | Kind::Diff(Target::Commit(id), _) => Some(id.clone()),
                            _ => None,
                        },
                    });
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let (prompts, defaults) = repo.reset_prompt(op, at_point);
                Ok(Outcome::Ask(repo, Question::Reset(op), defaults, prompts))
            });
            return;
        }
        if let Action::Merge(op) = action {
            use crate::magit::merge::Op as M;
            let from = self.magit_from();
            // Upstream's in-progress `m` routes through `Action::Commit` so `commit_ready()`
            // blocks unresolved conflicts and warns on unstaged changes!
            if op == M::Plain && Repo::discover(&from).is_ok_and(|r| r.merge_in_progress()) {
                return self.magit_action(Action::Commit);
            }
            let at_point = self.ed.magit.as_ref().and_then(|v| {
                v.start_point_at(self.ed.cur.line)
                    .or_else(|| match v.action_at(self.ed.cur.line) {
                        Some(RowAction::Commit(id)) => Some(id),
                        _ => None,
                    })
            });
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                // Upstream's in-progress group: m commits the merge, a aborts it.
                // Strict* variants from direct `:Magit` NEVER silently remap!
                let op = match (repo.merge_in_progress(), op) {
                    (true, M::Absorb | M::Abort) => M::Abort,
                    (true, _) => {
                        return Err("A merge is in progress: m commits it, a aborts it".into());
                    }
                    (false, M::Abort) => return Err("No merge in progress".into()),
                    (false, op) => op,
                };
                let (prompts, defaults) = repo.merge_prompts(&op, at_point)?;
                Ok(Outcome::Ask(repo, Question::Merge(op), defaults, prompts))
            });
            return;
        }
        if let Action::Tag(op) = action {
            let (origin, from) = (self.cur, self.magit_from());
            let visual_tags = self.ed.magit_visual_tags.take();
            let op = match op {
                crate::magit::tag::Op::Delete => match visual_tags {
                    Some(tags) => crate::magit::tag::Op::DeleteMany(tags),
                    None => crate::magit::tag::Op::Delete,
                },
                op => op,
            };
            let mut args = crate::magit::effective_menu_arguments(&self.ed, 't');
            crate::magit::reset_menu_oneshot(&mut self.ed, 't');
            if op == crate::magit::tag::Op::Create
                && prefix > 0
                && !args.iter().any(|a| a == "--annotate")
            {
                args.push("--annotate".into());
            }
            let line = self.ed.cur.line;
            let (at_point, commit_for_tag) = self
                .ed
                .magit
                .as_ref()
                .map(|v| match &op {
                    crate::magit::tag::Op::Create => (v.start_point_at(line), None),
                    crate::magit::tag::Op::Delete => {
                        let direct = v
                            .refnames
                            .get(&line)
                            .and_then(|r| r.strip_prefix("refs/tags/").map(str::to_owned))
                            .or_else(|| {
                                v.log_refs.get(&line).and_then(|refs| {
                                    refs.iter()
                                        .find_map(|r| r.strip_prefix("tag: ").map(str::to_owned))
                                })
                            });
                        let commit = direct
                            .is_none()
                            .then(|| match v.action_at(line) {
                                Some(RowAction::Commit(id)) => Some(id),
                                _ => match &v.kind {
                                    Kind::Patch(id) | Kind::Diff(Target::Commit(id), _) => {
                                        Some(id.clone())
                                    }
                                    _ => None,
                                },
                            })
                            .flatten();
                        (direct, commit)
                    }
                    crate::magit::tag::Op::Prune => {
                        let rem = v.remote_headings.get(&line).cloned().or_else(|| {
                            v.branch_at(line)
                                .and_then(|b| v.repo.remote_split(&b).map(|(r, _)| r))
                        });
                        (rem, None)
                    }
                    _ => (None, None),
                })
                .unwrap_or((None, None));
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                let at_point = at_point.or_else(|| {
                    commit_for_tag.and_then(|c| {
                        repo.read(&["describe", "--exact-match", "--tags", "--", &c])
                            .ok()
                            .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                            .filter(|s| !s.is_empty())
                    })
                });
                let (prompts, defaults) = repo.tag_prompts(&op, &args, at_point)?;
                if prompts.is_empty() {
                    let next = repo.tag_step(op, &defaults, &args)?;
                    return Ok(branch_outcome(repo, next, origin));
                }
                Ok(Outcome::Ask(
                    repo,
                    Question::Tag(op, args),
                    defaults,
                    prompts,
                ))
            });
            return;
        }
        if let Action::Branch(op) = action {
            let (origin, from) = (self.cur, self.magit_from());
            let args = crate::magit::effective_menu_arguments(&self.ed, 'b');
            let visual_commits = self.ed.magit_visual_commits.take();
            let visual_branches = self.ed.magit_visual_branches.take();
            let op = match op {
                crate::magit::branch::Op::Reset if prefix > 0 => {
                    crate::magit::branch::Op::ResetSetUpstream
                }
                crate::magit::branch::Op::Rename => {
                    crate::magit::branch::Op::RenameAsk { force: prefix > 0 }
                }
                crate::magit::branch::Op::Delete => {
                    if let Some(branches) = visual_branches {
                        crate::magit::branch::Op::DeleteMany(branches, prefix > 0)
                    } else if prefix > 0 {
                        crate::magit::branch::Op::DeleteForce
                    } else {
                        crate::magit::branch::Op::Delete
                    }
                }
                crate::magit::branch::Op::Spinoff => {
                    if let Some(oldest) = visual_commits.as_ref().and_then(|v| v.last()).cloned() {
                        crate::magit::branch::Op::SpinoffFrom(oldest)
                    } else {
                        crate::magit::branch::Op::Spinoff
                    }
                }
                crate::magit::branch::Op::Spinout => {
                    if let Some(oldest) = visual_commits.as_ref().and_then(|v| v.last()).cloned() {
                        crate::magit::branch::Op::SpinoutFrom(oldest)
                    } else {
                        crate::magit::branch::Op::Spinout
                    }
                }
                op => op,
            };
            // Contextual default: start_point_at (branch/stash/commit) for start-point ops,
            // branch_at (local/remote branch) for branch-targeting ops.
            let at_point = self.ed.magit.as_ref().and_then(|v| match &op {
                crate::magit::branch::Op::Create
                | crate::magit::branch::Op::CreateCheckout
                | crate::magit::branch::Op::OrCheckout => v.start_point_at(self.ed.cur.line),
                crate::magit::branch::Op::CheckoutLocal
                | crate::magit::branch::Op::RenameAsk { .. }
                | crate::magit::branch::Op::Reset
                | crate::magit::branch::Op::ResetSetUpstream
                | crate::magit::branch::Op::Delete
                | crate::magit::branch::Op::DeleteForce
                | crate::magit::branch::Op::ConfigureScope => v.branch_at(self.ed.cur.line),
                _ => None,
            });
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                // magit-branch-read-upstream-first: two-step start-point-first prompt.
                let op = match op {
                    op @ (crate::magit::branch::Op::Create
                    | crate::magit::branch::Op::CreateCheckout)
                        if crate::magit::branch::upstream_first() =>
                    {
                        crate::magit::branch::Op::StartFirstAsk(Box::new(op))
                    }
                    op => op,
                };
                let (prompts, defaults) = repo.branch_prompts_with(&op, at_point.as_deref())?;
                if prompts.is_empty() {
                    let next = repo.branch_step_args(op, &[], &[], &args);
                    return Ok(branch_outcome(repo, next, origin));
                }
                Ok(Outcome::Ask(repo, Question::Branch(op), defaults, prompts))
            });
            return;
        }
        if let Action::File(op) = action {
            return self.file_action(op);
        }
        if let Action::Answered(repo, question, answers, args) = action {
            let origin = self.cur;
            let line = self.ed.cur.line;
            let current_blob_src = self
                .ed
                .blob
                .as_ref()
                .map(|b| (b.rev.clone(), b.file.clone()))
                .or_else(|| {
                    self.ed
                        .path
                        .as_deref()
                        .filter(|_| !self.ed.generated())
                        .and_then(|p| repo_relative(&repo, p).ok())
                        .map(|rel| (crate::magit::blob::WORKTREE.to_owned(), rel))
                });
            self.start_magit(move || match question {
                Question::File(_)
                | Question::Branch(_)
                | Question::Tag(..)
                | Question::Merge(_)
                | Question::Reset(_)
                | Question::Remote(_)
                | Question::Sequence(_)
                | Question::Rebase(_)
                | Question::Commit(_)
                | Question::Stash(_)
                | Question::Worktree(_)
                | Question::Reflog
                | Question::Notes(..)
                | Question::Bisect(_)
                | Question::Log(_)
                | Question::Submodule(_)
                | Question::Subtree(_)
                | Question::Patch(_)
                | Question::Bundle(_)
                | Question::Clone(_)
                | Question::Refs(_)
                | Question::Ignore(_)
                | Question::Configure(_)
                | Question::Apply(_)
                | Question::Misc(_)
                | Question::Wip(_)
                | Question::Ediff(_)
                | Question::EdiffStageFile
                | Question::CheckoutStage(_)
                | Question::CheckoutStageFile
                | Question::ReverseDiff(..)
                | Question::ReverseRegion(..)
                | Question::DiscardDiff(..)
                | Question::SmergeSide(..) => {
                    unreachable!("handled before the worker")
                }
                Question::FindFile => {
                    let pick = |i: usize| {
                        answers
                            .get(i)
                            .filter(|a| !a.is_empty())
                            .or(args.get(i))
                            .cloned()
                            .unwrap_or_default()
                    };
                    let rev = repo.blob_rev(&pick(0))?;
                    let file = PathBuf::from(pick(1));
                    if file.as_os_str().is_empty()
                        || file
                            .components()
                            .any(|c| !matches!(c, std::path::Component::Normal(_)))
                    {
                        return Err("file must be repository-relative".into());
                    }
                    let mapped = match &current_blob_src {
                        Some((before, cur_file)) if cur_file == &file => {
                            crate::magit::blob::restore_line(
                                &repo, before, cur_file, &rev, &file, line,
                            )
                        }
                        _ => line,
                    };
                    blob_outcome(repo, rev, file, mapped, None, None)
                }
                Question::Net(op, net_args, net_prefix) => {
                    let merged = merge_answers(&answers, &args);
                    if op == crate::magit::network::Op::PushOther {
                        let source = merged.first().cloned().unwrap_or_default();
                        if source.trim().is_empty() {
                            return Err("Source ref is required".into());
                        }
                        crate::magit::network::checked(&source)?;
                        let (p2, d2) = repo.push_other_target_prompt(&source);
                        return Ok(Outcome::Ask(
                            repo,
                            Question::NetPushOther(source, net_args),
                            vec![d2],
                            vec![p2],
                        ));
                    }
                    if let Some(q) = repo.set_and_push_confirm(op, &merged)? {
                        return Ok(Outcome::Ask(
                            repo,
                            Question::NetConfirm(op, merged, net_args),
                            vec![String::new()],
                            vec![q],
                        ));
                    }
                    Ok(Outcome::ConfiguredGit(
                        repo.network_with(op, &merged, &net_args, net_prefix)?,
                    ))
                }
                Question::NetPushOther(source, net_args) => {
                    let merged = merge_answers(&answers, &args);
                    let target = merged.first().cloned().unwrap_or_default();
                    Ok(Outcome::ConfiguredGit(repo.network_with(
                        crate::magit::network::Op::PushOther,
                        &[source, target],
                        &net_args,
                        0,
                    )?))
                }
                Question::NetConfirm(op, saved_answers, net_args) => {
                    if !matches!(answers.first().map(|s| s.trim()), Some("y" | "yes")) {
                        return Ok(Outcome::Saved(repo, Err("Abort".into())));
                    }
                    Ok(Outcome::ConfiguredGit(repo.network_with(
                        op,
                        &saved_answers,
                        &net_args,
                        1,
                    )?))
                }
                Question::Diff(DiffOp::ShowStash) => {
                    let wanted = answers.first().map(String::as_str).unwrap_or("").trim();
                    let stash = if wanted.is_empty() {
                        repo.stashes()?
                            .into_iter()
                            .next()
                            .or_else(|| repo.autostash())
                    } else if wanted == "AUTOSTASH" {
                        repo.autostash()
                    } else {
                        repo.stashes()?
                            .into_iter()
                            .find(|s| s.selector == wanted || s.id == wanted)
                            .or_else(|| repo.autostash().filter(|a| a.id == wanted))
                    }
                    .ok_or_else(|| {
                        let name = if wanted.is_empty() {
                            "stash@{0}"
                        } else {
                            wanted
                        };
                        format!("no stash {name:?}")
                    })?;
                    stash_view(repo, stash, args, origin)
                }
                Question::Diff(op) => {
                    let target = repo.diff_target(op, &answers)?;
                    diff_view(repo, target, args, origin)
                }
            });
            return;
        }
        if let Action::Blame(kind) = action {
            use crate::magit::blame::Kind;
            // magit-blame--pre-blame-setup: the same type recurses from any entry point.
            if let Some(b) = self
                .ed
                .blame
                .as_ref()
                .filter(|b| b.kind == kind && !b.echo())
            {
                match b.chunk_at(self.ed.cur.line).cloned() {
                    Some(crate::magit::blame::Chunk {
                        prev: Some((rev, file)),
                        orig_line,
                        ..
                    }) => {
                        return self.magit_action(Action::BlobVisitBlame(
                            rev,
                            file,
                            kind,
                            orig_line.saturating_sub(1),
                        ));
                    }
                    _ => return self.ed.set_err("Chunk has no further history"),
                }
            }
            let blob = self.ed.blob.clone();
            if blob
                .as_ref()
                .is_some_and(|b| b.rev == crate::magit::blob::INDEX)
                && matches!(kind, Kind::Removal | Kind::Reverse)
            {
                return self
                    .ed
                    .set_err("The index cannot be blamed in reverse; visit a commit's blob");
            }
            let path = if blob.is_some() {
                None
            } else if let Some(path) = self.ed.path.clone().filter(|_| {
                self.ed.magit.is_none() && self.ed.dired.is_none() && self.ed.commit_repo.is_none()
            }) {
                Some(path)
            } else {
                self.ed.set_err("Buffer isn't visiting a file");
                return;
            };
            if blob.is_none() && matches!(kind, Kind::Removal | Kind::Reverse) {
                self.ed
                    .set_err("Only blob buffers can be blamed in reverse");
                return;
            }
            if blob.is_none() && self.ed.buf.modified {
                // ponytail: Git blames the saved file; unsaved lines would be misattributed.
                self.ed.set_err("Save the buffer before blaming");
                return;
            }
            let args = crate::magit::menu_arguments(&self.ed, 'B');
            let version = self.ed.buf.version;
            let was_readonly = self
                .ed
                .blame
                .as_ref()
                .map_or(self.ed.readonly, |b| b.was_readonly);
            self.start_magit(move || {
                let (repo, file, rev) = match (blob, path) {
                    // magit-blame--run: the index blob blames without a revision.
                    (Some(b), _) => (
                        b.repo,
                        b.file,
                        Some(b.rev).filter(|r| r != crate::magit::blob::INDEX),
                    ),
                    (None, Some(ref path)) => {
                        let repo = Repo::discover(path)?;
                        let file = repo_relative(&repo, path)?;
                        (repo, file, None)
                    }
                    (None, None) => return Err("Buffer isn't visiting a file".into()),
                };
                let (chunks, info) = repo.blame(&file, rev.as_deref(), kind, &args)?;
                Ok(Outcome::Blame(Box::new(crate::magit::blame::Blame {
                    repo,
                    file,
                    args,
                    chunks,
                    info,
                    style: crate::magit::blame::initial_style(kind),
                    kind,
                    rev,
                    version,
                    was_readonly,
                })))
            });
            return;
        }
        if let Some(outcome) = self.blob_action(&action) {
            let origin_line = self.ed.cur.line;
            self.start_magit(move || outcome(origin_line));
            return;
        }
        if action == Action::BlobQuit {
            self.buffer(BufCmd::Delete, "", false);
            return;
        }
        if action == Action::Init {
            let from = self.magit_from();
            let base = if from.is_dir() {
                from
            } else {
                from.parent().map(Path::to_path_buf).unwrap_or_default()
            };
            let base = std::path::absolute(&base).unwrap_or(base);
            crate::magit::prompt(&mut self.ed, crate::magit::Prompt::InitDir(base));
            return;
        }
        if let Action::InitDir(dir, confirmed) = action {
            let origin = self.cur;
            self.start_magit(move || {
                let dir = std::path::absolute(&dir).map_err(|e| e.to_string())?;
                if !confirmed && let Ok(existing) = Repo::discover(&dir) {
                    let same = dir.canonicalize().is_ok_and(|d| d == existing.root);
                    let question = if same {
                        format!(
                            "Reinitialize existing repository {}? (y or n) ",
                            label(&dir)
                        )
                    } else {
                        format!(
                            "{} is a repository.  Create another in {}? (y or n) ",
                            label(&existing.root),
                            label(&dir)
                        )
                    };
                    return Ok(Outcome::InitConfirm(dir, question));
                }
                // Inside a .git directory or a bare repository there is no toplevel.
                let existing = dir.ancestors().find(|p| p.is_dir()).unwrap_or(&dir);
                let in_git_dir = std::process::Command::new("git")
                    .arg("-C")
                    .arg(existing)
                    .args(["rev-parse", "--git-dir"])
                    .stdin(std::process::Stdio::null())
                    .output()
                    .is_ok_and(|o| o.status.success());
                if !confirmed && in_git_dir {
                    return Ok(Outcome::InitConfirm(
                        dir.clone(),
                        format!(
                            "{} is inside a Git directory.  Create a repository there? (y or n) ",
                            label(&dir)
                        ),
                    ));
                }
                let out = std::process::Command::new("git")
                    .arg("init")
                    .arg("--")
                    .arg(&dir)
                    .stdin(std::process::Stdio::null())
                    .output()
                    .map_err(|e| format!("git: {e}"))?;
                if !out.status.success() {
                    return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
                }
                let repo = Repo::discover(&dir)?;
                let snapshot = repo.status()?;
                let mut view = View::new_status(repo, snapshot);
                view.return_to = origin;
                view.load_stamps()?;
                let line = view.initial_line(None, false);
                Ok(Outcome::View(Box::new(view), None, line))
            });
            return;
        }
        if let Action::Diff(op) = action {
            let mut args = crate::magit::menu_arguments(&self.ed, 'd');
            if op == DiffOp::ShowCommit
                && let Some(v) = self.ed.magit.as_deref()
            {
                let follow_filter =
                    crate::magit::options::flag("magit-revision-filter-files-on-follow", false);
                match &v.kind {
                    Kind::FileLog(file, follow) if !*follow || follow_filter => {
                        if !args.iter().any(|a| a.starts_with("-- ")) {
                            args.push(format!("-- {}", file.to_string_lossy()));
                        }
                    }
                    Kind::Log(_, log_args) => {
                        let has_follow = log_args.iter().any(|a| a == "--follow");
                        if (!has_follow || follow_filter)
                            && !args.iter().any(|a| a.starts_with("-- "))
                        {
                            for a in log_args.iter().filter(|a| a.starts_with("-- ")) {
                                args.push(a.clone());
                            }
                        }
                    }
                    _ => {}
                }
            }
            let resolved = diff_context(
                op,
                self.ed.magit.as_deref().map(|v| &v.kind),
                self.ed
                    .magit
                    .as_deref()
                    .and_then(|v| v.action_at(self.ed.cur.line)),
            );
            let from = self.magit_from();
            let origin = self.cur;
            // Allow `d d` in StashPatch to inspect the subsection at point.
            let stash_sub = if op == DiffOp::Dwim {
                self.ed.magit.as_ref().and_then(|v| {
                    if let Kind::StashPatch(stash, _) = &v.kind {
                        let raw = v.raw_text();
                        let lines: Vec<&str> = raw.lines().collect();
                        let rl = v.raw_at(self.ed.cur.line)?;
                        let sec =
                            lines.get(..=rl)?.iter().rev().find(|l| {
                                matches!(**l, "Unstaged" | "Staged" | "Untracked files")
                            })?;
                        let id = &stash.id;
                        Some(match *sec {
                            "Staged" => Target::Range(format!("{id}^1..{id}^2")),
                            "Untracked files" => Target::Commit(format!("{id}^3")),
                            _ => Target::Range(format!("{id}^2..{id}")),
                        })
                    } else {
                        None
                    }
                })
            } else {
                None
            };
            let resolved = stash_sub.map(Ok).or(resolved);
            self.start_magit(move || {
                // magit-diff-paths works outside a Git repository via --no-index.
                let repo = if op == DiffOp::Paths {
                    Repo::discover(&from).unwrap_or(Repo { root: from.clone() })
                } else {
                    Repo::discover(&from)?
                };
                match resolved {
                    Some(Ok(target)) => diff_view(repo, target, args, origin),
                    Some(Err(stash)) => stash_view(repo, stash, args, origin),
                    None => {
                        let prompts = if op == DiffOp::ShowStash
                            && repo.stashes().map(|v| v.is_empty()).unwrap_or(true)
                            && repo.autostash().is_some()
                        {
                            vec!["Show stash (default AUTOSTASH): ".into()]
                        } else {
                            Repo::diff_prompts(op)
                        };
                        Ok(Outcome::Ask(repo, Question::Diff(op), args, prompts))
                    }
                }
            });
            return;
        }
        if let Action::Submit(repo, operation, value, args) = action {
            self.start_magit(move || {
                if operation
                    .prompt()
                    .is_some_and(|p| p.starts_with("Stash message"))
                {
                    let result = repo.save_stash(operation, &value, &args);
                    return Ok(Outcome::Saved(repo, result));
                }
                let mut inv = repo.operation(operation, &value)?;
                inv.args.extend(args.into_iter().map(OsString::from));
                Ok(Outcome::Git(inv))
            });
            return;
        }
        // git-commit-finish-query-functions: style questions first.
        if matches!(action, Action::Commit | Action::CommitAnyway) && self.ed.commit_repo.is_some()
        {
            if action == Action::Commit {
                let qs = crate::magit::message::style_questions_for(&self.ed);
                if !qs.is_empty() {
                    return crate::magit::prompt(
                        &mut self.ed,
                        crate::magit::Prompt::CommitStyle(qs),
                    );
                }
            }
            if action == Action::CommitAnyway {
                // Skip the questions this once.
                return self.commit_draft();
            }
        }
        // with-editor-finish in a message Git is waiting for.
        if action == Action::Commit && self.ed.commit_repo.is_some() {
            return self.commit_draft();
        }
        if let Action::Switch(row, typed) = action {
            let Some(repo) = self.magit_picker_repo.clone() else {
                return self.ed.set_err("no repository selected for branch switch");
            };
            // A typed revision (tag, hash) wins over a fuzzy-matched branch row.
            let resolves = |r: &str| {
                !r.is_empty()
                    && !r.starts_with('-')
                    && repo
                        .read(&[
                            "rev-parse",
                            "--verify",
                            "-q",
                            "--end-of-options",
                            &format!("{r}^{{commit}}"),
                        ])
                        .is_ok()
            };
            let name = match row {
                Some(row) if row == typed || !resolves(&typed) => row,
                _ => typed,
            };
            // Validate after stripping, so "heads/--orphan=x" cannot become an option.
            let name = name.strip_prefix("heads/").unwrap_or(&name).to_owned();
            if name.is_empty() || name.starts_with('-') || name.chars().any(char::is_control) {
                return self.ed.set_err(format!("invalid revision {name:?}"));
            }
            if let Some(repo) = self.magit_picker_repo.take() {
                self.ed.mode = Mode::Normal;
                // magit-checkout: a branch, or any revision (detaching HEAD),
                // with magit-branch-arguments.
                let mut args: Vec<OsString> = vec!["checkout".into()];
                args.extend(
                    crate::magit::effective_menu_arguments(&self.ed, 'b')
                        .into_iter()
                        .map(OsString::from),
                );
                args.extend([name.into(), "--".into()]);
                self.pending_git = Some(GitInvocation {
                    expected_head: None,
                    repo,
                    args,
                    input: None,
                    draft: None,
                    draft_stamp: None,
                    editor: false,
                    env: vec![],
                    after: None,
                });
            }
            return;
        }
        if matches!(
            action,
            Action::Toggle
                | Action::Stage
                | Action::Unstage
                | Action::StageIntent
                | Action::Visit
                | Action::VisitWorktree
                | Action::Refresh
        ) {
            let Some(mut view) = self.ed.magit.as_deref().cloned() else {
                self.ed.set_err("open Git status first");
                return;
            };
            let selected = view.action_at(self.ed.cur.line);
            let fallback = self.ed.cur.line;
            // magit-revision-use-hash-sections: a hash in a commit message.
            if action == Action::Visit
                && selected.is_none()
                && matches!(view.kind, Kind::Patch(_))
                && !view.in_diff(self.ed.cur.line)
            {
                let text = self.ed.buf.line(self.ed.cur.line);
                let col = self.ed.cur.byte.min(text.len());
                let word_char = |c: char| c.is_ascii_alphanumeric();
                let start = text[..col]
                    .rfind(|c: char| !word_char(c))
                    .map_or(0, |i| i + 1);
                let end = text[col..]
                    .find(|c: char| !word_char(c))
                    .map_or(text.len(), |i| col + i);
                let word = text[start..end].to_owned();
                if crate::magit::looks_like_hash(&word) {
                    let repo = view.repo.clone();
                    let origin = self.cur;
                    self.start_magit(move || {
                        let id = repo
                            .read(&["rev-parse", "--verify", "-q", &format!("{word}^{{commit}}")])
                            .map_err(|_| format!("{word} is not a commit"))?;
                        let id = String::from_utf8_lossy(&id).trim().to_owned();
                        let mut v = View::status(repo.clone(), Default::default());
                        let patch_args = crate::magit::default_arguments('d');
                        v.kind = Kind::Patch(id.clone());
                        v.set_diff(repo.commit_patch_with_args(&id, &patch_args)?);
                        v.patch_args = patch_args;
                        v.return_to = origin;
                        Ok(Outcome::View(Box::new(v), None, 0))
                    });
                    return;
                }
            }
            if matches!(action, Action::Visit | Action::VisitWorktree) {
                // Status hunk visit: RET visits worktree (with offset for staged),
                // S-RET visits blob per magit-diff-visit-prefer-worktree & -previous-blob.
                if view.kind == Kind::Status
                    && let Some(RowAction::Hunk(ref path, staged, hunk_idx, file_line)) = selected
                {
                    let worktree = action == Action::VisitWorktree
                        || crate::magit::options::flag("magit-diff-visit-prefer-worktree", false);
                    let row_text = view
                        .rows
                        .get(self.ed.cur.line)
                        .map(|r| r.text.as_str())
                        .unwrap_or("");
                    let removed = !row_text.starts_with("@@") && row_text.starts_with('-');
                    let previous =
                        crate::magit::options::flag("magit-diff-visit-previous-blob", true);
                    let path = path.clone();
                    let repo = view.repo.clone();
                    let diff_opt = view.diffs.get(&(path.clone(), staged)).cloned();
                    // Compute exact old/new line from the diff bytes if available.
                    let (old_line, new_line) = diff_opt
                        .as_ref()
                        .and_then(|d| {
                            let h = d.hunks.get(hunk_idx)?;
                            let hdr_row = (0..view.rows.len()).find(|&r| {
                                view.rows[r].text.starts_with("@@")
                                    && matches!(
                                        &view.rows[r].action,
                                        Some(RowAction::Hunk(p, st, hi, _))
                                            if p == &path && *st == staged && *hi == hunk_idx
                                    )
                            })?;
                            let offset = self.ed.cur.line.saturating_sub(hdr_row);
                            let raw_str = String::from_utf8_lossy(&d.bytes);
                            let raw_lines: Vec<&str> = raw_str.lines().collect();
                            let hunk_raw_line =
                                d.bytes[..h.start].iter().filter(|b| **b == b'\n').count();
                            let loc = crate::magit::diff::location(
                                &raw_lines,
                                (hunk_raw_line + offset).min(raw_lines.len().saturating_sub(1)),
                            )?;
                            Some((loc.old_line.saturating_sub(1), loc.line.saturating_sub(1)))
                        })
                        .unwrap_or((file_line, file_line));
                    if worktree {
                        let line = if staged {
                            crate::magit::diff::visit_offset(&repo, new_line + 1, &[], &path)
                                .saturating_sub(1)
                        } else {
                            new_line
                        };
                        self.open_pick(
                            repo.root.join(&path),
                            Some(Goto {
                                line,
                                col: 0,
                                pattern: None,
                            }),
                        );
                        return;
                    }
                    let (rev, target_line) = if staged {
                        if removed && previous {
                            ("HEAD".to_owned(), old_line)
                        } else {
                            (crate::magit::blob::INDEX.to_owned(), new_line)
                        }
                    } else if removed && previous {
                        (crate::magit::blob::INDEX.to_owned(), old_line)
                    } else {
                        (crate::magit::blob::WORKTREE.to_owned(), new_line)
                    };
                    self.start_magit(move || {
                        blob_outcome(repo, rev, path, target_line, None, None)
                    });
                    return;
                }
            }
            if matches!(action, Action::Visit | Action::VisitWorktree) && selected.is_none() {
                if view.kind == Kind::Status
                    && view
                        .rows
                        .get(self.ed.cur.line)
                        .is_some_and(|r| r.text.starts_with("GitError!"))
                {
                    self.magit_action(Action::ProcessBuffer);
                    return;
                }
                // magit-diff-visit-file / -worktree-file on a diff line.
                match diff_visit(&view, self.ed.cur.line, action == Action::VisitWorktree) {
                    Some((rev, file, line)) => {
                        let repo = view.repo.clone();
                        self.start_magit(move || blob_outcome(repo, rev, file, line, None, None));
                    }
                    None => self.ed.set_err("Nothing to visit here"),
                }
                return;
            }
            if action == Action::Visit {
                match selected {
                    Some(RowAction::File(ref path, _))
                    | Some(RowAction::Hunk(ref path, _, _, _)) => {
                        let line = if let Some(RowAction::Hunk(_, _, _, line)) = selected {
                            line
                        } else {
                            0
                        };
                        self.open_pick(
                            view.repo.root.join(path),
                            Some(Goto {
                                line,
                                col: 0,
                                pattern: None,
                            }),
                        );
                    }
                    Some(RowAction::Section(Section::Stashes)) => {
                        self.magit_action(Action::Stashes);
                    }
                    Some(RowAction::Stash(stash)) => {
                        view.return_to = self.cur;
                        let origin = view.return_to;
                        let args = self.direct_menu_args(&view.repo, 'd');
                        self.start_magit(move || stash_view(view.repo, stash, args, origin));
                    }
                    // magit-repolist-status.
                    Some(RowAction::Repo(dir)) => {
                        let origin = self.cur;
                        self.start_magit(move || {
                            Ok(branch_outcome(
                                Repo { root: dir.clone() },
                                crate::magit::branch::Next::Status(dir),
                                origin,
                            ))
                        });
                    }
                    Some(RowAction::Module(module)) => {
                        let origin = self.cur;
                        self.start_magit(move || {
                            let dir = view.repo.module_dir(&module)?;
                            Ok(branch_outcome(
                                view.repo,
                                crate::magit::branch::Next::Status(dir),
                                origin,
                            ))
                        });
                    }
                    // magit-visit-ref-behavior in refs buffers.
                    Some(RowAction::Commit(_))
                        if view.kind_is_refs()
                            && let Some(name) = view.refnames.get(&self.ed.cur.line).cloned()
                            && let Some(how) = visit_ref(&name) =>
                    {
                        let origin = self.cur;
                        let current_refs_args_count = match &view.kind {
                            Kind::Refs(_, a, c) => (a.clone(), *c),
                            _ => (vec![], crate::magit::refs::initial_count()),
                        };
                        self.start_magit(move || {
                            let next = match how {
                                VisitRef::Focus(short) => {
                                    crate::magit::branch::Next::View(Kind::Refs(
                                        short,
                                        current_refs_args_count.0,
                                        current_refs_args_count.1,
                                    ))
                                }
                                VisitRef::Create(remote) => {
                                    // If local branch already exists, check it out instead of
                                    // creating a branch literally named `origin/<branch>`.
                                    let local = view
                                        .repo
                                        .remote_split(&remote)
                                        .map(|(_, b)| b)
                                        .unwrap_or_else(|| {
                                            remote
                                                .split_once('/')
                                                .map(|(_, b)| b.to_owned())
                                                .unwrap_or_else(|| remote.clone())
                                        });
                                    if view
                                        .repo
                                        .read(&[
                                            "show-ref",
                                            "--verify",
                                            "-q",
                                            &format!("refs/heads/{local}"),
                                        ])
                                        .is_ok()
                                    {
                                        crate::magit::branch::Next::Git(vec![
                                            "checkout".into(),
                                            "--end-of-options".into(),
                                            local,
                                            "--".into(),
                                        ])
                                    } else {
                                        view.repo.branch_step(
                                            crate::magit::branch::Op::CheckoutLocal,
                                            &[remote],
                                            &[],
                                        )
                                    }
                                }
                                VisitRef::Checkout(r) => crate::magit::branch::Next::Git(vec![
                                    "checkout".into(),
                                    "--end-of-options".into(),
                                    r,
                                    "--".into(),
                                ]),
                            };
                            Ok(branch_outcome(view.repo, next, origin))
                        });
                    }
                    Some(RowAction::Commit(id)) => {
                        view.return_to = self.cur;
                        let mut args = self.direct_menu_args(&view.repo, 'd');
                        // magit-revision-filter-files-on-follow: inherit file filter from log
                        // unless --follow is set and the option is false (default).
                        let follow_filter = crate::magit::options::flag(
                            "magit-revision-filter-files-on-follow",
                            false,
                        );
                        match &view.kind {
                            Kind::FileLog(file, follow) => {
                                if !*follow || follow_filter {
                                    args.push(format!("-- {}", file.to_string_lossy()));
                                }
                            }
                            Kind::Log(_, log_args) => {
                                let has_follow = log_args.iter().any(|a| a == "--follow");
                                if !has_follow || follow_filter {
                                    for a in log_args.iter().filter(|a| a.starts_with("-- ")) {
                                        args.push(a.clone());
                                    }
                                }
                            }
                            _ => {}
                        }
                        self.start_magit(move || {
                            let bytes = view.repo.commit_patch_with_args(&id, &args)?;
                            view.kind = Kind::Patch(id);
                            view.locked = false;
                            view.patch_args = args;
                            view.diff_closed_hunks.clear();
                            view.set_diff(bytes);
                            Ok(Outcome::View(Box::new(view), None, 0))
                        });
                    }
                    _ => {}
                }
                return;
            }
            // A file heading or hunk in a diff, commit or stash buffer folds it.
            if action == Action::Toggle
                && matches!(
                    view.kind,
                    Kind::Diff(..) | Kind::Patch(_) | Kind::StashPatch(..)
                )
            {
                if let Some(file) = view.diff_files.get(&self.ed.cur.line).cloned() {
                    if !view.diff_toggled.remove(&file) {
                        view.diff_toggled.insert(file);
                    }
                    let raw = std::mem::take(&mut view.raw);
                    view.set_diff(raw);
                    self.install_magit(view, selected, fallback);
                    return;
                }
                if let Some(raw_line) = view.raw_at(self.ed.cur.line) {
                    let raw_text = view.raw_text().into_owned();
                    let lines: Vec<&str> = raw_text.lines().collect();
                    let hunk_header = (0..=raw_line.min(lines.len().saturating_sub(1)))
                        .rev()
                        .take_while(|&i| !lines[i].starts_with("diff "))
                        .find(|&i| lines[i].starts_with("@@"));
                    if let Some(h) = hunk_header {
                        if !view.diff_closed_hunks.remove(&h) {
                            view.diff_closed_hunks.insert(h);
                        }
                        let raw = std::mem::take(&mut view.raw);
                        view.set_diff(raw);
                        let target = view.row_of_raw(h).unwrap_or(fallback);
                        self.install_magit(view, None, target);
                        return;
                    }
                }
            }
            // A ref in a refs buffer shows or hides its cherries.
            if action == Action::Toggle
                && matches!(view.kind, Kind::Refs(..))
                && matches!(selected, Some(RowAction::Commit(_)))
                && let Some(name) = view.refnames.get(&self.ed.cur.line).cloned()
            {
                if !view.open_refs.remove(&name) {
                    view.open_refs.insert(name);
                }
                self.start_magit(move || {
                    refresh_view(&mut view)?;
                    Ok(Outcome::View(Box::new(view), selected, fallback))
                });
                return;
            }
            if action == Action::Toggle {
                match &selected {
                    Some(RowAction::Section(s)) => {
                        if !view.closed.remove(s) {
                            view.closed.insert(*s);
                        }
                        view.rebuild();
                        self.install_magit(view, selected, fallback);
                        return;
                    }
                    Some(RowAction::File(path, s))
                        if matches!(
                            s,
                            Section::Unstaged | Section::Staged | Section::Conflicts
                        ) =>
                    {
                        let key = (path.clone(), *s == Section::Staged);
                        if view.expanded.remove(&key) {
                            view.rebuild();
                            self.install_magit(view, selected, fallback);
                            return;
                        }
                        self.start_magit(move || {
                            let diff =
                                view.repo
                                    .diff_with_args(&key.0, key.1, &view.status_diff_args)?;
                            view.diffs.insert(key.clone(), diff);
                            view.expanded.insert(key);
                            view.rebuild();
                            Ok(Outcome::View(Box::new(view), selected, fallback))
                        });
                        return;
                    }
                    Some(RowAction::Hunk(path, staged, hunk, _)) => {
                        let key = (path.clone(), *staged, *hunk);
                        if !view.closed_hunks.remove(&key) {
                            view.closed_hunks.insert(key);
                        }
                        view.rebuild();
                        let target = view
                            .rows
                            .iter()
                            .position(|r| {
                                matches!(
                                    &r.action,
                                    Some(RowAction::Hunk(p, s, h, _))
                                        if p == path && s == staged && h == hunk
                                )
                            })
                            .unwrap_or(fallback);
                        self.install_magit(view, None, target);
                        return;
                    }
                    Some(RowAction::BisectItem(idx)) => {
                        if !view.open_bisect_items.remove(idx) {
                            view.open_bisect_items.insert(*idx);
                        }
                        view.rebuild();
                        self.install_magit(view, selected, fallback);
                        return;
                    }
                    _ => {
                        self.ed
                            .set_msg("select a tracked file or section to expand");
                        return;
                    }
                }
            }
            // magit-stage / magit-unstage in magit-diff-unstaged / magit-diff-staged buffers.
            if matches!(action, Action::Stage | Action::Unstage)
                && matches!(
                    view.kind,
                    Kind::Diff(
                        crate::magit::diff::Target::Unstaged | crate::magit::diff::Target::Staged,
                        _
                    )
                )
            {
                let staged = matches!(view.kind, Kind::Diff(crate::magit::diff::Target::Staged, _));
                if action == Action::Stage && staged {
                    return self.ed.set_err("Already staged");
                }
                if action == Action::Unstage && !staged {
                    return self.ed.set_err("Already unstaged");
                }
                let how = if action == Action::Stage {
                    PatchUse::Stage
                } else {
                    PatchUse::ReverseIndex
                };
                return self.apply_diff(how, self.ed.cur.line);
            }
            self.start_magit(move || {
                let operation: Result<(),String> = (|| {
                // evil-collection-magit-stage-untracked-file-with-intent.
                if action == Action::StageIntent {
                    let Some(RowAction::File(path, Section::Untracked)) = &selected else {
                        return Err("select an untracked file".into());
                    };
                    view.repo.run(&view.repo.path_args(&["add", "--intent-to-add"], path), None)?;
                }
                if matches!(action,Action::Stage|Action::Unstage) {
                    match &selected {
                        Some(RowAction::File(path,section)) => {
                            let is_intent = *section == Section::Unstaged
                                && view
                                    .snapshot
                                    .entries
                                    .iter()
                                    .any(|e| &e.path == path && (e.xy == ".A" || e.xy == " A"));
                            if action == Action::Stage && *section != Section::Staged { view.repo.stage_file(path)?; }
                            else if action == Action::Unstage && (*section == Section::Staged || is_intent) { view.repo.unstage_file(path)?; }
                            else { return Err("select the unstaged side to stage, or staged side to unstage".into()); }
                        }
                        Some(RowAction::Module(module)) => {
                            if action == Action::Stage {
                                view.repo.stage_file(Path::new(module))?;
                            } else {
                                view.repo.unstage_file(Path::new(module))?;
                            }
                        }
                        Some(RowAction::Hunk(path,staged,hunk,_)) if *staged == (action == Action::Unstage) => {
                            let diff = view.diffs.get(&(path.clone(),*staged)).ok_or("refresh the diff first")?;
                            view.repo.apply_hunk(diff,*hunk)?;
                        }
                        // A section heading: every visible file it lists (honoring -- <file> filters).
                        Some(RowAction::Section(s @ (Section::Unstaged | Section::Untracked)))
                            if action == Action::Stage =>
                        {
                            for e in view
                                .snapshot
                                .entries
                                .iter()
                                .filter(|e| s.contains(e) && status_matches_filter(&view, &e.path))
                            {
                                view.repo.stage_file(&e.path)?;
                            }
                        }
                        Some(RowAction::Section(Section::Staged)) if action == Action::Unstage => {
                            for e in view
                                .snapshot
                                .entries
                                .iter()
                                .filter(|e| {
                                    Section::Staged.contains(e)
                                        && status_matches_filter(&view, &e.path)
                                })
                            {
                                view.repo.unstage_file(&e.path)?;
                            }
                        }
                        _ => return Err("select a file or hunk for this operation".into()),
                    }
                }
                Ok(()) })();
                // magit-post-stage-hook / magit-post-unstage-hook (only on actual stage/unstage actions).
                if operation.is_ok() {
                    match action {
                        Action::Stage | Action::StageIntent => {
                            crate::magit::options::run_hook("magit-post-stage-hook", &view.repo.root);
                        }
                        Action::Unstage => {
                            crate::magit::options::run_hook("magit-post-unstage-hook", &view.repo.root);
                        }
                        _ => {}
                    }
                }
                refresh_view(&mut view)?;
                match operation { Ok(()) => Ok(Outcome::View(Box::new(view),selected,fallback)), Err(e) => Ok(Outcome::ErrorView(Box::new(view),e,selected,fallback)) }
            });
            return;
        }
        // magit-status-quick: if the repo's status buffer already exists and is
        // NOT currently displayed in any window, display it without refreshing.
        if action == Action::StatusQuick {
            if let Ok(repo) = Repo::discover(&self.magit_from())
                && let Some(i) = (0..self.bufs.len()).find(|&i| {
                    i != self.cur
                        && !self.windows.iter().any(|w| w.buf == i)
                        && self
                            .ed_at(i)
                            .magit
                            .as_ref()
                            .is_some_and(|v| v.repo == repo && v.kind == Kind::Status)
                })
            {
                let was_dirty = self.bufs[i]
                    .as_mut()
                    .and_then(|p| p.ed.magit.as_mut())
                    .map(|v| std::mem::replace(&mut v.dirty, false))
                    .unwrap_or(false);
                let origin = self.cur;
                self.show(i);
                if let Some(v) = self.ed.magit.as_mut() {
                    v.return_to = origin;
                    v.dirty = was_dirty;
                }
                return;
            }
            return self.magit_action(Action::Status);
        }
        // magit-status-here: save all modified repository buffers without asking,
        // then open status jumping to the visited file's position.
        if action == Action::StatusHere
            && let Ok(repo) = Repo::discover(&self.magit_from())
        {
            let modified: Vec<PathBuf> = (0..self.bufs.len())
                .filter_map(|i| {
                    let ed = self.ed_at(i);
                    (ed.buf.modified
                        && ed.magit.is_none()
                        && !ed.generated()
                        && ed.commit_repo.is_none())
                    .then(|| ed.path.clone())
                    .flatten()
                    .filter(|p| swap::canonical(p).starts_with(&repo.root))
                })
                .collect();
            if !modified.is_empty() {
                let origin = self.cur;
                for p in &modified {
                    if let Some(i) =
                        (0..self.bufs.len()).find(|&i| self.ed_at(i).path.as_ref() == Some(p))
                    {
                        self.show(i);
                        self.write(None, false, None);
                    }
                }
                if origin != self.cur && origin < self.bufs.len() {
                    self.show(origin);
                }
            }
        }
        let inherited = self.ed.magit.as_ref().and_then(|view| match &view.kind {
            Kind::FileLog(path, _) => Some(view.repo.root.join(path)),
            _ => None,
        });
        let source_line = self.ed.cur.line;
        let visual_range = if action == Action::FileLog && self.ed.magit.is_none() {
            self.ed
                .magit_visual_lines
                .take()
                .or_else(|| self.ed.visual_lines())
        } else {
            self.ed.magit_visual_lines = None;
            None
        };
        let blob_rev = if action == Action::FileLog {
            self.ed
                .blob
                .as_ref()
                .map(|b| b.rev.clone())
                .filter(|r| r != crate::magit::blob::INDEX && r != crate::magit::blob::WORKTREE)
        } else {
            None
        };
        let file = if action == Action::Log {
            inherited
        } else if matches!(action, Action::Status | Action::StatusHere) {
            // magit-status-goto-file-position / magit-status-here: the visited file.
            self.ed
                .path
                .clone()
                .filter(|_| self.ed.magit.is_none() && !self.ed.generated())
        } else if action == Action::FileLog {
            let candidate = self
                .ed
                .magit
                .as_ref()
                .and_then(|view| match &view.kind {
                    Kind::FileLog(path, _) => Some(view.repo.root.join(path)),
                    _ => None,
                })
                .or_else(|| self.ed.blob.as_ref().map(|b| b.repo.root.join(&b.file)))
                .or_else(|| {
                    if self.ed.magit.is_none()
                        && self.ed.dired.is_none()
                        && self.ed.commit_repo.is_none()
                    {
                        self.ed.path.clone()
                    } else {
                        None
                    }
                });
            let candidate = candidate.filter(|p| !p.is_dir());
            if candidate.is_none() && action == Action::FileLog {
                self.ed.set_err("Buffer isn't visiting a file");
                return;
            }
            candidate
        } else {
            None
        };
        let follow = self
            .ed
            .magit_options
            .contains(&crate::magit::MenuOption::LogFollow);
        let commit_args = crate::magit::commit_arguments(&self.ed);
        // -C / -c belong to this one new commit; they don't stick.
        let reuse = |ed: &mut crate::editor::Editor, p: &'static str| {
            if action == Action::Commit {
                ed.magit_values.remove(&('C', p))
            } else {
                None
            }
        };
        let (reuse, reedit) = (
            reuse(&mut self.ed, "--reuse-message="),
            reuse(&mut self.ed, "--reedit-message="),
        );
        let log_args = crate::magit::effective_menu_arguments(&self.ed, 'l');
        let follow = log_args.iter().any(|a| a == "--follow") || follow;
        let stash_args = crate::magit::menu_arguments(&self.ed, 'z');
        if action == Action::Net(crate::magit::network::Op::FetchModules) && prefix > 0 {
            return self.magit_action(Action::Menu('Z'));
        }
        let net_args = match action {
            Action::Net(op) => {
                let m = op.menu();
                let args = crate::magit::effective_menu_arguments(&self.ed, m);
                crate::magit::reset_menu_oneshot(&mut self.ed, m);
                args
            }
            _ => vec![],
        };
        let net_ctx = if matches!(action, Action::Net(_)) {
            let line = self.ed.cur.line;
            let (at_point, branch_at, tag_at, remote_at) = self
                .ed
                .magit
                .as_ref()
                .map(|v| {
                    let tag = v
                        .refnames
                        .get(&line)
                        .and_then(|r| r.strip_prefix("refs/tags/").map(str::to_owned))
                        .or_else(|| {
                            (v.kind == Kind::Tags && v.action_at(line).is_some())
                                .then(|| self.ed.buf.line(line).trim().to_owned())
                        });
                    (
                        v.start_point_at(line),
                        v.branch_at(line),
                        tag,
                        v.remote_headings.get(&line).cloned(),
                    )
                })
                .unwrap_or_default();
            crate::magit::network::NetCtx {
                at_point,
                branch_at,
                tag_at,
                remote_at,
                prefix,
            }
        } else {
            crate::magit::network::NetCtx::default()
        };
        let checkout_at_point = if action == Action::Branches {
            self.ed
                .magit
                .as_ref()
                .and_then(|v| v.start_point_at(self.ed.cur.line))
        } else {
            None
        };
        let from = self.magit_from();
        let origin = self.cur;
        let use_status_args =
            crate::magit::options::string("magit-status-use-buffer-arguments", Some("selected"))
                .unwrap_or_else(|| "selected".into());
        let last_err = if matches!(action, Action::Status | Action::StatusHere) {
            if let Ok(r) = Repo::discover(&from)
                && self
                    .last_git_error
                    .as_ref()
                    .is_some_and(|(err_repo, _)| *err_repo == r.root)
            {
                self.last_git_error.take()
            } else {
                None
            }
        } else {
            None
        };
        let prior: Vec<_> = (0..self.bufs.len())
            .filter_map(|i| {
                let ed = self.ed_at(i);
                let is_current = i == self.cur;
                let is_selected = is_current || self.windows.iter().any(|w| w.buf == i);
                ed.magit
                    .as_deref()
                    .cloned()
                    .map(|view| (view, ed.cur.line, is_current, is_selected))
            })
            .collect();
        self.start_magit(move || {
            let repo = Repo::discover(&from)?;
            match action {
                Action::Status | Action::StatusHere => {
                    let force_goto = action == Action::StatusHere;
                    let repo_err = last_err
                        .as_ref()
                        .filter(|(r, _)| *r == repo.root)
                        .map(|(_, e)| e.as_str());
                    let rel = file.as_deref().and_then(|p| repo_relative(&repo, p).ok());
                    if let Some((mut view, line, is_current, is_selected)) = prior
                        .into_iter()
                        .find(|(v, ..)| v.repo == repo && v.kind == Kind::Status)
                    {
                        let keep_args = match use_status_args.as_str() {
                            "always" => true,
                            "selected" => is_selected,
                            "current" => is_current,
                            "never" => false,
                            _ => is_selected,
                        };
                        if !keep_args {
                            view.status_diff_args = View::default_status_diff_args();
                            view.status_log_args = View::default_status_log_args();
                        }
                        let selected = view.action_at(line);
                        refresh_view_with_error(&mut view, repo_err)?;
                        if let Some(rel) = rel.as_deref()
                            && (force_goto
                                || crate::magit::options::flag(
                                    "magit-status-goto-file-position",
                                    false,
                                ))
                            && let Some(goto_line) = view.goto_file_position(rel, source_line)
                        {
                            return Ok(Outcome::View(Box::new(view), None, goto_line));
                        }
                        Ok(Outcome::View(Box::new(view), selected, line))
                    } else {
                        let snapshot = repo.status()?;
                        let mut view = View::new_status_with(
                            repo,
                            snapshot,
                            View::default_status_diff_args(),
                            View::default_status_log_args(),
                            repo_err,
                        );
                        view.return_to = origin;
                        view.load_stamps()?;
                        let line = view.initial_line(
                            rel.as_deref().map(|p| (p, source_line)),
                            force_goto,
                        );
                        Ok(Outcome::View(Box::new(view), None, line))
                    }
                }
                Action::Stashes | Action::Tags => {
                    let mut view = View::status(repo.clone(), repo.status()?);
                    view.kind = if action == Action::Stashes {
                        Kind::Stashes
                    } else {
                        Kind::Tags
                    };
                    view.return_to = origin;
                    refresh_view(&mut view)?;
                    Ok(Outcome::View(Box::new(view), None, 0))
                }
                Action::Log | Action::FileLog | Action::LogHead => {
                    let Some(file) = file else {
                        let op = if action == Action::Log {
                            crate::magit::log::Op::Current
                        } else {
                            crate::magit::log::Op::Head
                        };
                        let next = repo.log_step(op, &[], &log_args)?;
                        return Ok(branch_outcome(repo, next, origin));
                    };
                    let relative = repo_relative(&repo, &file)?;
                    // Visual line range in a file buffer -> `git log -L start,end:file`.
                    if let Some((lo, hi)) = visual_range {
                        let rev = blob_rev
                            .clone()
                            .unwrap_or_else(|| repo.current_branch().unwrap_or_else(|_| "HEAD".into()));
                        let mut args: Vec<String> = log_args
                            .into_iter()
                            .filter(|a| !a.starts_with("-L") && !a.starts_with("-- ") && a != "--graph")
                            .collect();
                        args.insert(0, format!("-L{},{}:{}", lo + 1, hi + 1, relative.to_string_lossy()));
                        let next = crate::magit::branch::Next::View(Kind::Log(vec![rev], args));
                        return Ok(branch_outcome(repo, next, origin));
                    }
                    let mut view = View::status(repo.clone(), repo.status()?);
                    view.kind = Kind::FileLog(relative, follow);
                    view.file_log_rev = blob_rev;
                    view.locked = action == Action::FileLog
                        && crate::magit::options::flag("magit-log-buffer-file-locked", true);
                    let mut fl_args: Vec<String> = log_args
                        .into_iter()
                        .filter(|a| !a.starts_with("-- ") && !a.starts_with("-L"))
                        .collect();
                    if follow && !fl_args.iter().any(|a| a == "--follow") {
                        fl_args.push("--follow".into());
                    }
                    view.file_log_args = Some(fl_args);
                    view.return_to = origin;
                    refresh_view(&mut view)?;
                    Ok(Outcome::View(Box::new(view), None, 0))
                }
                Action::Workflow(operation) => {
                    if operation.prompt().is_some() {
                        let args = if matches!(
                            operation,
                            crate::magit::workflows::Operation::Stash
                                | crate::magit::workflows::Operation::StashUntracked
                                | crate::magit::workflows::Operation::StashStaged
                                | crate::magit::workflows::Operation::StashKeepIndex
                                | crate::magit::workflows::Operation::StashWorktree
                        ) {
                            stash_args
                        } else if operation == crate::magit::workflows::Operation::Fixup {
                            commit_args
                        } else {
                            vec![]
                        };
                        if matches!(
                            operation,
                            crate::magit::workflows::Operation::Stash
                                | crate::magit::workflows::Operation::StashUntracked
                        ) && repo.merge_in_progress()
                        {
                            return Ok(Outcome::Ask(
                                repo,
                                Question::Stash(crate::magit::stash::Op::MergeConfirm(
                                    operation, args,
                                )),
                                vec![String::new()],
                                vec![
                                    "Stashing and resetting during a merge conflict.  Applying the resulting stash won't restore the merge state.  Proceed anyway? (y or n) "
                                        .into(),
                                ],
                            ));
                        }
                        Ok(Outcome::Prompt(repo, operation, args))
                    } else {
                        if matches!(
                            operation,
                            crate::magit::workflows::Operation::SnapshotBoth
                                | crate::magit::workflows::Operation::SnapshotIndex
                                | crate::magit::workflows::Operation::SnapshotWorktree
                        ) {
                            let result = repo.save_stash(operation, "", &stash_args);
                            return Ok(Outcome::Saved(repo, result));
                        }
                        if operation == crate::magit::workflows::Operation::Amend {
                            use crate::magit::commit::{AskToStage, CommitReady, Op as C};
                            let mut ext_args = commit_args.clone();
                            match repo.commit_ready(&ext_args, false)? {
                                CommitReady::Ready => {}
                                CommitReady::RebaseContinue => {
                                    return Ok(Outcome::Ask(
                                        repo,
                                        Question::Commit(C::RebaseContinue),
                                        vec![String::new()],
                                        vec!["Nothing staged.  Continue in-progress rebase? (y or n) ".into()],
                                    ));
                                }
                                CommitReady::MergeUnstaged => {
                                    return Ok(Outcome::Ask(
                                        repo,
                                        Question::Commit(C::DraftMergeUnstaged {
                                            extend: true,
                                            reuse: None,
                                            reedit: None,
                                        }),
                                        vec![String::new()],
                                        vec!["Proceed with merge despite unstaged changes? (y or n) ".into()],
                                    ));
                                }
                                CommitReady::NeedStageAll => {
                                    match crate::magit::commit::ask_to_stage() {
                                        AskToStage::Never => return Err("Nothing staged".into()),
                                        AskToStage::Stage => ext_args.push("--all".into()),
                                        AskToStage::Ask | AskToStage::Verbose => {
                                            return Ok(Outcome::Ask(
                                                repo,
                                                Question::Commit(C::ExtendStageAll),
                                                vec![String::new()],
                                                vec!["Nothing staged.  Commit all uncommitted changes? (y or n) ".into()],
                                            ));
                                        }
                                    }
                                }
                            }
                            if let Some(q) = repo.amend_published_confirm("HEAD") {
                                return Ok(Outcome::Ask(
                                    repo,
                                    Question::Commit(C::ExtendPublished),
                                    if ext_args.iter().any(|a| a == "--all") {
                                        vec!["--all".into()]
                                    } else {
                                        vec![]
                                    },
                                    vec![q],
                                ));
                            }
                            let mut inv = repo.operation(operation, "")?;
                            inv.args.extend(ext_args.into_iter().map(OsString::from));
                            // magit-commit-extend-override-date nil: keep the date.
                            if !crate::magit::options::flag(
                                "magit-commit-extend-override-date",
                                true,
                            ) {
                                inv.env.extend(keep_committer_date(&repo));
                            }
                            return Ok(Outcome::Git(inv));
                        }
                        let inv = repo.operation(operation, "")?;
                        Ok(Outcome::Git(inv))
                    }
                }
                Action::Commit => {
                    use crate::magit::commit::{AskToStage, CommitReady, Op as C};
                    // magit-commit-assert runs for BOTH --reuse-message (-C) and drafts!
                    let mut rest = commit_args.clone();
                    match repo.commit_ready(&rest, false)? {
                        CommitReady::Ready => {}
                        CommitReady::RebaseContinue => {
                            return Ok(Outcome::Ask(
                                repo,
                                Question::Commit(C::RebaseContinue),
                                vec![String::new()],
                                vec!["Nothing staged.  Continue in-progress rebase? (y or n) ".into()],
                            ));
                        }
                        CommitReady::MergeUnstaged => {
                            return Ok(Outcome::Ask(
                                repo,
                                Question::Commit(C::DraftMergeUnstaged {
                                    extend: false,
                                    reuse,
                                    reedit,
                                }),
                                vec![String::new()],
                                vec!["Proceed with merge despite unstaged changes? (y or n) ".into()],
                            ));
                        }
                        CommitReady::NeedStageAll => match crate::magit::commit::ask_to_stage() {
                            AskToStage::Never => return Err("Nothing staged".into()),
                            AskToStage::Stage => rest.push("--all".into()),
                            AskToStage::Ask | AskToStage::Verbose => {
                                return Ok(Outcome::Ask(
                                    repo,
                                    Question::Commit(C::DraftAll { reuse, reedit }),
                                    vec![String::new()],
                                    vec!["Nothing staged.  Commit all uncommitted changes? (y or n) ".into()],
                                ));
                            }
                        },
                    }
                    finish_commit_create(repo, rest, reuse, reedit)
                }
                Action::AmendDraft | Action::RewordDraft => {
                    if let Some(q) = repo.amend_published_confirm("HEAD") {
                        let op = if action == Action::AmendDraft {
                            crate::magit::commit::Op::AmendPublished
                        } else {
                            crate::magit::commit::Op::RewordPublished
                        };
                        return Ok(Outcome::Ask(
                            repo,
                            Question::Commit(op),
                            vec![String::new()],
                            vec![q],
                        ));
                    }
                    let head =
                        String::from_utf8_lossy(&repo.read(&["rev-parse", "--verify", "HEAD"])?)
                            .trim()
                            .to_owned();
                    let message = repo.read(&["log", "-1", "--format=%B", &head])?;
                    let mode = if action == Action::AmendDraft {
                        crate::magit::CommitMode::Amend(head)
                    } else {
                        crate::magit::CommitMode::Reword(head)
                    };
                    Ok(Outcome::Draft(repo, mode, message, commit_args))
                }
                Action::Branches => {
                    let names = repo.checkout_choices(checkout_at_point.as_deref());
                    Ok(Outcome::Branches(repo, names))
                }
                Action::Net(op) => {
                    let (prompts, defaults) = repo.network_prompts_with(op, &net_ctx)?;
                    if prompts.is_empty() {
                        Ok(Outcome::Git(repo.network_with(op, &[], &net_args, prefix)?))
                    } else {
                        Ok(Outcome::Ask(
                            repo,
                            Question::Net(op, net_args, prefix),
                            defaults,
                            prompts,
                        ))
                    }
                }
                _ => Err("unsupported Git action".into()),
            }
        });
    }
    pub fn tick_magit(&mut self) -> bool {
        if !self
            .magit_job
            .as_ref()
            .is_some_and(|j| j.work.is_finished())
        {
            return false;
        }
        let job = self.magit_job.take().expect("finished job");
        let result = job
            .work
            .join()
            .unwrap_or_else(|_| Err("Git worker failed".into()));
        self.refresh_gutters();
        // Saved mutations have already run: unlike stale read/draft requests,
        // their completion and errors must survive a buffer switch.
        let same_slot = self.cur == job.slot && self.clock == job.clock;
        if !same_slot
            && !matches!(
                result,
                Ok(Outcome::Saved(..)
                    | Outcome::ConfiguredGit(_)
                    | Outcome::NoticeView(..)
                    | Outcome::RefreshNotice(..)
                    | Outcome::ErrorView(..))
            )
        {
            self.ed.magit_reopen_menu = None;
            return false;
        }
        match result {
            Err(e) => {
                self.pending_add_log = None;
                if let Some(m) = self.ed.magit_reopen_menu.take() {
                    crate::magit::reset_menu_oneshot(&mut self.ed, m);
                }
                self.ed.magit_branch_scope = None;
                self.ed.magit_branch_scope_ready = false;
                self.ed.magit_remote_scope = None;
                self.ed.magit_remote_scope_ready = false;
                self.ed.set_err(e);
            }
            Ok(Outcome::View(view, selected, fallback)) => {
                self.install_magit(*view, selected, fallback)
            }
            Ok(Outcome::RefreshNotice(view, message, selected, fallback)) => {
                if same_slot {
                    self.install_magit(*view, selected, fallback);
                }
                if !crate::magit::options::strings("magit-no-message", &[])
                    .iter()
                    .any(|p| message.starts_with(p))
                {
                    self.ed.set_msg(message);
                }
            }
            Ok(Outcome::NoticeView(view, message, selected, fallback)) => {
                let repo = view.repo.clone();
                let refresh_status =
                    crate::magit::options::flag("magit-refresh-status-buffer", true);
                for ed in self.editors_mut() {
                    if let Some(v) = &mut ed.magit
                        && v.repo == repo
                        && (refresh_status || v.kind != Kind::Status)
                    {
                        v.dirty = true;
                    }
                }
                if same_slot {
                    self.install_magit(*view, selected, fallback);
                }
                self.refresh_gutters();
                if self.auto_revert {
                    self.auto_revert_buffers(&repo.root);
                }
                if self.wip_mode
                    && let Err(e) = repo.wip_commit("wip-save tracked files after Git")
                    && !e.contains("No commit")
                {
                    self.ed.set_err(format!("magit-wip: {e}"));
                }
                if !crate::magit::options::strings("magit-no-message", &[])
                    .iter()
                    .any(|p| message.starts_with(p))
                {
                    self.ed.set_msg(message);
                }
            }
            Ok(Outcome::ErrorView(view, error, selected, fallback)) => {
                let repo = view.repo.clone();
                let refresh_status =
                    crate::magit::options::flag("magit-refresh-status-buffer", true);
                for ed in self.editors_mut() {
                    if let Some(v) = &mut ed.magit
                        && v.repo == repo
                        && (refresh_status || v.kind != Kind::Status)
                    {
                        v.dirty = true;
                    }
                }
                if same_slot {
                    self.install_magit(*view, selected, fallback);
                }
                self.refresh_gutters();
                if self.auto_revert {
                    self.auto_revert_buffers(&repo.root);
                }
                self.ed.set_err(error);
            }
            Ok(Outcome::Prompt(repo, operation, args)) => {
                if self.ed.magit_input_generation != job.input_generation
                    || self.ed.mode != Mode::Normal
                {
                    self.ed.set_msg("Git prompt cancelled");
                    return true;
                }
                crate::magit::prompt(
                    &mut self.ed,
                    crate::magit::Prompt::Workflow(repo, operation, args),
                );
            }
            Ok(Outcome::Blame(blame)) => {
                if blame.version != self.ed.buf.version {
                    self.ed.set_msg("Blaming...aborted: buffer changed");
                    return true;
                }
                // magit-blame-read-only, except for echo.
                // magit-blame-read-only (echo mode never locks the buffer).
                self.ed.readonly = blame.was_readonly
                    || (!blame.echo()
                        && crate::magit::options::flag("magit-blame-read-only", true));
                self.ed.blame = Some(*blame);
                self.ed.set_msg("Blaming...done");
            }
            Ok(Outcome::Moved(repo, result, from, to)) => {
                if result.is_ok() {
                    // set-visited-file-name for buffers of the moved file.
                    for ed in self.editors_mut() {
                        // Buffers of the file, or inside a renamed directory.
                        if let Some(rest) = ed
                            .path
                            .as_deref()
                            .and_then(canonical_file)
                            .and_then(|p| p.strip_prefix(&from).ok().map(Path::to_path_buf))
                        {
                            ed.path = Some(if rest.as_os_str().is_empty() {
                                to.clone()
                            } else {
                                to.join(rest)
                            });
                        }
                    }
                }
                self.finish_git(
                    GitInvocation {
                        expected_head: None,
                        repo,
                        args: vec![],
                        input: None,
                        draft: None,
                        draft_stamp: None,
                        editor: false,
                        env: vec![],
                        after: None,
                    },
                    result,
                );
            }
            Ok(Outcome::VisitFile(path, line)) => self.open_pick(
                path,
                Some(Goto {
                    line,
                    col: 0,
                    pattern: None,
                }),
            ),
            Ok(Outcome::Blob(blob, bytes, line, message, then)) => {
                self.install_blob(blob, &bytes, line);
                if let Some(message) = message {
                    self.ed.set_msg(message);
                }
                if let Some(kind) = then {
                    self.magit_action(Action::Blame(kind));
                }
            }
            Ok(Outcome::Shell(cmd)) => {
                self.pending_shell = Some(cmd);
            }
            Ok(Outcome::Message(msg)) => {
                self.ed.set_msg(msg);
            }
            Ok(Outcome::ConfigureBranch(repo, branch)) => {
                self.ed.magit_branch_scope = Some(branch);
                self.ed.magit_branch_scope_ready = true;
                self.ed.magit_config_labels =
                    repo.live_branch_config_labels('c', self.ed.magit_branch_scope.as_deref());
                let (desc, hidden) = repo.net_menu_state('c');
                self.ed.magit_net_desc = desc;
                self.ed.magit_net_hidden = hidden;
                crate::magit::open_menu(&mut self.ed, 'c');
                self.ed.magit_menu_fresh = false;
            }
            Ok(Outcome::ConfigureRemote(repo, remote)) => {
                self.ed.magit_remote_scope = Some(remote);
                self.ed.magit_remote_scope_ready = true;
                self.ed.magit_config_labels =
                    repo.live_remote_config_labels('e', self.ed.magit_remote_scope.as_deref());
                let (desc, hidden) = repo.net_menu_state('e');
                self.ed.magit_net_desc = desc;
                self.ed.magit_net_hidden = hidden;
                crate::magit::open_menu(&mut self.ed, 'e');
                self.ed.magit_menu_fresh = false;
            }
            Ok(Outcome::Answer(repo, question, answers, defaults)) => {
                self.magit_action(Action::Answered(repo, question, answers, defaults));
            }
            Ok(Outcome::Copy(text, message)) => {
                crate::vim::ops::set_reg(
                    &mut self.ed,
                    crate::editor::Register {
                        text,
                        linewise: false,
                        block: false,
                    },
                );
                self.ed.set_msg(message);
            }
            Ok(Outcome::Done(repo, message)) => {
                let reopen = self.ed.magit_reopen_menu.take();
                let reopen_state = reopen.map(|m| {
                    if m == 'N' {
                        let (desc, hidden, labels) = repo.notes_menu_state();
                        (labels, desc, hidden)
                    } else {
                        let labels = if matches!(m, 'O' | 'e') {
                            repo.live_remote_config_labels(m, self.ed.magit_remote_scope.as_deref())
                        } else {
                            repo.live_branch_config_labels(m, self.ed.magit_branch_scope.as_deref())
                        };
                        let (desc, hidden) = repo.net_menu_state(m);
                        (labels, desc, hidden)
                    }
                });
                let silenced = crate::magit::options::strings("magit-no-message", &[])
                    .iter()
                    .any(|p| message.starts_with(p.as_str()));
                let refresh_notice = (!silenced && reopen.is_none()).then(|| message.clone());
                self.finish_git_with(
                    GitInvocation {
                        expected_head: None,
                        repo,
                        args: vec![],
                        input: None,
                        draft: None,
                        draft_stamp: None,
                        editor: false,
                        env: vec![],
                        after: None,
                    },
                    Ok(()),
                    refresh_notice,
                    reopen.is_some(),
                );
                if let (Some(m), Some((labels, desc, hidden))) = (reopen, reopen_state) {
                    let am = crate::magit::arg_menu(m);
                    let active_args = crate::magit::menu_arguments(&self.ed, am);
                    self.ed.magit_config_labels = labels;
                    self.ed.magit_net_desc = desc;
                    self.ed.magit_net_hidden = hidden;
                    crate::magit::open_menu(&mut self.ed, m);
                    crate::magit::set_menu_arguments(&mut self.ed, am, &active_args);
                    crate::pick::magit_menu(&mut self.ed, m);
                    self.ed.magit_menu_fresh = false;
                }
                if !silenced && (self.ed.magit.is_none() || reopen.is_some()) {
                    self.ed.set_msg(message);
                }
            }
            Ok(Outcome::Todo(plan)) => {
                self.open_pick(plan.todo.clone(), None);
                // Only the todo buffer itself gets the plan (a swap prompt may
                // have left another buffer current).
                let opened = self
                    .ed
                    .path
                    .as_deref()
                    .is_some_and(|p| swap::canonical(p) == swap::canonical(&plan.todo));
                if !opened {
                    self.ed.set_err("Could not open the rebase todo list");
                    return true;
                }
                let formatted =
                    crate::magit::rebase::format_todo_instructions(&plan.repo, &self.ed.buf.text());
                if formatted != self.ed.buf.text() {
                    crate::magit::message::replace_text(&mut self.ed, &formatted);
                    self.ed.buf.modified = false;
                }
                self.ed.rebase_todo = Some(plan);
                self.ed.set_msg(
                    "Rebase todo: p r e s f d set action  x exec  M-j/M-k move  ZZ/C-c C-c run  ZQ/C-c C-k cancel",
                );
            }
            Ok(Outcome::InitConfirm(dir, question)) => {
                if self.ed.magit_input_generation != job.input_generation
                    || self.ed.mode != Mode::Normal
                {
                    self.ed.set_msg("Git prompt cancelled");
                    return true;
                }
                crate::magit::prompt(
                    &mut self.ed,
                    crate::magit::Prompt::InitConfirm(dir, question),
                );
            }
            Ok(Outcome::Ask(repo, question, args, prompts)) => {
                if self.ed.magit_input_generation != job.input_generation
                    || self.ed.mode != Mode::Normal
                {
                    self.pending_add_log = None;
                    if let Some(m) = self.ed.magit_reopen_menu.take() {
                        crate::magit::reset_menu_oneshot(&mut self.ed, m);
                    }
                    self.ed.magit_branch_scope = None;
                    self.ed.magit_branch_scope_ready = false;
                    self.ed.magit_remote_scope = None;
                    self.ed.magit_remote_scope_ready = false;
                    self.ed.set_msg("Git prompt cancelled");
                    return true;
                }
                if matches!(
                    question,
                    Question::Commit(
                        crate::magit::commit::Op::DraftAll { .. }
                            | crate::magit::commit::Op::ExtendStageAll
                    )
                ) && crate::magit::commit::ask_to_stage()
                    == crate::magit::commit::AskToStage::Verbose
                {
                    self.open_unstaged_diff_split(&repo);
                }
                crate::magit::prompt(
                    &mut self.ed,
                    crate::magit::Prompt::Ask(repo, question, args, prompts, vec![]),
                );
            }
            Ok(Outcome::Draft(repo, mode, message, args)) => {
                if self.ed.magit_input_generation != job.input_generation
                    || self.ed.mode != Mode::Normal
                {
                    self.pending_add_log = None;
                    self.ed.set_msg("Git draft request cancelled");
                    return true;
                }
                let mut h = std::collections::hash_map::DefaultHasher::new();
                repo.root.hash(&mut h);
                let mut dir = self
                    .swap_dir
                    .with_file_name("magit")
                    .join(format!("{:016x}", h.finish()));
                if let Some(target) = mode.target() {
                    dir = dir
                        .join(if matches!(mode, crate::magit::CommitMode::Amend(_)) {
                            "amend"
                        } else {
                            "reword"
                        })
                        .join(target);
                }
                if let Err(e) = std::fs::create_dir_all(&dir) {
                    self.pending_add_log = None;
                    self.ed.set_err(e.to_string());
                    return true;
                }
                let path = dir.join("COMMIT_EDITMSG");
                // A merge/squash message or HEAD amend/reword message seeds the draft
                // only when the draft is blank on disk and not open with unsaved text:
                // the user's words win (compare canonical paths).
                let canonical = swap::canonical(&path);
                let open_with_text = self.editors_mut().any(|ed| {
                    ed.path
                        .as_deref()
                        .is_some_and(|p| swap::canonical(p) == canonical)
                        && (ed.buf.modified || !ed.buf.text().trim().is_empty())
                });
                let blank_draft = !open_with_text
                    && std::fs::read(&path).map_or(true, |b| b.iter().all(u8::is_ascii_whitespace));
                let seed = match mode.target() {
                    Some(_) => blank_draft,
                    None => !message.is_empty() && blank_draft,
                };
                if seed && let Err(error) = fileio::write(&path, &message, None, true) {
                    self.pending_add_log = None;
                    self.ed.set_err(error);
                    return true;
                }
                self.magit_drafts
                    .insert(canonical, (repo.clone(), mode.clone(), args.clone()));
                self.open_pick(path.clone(), None);
                if seed && self.ed.buf.text().trim().is_empty() && !message.is_empty() {
                    crate::magit::message::replace_text(
                        &mut self.ed,
                        &String::from_utf8_lossy(&message),
                    );
                    self.ed.buf.modified = false;
                    self.stamp = fileio::load(&path).ok().and_then(|l| l.stamp);
                }
                self.attach_commit_repo();
                if crate::magit::options::flag("magit-commit-show-diff", true) {
                    self.open_commit_diff_split(&repo, &mode, &args);
                }
                if let Some((file, defun)) = self.pending_add_log.take() {
                    let cc = crate::magit::message::comment_char(Some(&repo));
                    let (text, line) = crate::magit::message::add_log_insert_with(
                        &self.ed.buf.text(),
                        &file,
                        defun.as_deref(),
                        cc,
                    );
                    crate::magit::message::replace_text(&mut self.ed, &text);
                    let len = self.ed.buf.line(line).len();
                    self.ed.set_cursor(line, len);
                    return true;
                }
                self.ed.set_msg(match mode {
                    crate::magit::CommitMode::New => {
                        "Commit draft: :w save; Space m c c commit staged changes"
                    }
                    crate::magit::CommitMode::Amend(_) => {
                        "Amend draft: :w save; Space m c c amend staged changes and message"
                    }
                    crate::magit::CommitMode::Reword(_) => {
                        "Reword draft: :w save; Space m c c replace message, keep HEAD tree"
                    }
                });
            }
            Ok(Outcome::Branches(repo, names)) => {
                self.magit_picker_repo = Some(repo);
                crate::pick::branches(&mut self.ed, names);
            }
            Ok(Outcome::Git(inv) | Outcome::ConfiguredGit(inv)) => {
                self.pending_add_log = None;
                if let Some(m) = self.ed.magit_reopen_menu.take() {
                    crate::magit::reset_menu_oneshot(&mut self.ed, m);
                }
                self.pending_git = Some(inv);
            }
            Ok(Outcome::Saved(repo, result)) => {
                if result.is_err()
                    && let Some(m) = self.ed.magit_reopen_menu.take()
                {
                    crate::magit::reset_menu_oneshot(&mut self.ed, m);
                }
                self.finish_git(
                    GitInvocation {
                        expected_head: None,
                        repo,
                        args: vec![],
                        input: None,
                        draft: None,
                        draft_stamp: None,
                        editor: false,
                        env: vec![],
                        after: None,
                    },
                    result,
                );
            }
        }
        true
    }
    /// Whether `path` matches `git-commit-filename-regexp` or `git-rebase-todo`
    /// (excluded from recentf/save-place).
    pub(super) fn is_git_commit_path(path: &Path) -> bool {
        const NAMES: [&str; 11] = [
            "COMMIT_EDITMSG",
            "MERGE_MSG",
            "MSG",
            "TAG_EDITMSG",
            "PULLREQ_EDITMSG",
            "MERGEREQ_EDITMSG",
            "SQUASH_MSG",
            "NOTES_EDITMSG",
            "EDIT_DESCRIPTION",
            "BRANCH_DESCRIPTION",
            "git-rebase-todo",
        ];
        path.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| NAMES.contains(&n))
    }
    /// Attach `git-rebase-mode` automatically when opening `git-rebase-todo`
    /// (e.g. `GIT_SEQUENCE_EDITOR=fred` or `git rebase --edit-todo`).
    pub(super) fn attach_git_rebase_mode(&mut self) {
        let Some(path) = self.ed.path.clone() else {
            return;
        };
        if self.ed.rebase_todo.is_some() {
            return;
        }
        let is_todo = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == "git-rebase-todo");
        if !is_todo {
            return;
        }
        let worktree = path
            .ancestors()
            .find(|d| d.file_name().is_some_and(|n| n == ".git"))
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| path.parent().map(Path::to_path_buf))
            .or_else(|| std::env::current_dir().ok());
        if let Some(repo) = worktree.and_then(|d| Repo::discover(&d).ok()).or_else(|| {
            std::env::current_dir()
                .ok()
                .and_then(|d| Repo::discover(&d).ok())
        }) {
            let formatted =
                crate::magit::rebase::format_todo_instructions(&repo, &self.ed.buf.text());
            if formatted != self.ed.buf.text() {
                crate::magit::message::replace_text(&mut self.ed, &formatted);
                self.ed.buf.modified = false;
            }
            self.ed.rebase_todo = Some(crate::magit::rebase::Plan::external(repo, path));
        }
    }
    /// Whether `path` belongs to Fred's internal commit draft storage (canonicalized).
    fn is_own_draft(&self, path: &Path) -> bool {
        let canon = swap::canonical(path);
        let magit_dir = swap::canonical(&self.swap_dir.with_file_name("magit"));
        self.magit_drafts.contains_key(&canon) || canon.starts_with(&magit_dir)
    }
    /// Open or refresh a split diff view while keeping focus in the active window.
    fn show_diff_in_side_window(
        &mut self,
        view: crate::magit::View,
        selected: Option<RowAction>,
        fallback: usize,
    ) {
        let draft_win = self.active;
        let target_win = self
            .commit_diff_win
            .filter(|id| *id != draft_win && self.windows.iter().any(|w| w.id == *id));
        if let Some(wid) = target_win {
            self.focus(wid);
            self.install_magit(view, selected, fallback);
            self.focus(draft_win);
            return;
        }
        let inhibit_same =
            crate::magit::options::flag("magit-commit-diff-inhibit-same-window", false);
        if self.windows.len() > 1
            && !inhibit_same
            && let Some(wid) = self
                .windows
                .iter()
                .find(|w| w.id != draft_win)
                .map(|w| w.id)
        {
            self.focus(wid);
            self.install_magit(view, selected, fallback);
            self.focus(draft_win);
            return;
        }
        let id = self.next_win_id;
        let n = (self.area.width / 2).max(20);
        if self.tree.split_right(self.area, id, n).is_ok() {
            self.next_win_id += 1;
            let mut w = self.win().clone();
            w.id = id;
            w.tabs = vec![w.buf];
            w.preview = None;
            w.prev = None;
            w.stand_in = Some(w.buf);
            self.windows.push(w);
            self.focus(id);
            self.install_magit(view, selected, fallback);
            self.commit_diff_win = Some(id);
            self.focus(draft_win);
        }
    }
    /// Open unstaged diff in a side split for `magit-commit-ask-to-stage = "verbose"`.
    fn open_unstaged_diff_split(&mut self, repo: &Repo) {
        let mut diff_args = self.direct_menu_args(repo, 'd');
        diff_args.retain(|a| !a.starts_with("-- "));
        let Ok(Outcome::View(view, selected, fallback)) = diff_view(
            repo.clone(),
            crate::magit::diff::Target::Unstaged,
            diff_args,
            self.cur,
        ) else {
            return;
        };
        self.show_diff_in_side_window(*view, selected, fallback);
    }
    /// Open or refresh the side split diff window for `magit-commit-show-diff`, keeping focus in the draft.
    fn open_commit_diff_split(
        &mut self,
        repo: &Repo,
        mode: &crate::magit::CommitMode,
        commit_args: &[String],
    ) {
        use crate::magit::diff::Target;
        let empty_tree = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
        let has_head = repo.read(&["rev-parse", "--verify", "-q", "HEAD"]).is_ok();
        let parent = repo.read(&["rev-parse", "--verify", "-q", "HEAD^"]).is_ok();
        let base = if parent { "HEAD^" } else { empty_tree };
        let all = commit_args.iter().any(|a| a == "--all");
        let mut diff_args = self.direct_menu_args(repo, 'd');
        diff_args.retain(|a| !a.starts_with("-- "));
        let target = match mode {
            crate::magit::CommitMode::Reword(_) => Target::Range(format!("{base}..HEAD")),
            crate::magit::CommitMode::Amend(_) if all => Target::Range(base.into()),
            crate::magit::CommitMode::Amend(_) => {
                diff_args.push("--cached".into());
                Target::Range(base.into())
            }
            crate::magit::CommitMode::New if all && has_head => Target::Range("HEAD".into()),
            crate::magit::CommitMode::New => Target::Staged,
        };
        let Ok(Outcome::View(view, selected, fallback)) =
            diff_view(repo.clone(), target, diff_args, self.cur)
        else {
            return;
        };
        self.show_diff_in_side_window(*view, selected, fallback);
    }
    fn close_commit_diff_win(&mut self) {
        if let Some(wid) = self.commit_diff_win.take()
            && self.windows.len() > 1
            && self.windows.iter().any(|w| w.id == wid)
        {
            let _ = self.close_window(wid);
        }
    }
    /// global-git-commit-mode: a message file Git asked Fred to edit
    /// (git-commit-filename-regexp) gets the commit draft keys; finishing it
    /// (Space m c c / C-c C-c) saves and quits, as with-editor-finish.
    pub(super) fn attach_git_commit_mode(&mut self) {
        let Some(path) = self.ed.path.clone() else {
            return;
        };
        let named = Self::is_git_commit_path(&path);
        // Fred's own drafts (also after a restart) live in its state directory.
        let own = self.is_own_draft(&path);
        let enabled = self
            .global_git_commit_mode
            .unwrap_or_else(|| crate::magit::options::flag("global-git-commit-mode", true));
        if !named || own || self.ed.commit_repo.is_some() || !enabled {
            return;
        }
        // Linked worktrees store a `gitdir` file beside `COMMIT_EDITMSG` pointing back
        // to the worktree's `.git` file; otherwise prefer CWD when its git-dir owns `path`,
        // falling back to `.git`'s parent or `path`'s parent.
        let canon_path = swap::canonical(&path);
        let linked_worktree = path
            .parent()
            .and_then(|d| std::fs::read_to_string(d.join("gitdir")).ok())
            .map(|s| PathBuf::from(s.trim()))
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .and_then(|d| Repo::discover(&d).ok());
        let cwd_matching = std::env::current_dir()
            .ok()
            .and_then(|d| Repo::discover(&d).ok())
            .filter(|r| {
                r.read(&["rev-parse", "--git-dir"])
                    .ok()
                    .map(|o| {
                        let gd = PathBuf::from(String::from_utf8_lossy(&o).trim());
                        let full = if gd.is_absolute() {
                            gd
                        } else {
                            r.root.join(gd)
                        };
                        swap::canonical(&full)
                    })
                    .is_some_and(|gd| canon_path.starts_with(&gd))
            });
        let ancestor_worktree = path
            .ancestors()
            .find(|d| d.file_name().is_some_and(|n| n == ".git"))
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| path.parent().map(Path::to_path_buf))
            .and_then(|d| Repo::discover(&d).ok());
        let fallback_cwd = std::env::current_dir()
            .ok()
            .and_then(|d| Repo::discover(&d).ok());
        if let Some(repo) = linked_worktree
            .or(cwd_matching)
            .or(ancestor_worktree)
            .or(fallback_cwd)
        {
            self.ed.commit_comment_char = crate::magit::message::comment_char(Some(&repo));
            self.ed.commit_repo = Some(repo);
            self.ed.commit_external = true;
            self.ed.commit_mode = crate::magit::CommitMode::New;
            self.ed.commit_args = vec![];
        }
    }
    pub(super) fn attach_commit_repo(&mut self) {
        if let Some((repo, mode, args)) = self
            .ed
            .path
            .as_ref()
            .and_then(|p| self.magit_drafts.get(&swap::canonical(p)))
            .cloned()
        {
            self.ed.commit_comment_char = crate::magit::message::comment_char(Some(&repo));
            self.ed.commit_repo = Some(repo);
            self.ed.commit_external = false;
            self.ed.commit_mode = mode;
            self.ed.commit_args = args;
            crate::magit::sync_commit_options(&mut self.ed);
        }
    }
    /// Worker closures for blob-mode commands, resolved against this buffer.
    #[allow(clippy::type_complexity)]
    fn blob_action(
        &mut self,
        action: &Action,
    ) -> Option<Box<dyn FnOnce(usize) -> Result<Outcome, String> + Send>> {
        use crate::magit::blob::WORKTREE;
        let from = self.magit_from();
        let current = self.ed.blob.clone();
        let path = self.ed.path.clone().filter(|_| {
            current.is_none()
                && self.ed.magit.is_none()
                && self.ed.dired.is_none()
                && self.ed.commit_repo.is_none()
        });
        // The visited blob, or the worktree file of a file buffer.
        let here = move || -> Result<(Repo, String, PathBuf), String> {
            match (&current, &path) {
                (Some(b), _) => Ok((b.repo.clone(), b.rev.clone(), b.file.clone())),
                (None, Some(p)) => {
                    let repo = Repo::discover(p)?;
                    let file = repo_relative(&repo, p)?;
                    Ok((repo, WORKTREE.into(), file))
                }
                _ => Err("Buffer isn't visiting a file or blob".into()),
            }
        };
        Some(match action.clone() {
            Action::FindFile => Box::new(move |_| {
                let (repo, rev, file) = match here() {
                    Ok((repo, rev, file)) => (repo, rev, file.to_string_lossy().into_owned()),
                    Err(_) => (Repo::discover(&from)?, String::new(), String::new()),
                };
                let rev = if rev.is_empty() || rev == WORKTREE {
                    "HEAD".into()
                } else {
                    rev
                };
                Ok(Outcome::Ask(
                    repo,
                    Question::FindFile,
                    vec![rev.clone(), file.clone()],
                    vec![
                        format!("Find file from revision (default {rev}): "),
                        format!("Find file (default {file}): "),
                    ],
                ))
            }),
            Action::BlobVisit(rev, file) => Box::new(move |line| {
                let repo = here().map(|h| h.0).or_else(|_| Repo::discover(&from))?;
                blob_outcome(repo, rev, file, line, None, None)
            }),
            // magit-blame-visit-other-file goes to the chunk's orig-line.
            Action::BlobVisitBlame(rev, file, kind, line) => Box::new(move |_| {
                let repo = here().map(|h| h.0).or_else(|_| Repo::discover(&from))?;
                let rev = repo.blob_rev(&rev)?;
                blob_outcome(repo, rev, file, line, None, Some(kind))
            }),
            Action::BlobPrevious | Action::BlobNext => {
                let previous = *action == Action::BlobPrevious;
                Box::new(move |line| {
                    let (repo, rev, file) = here()?;
                    let next = if previous {
                        repo.blob_ancestor(&rev, &file)
                            .ok_or("You have reached the beginning of time")?
                    } else {
                        repo.blob_successor(&rev, &file)
                            .ok_or("You have reached the end of time")?
                    };
                    // magit-blob-visit: report the commit being shown.
                    let message = (!next.0.starts_with('{'))
                        .then(|| {
                            repo.read(&["log", "-1", "--format=%s (%cr)", &next.0, "--"])
                                .ok()
                                .map(|o| label(Path::new(String::from_utf8_lossy(&o).trim())))
                        })
                        .flatten();
                    let mapped = crate::magit::blob::restore_line(
                        &repo, &rev, &file, &next.0, &next.1, line,
                    );
                    blob_outcome(repo, next.0, next.1, mapped, message, None)
                })
            }
            Action::BlobVisitFile => {
                let blob = self.ed.blob.clone();
                Box::new(move |line| match blob {
                    Some(b) => {
                        let mapped = crate::magit::blob::restore_line(
                            &b.repo,
                            &b.rev,
                            &b.file,
                            crate::magit::blob::WORKTREE,
                            &b.file,
                            line,
                        );
                        Ok(Outcome::VisitFile(b.repo.root.join(b.file), mapped))
                    }
                    None => Err("Not visiting a blob".into()),
                })
            }
            _ => return None,
        })
    }
    /// The visited file (not a blob) for file-dispatch commands.
    /// Apply or reverse the hunk (or file) at LINE of this diff, commit or
    /// stash buffer, from Git's raw output (display text is escaped).
    fn apply_diff(&mut self, how: PatchUse, line: usize) {
        self.apply_diff_inner(how, line, None);
    }
    fn apply_diff_region(&mut self, how: PatchUse, lo: usize, hi: usize) {
        self.apply_diff_inner(how, lo, Some(hi));
    }
    fn apply_diff_inner(&mut self, how: PatchUse, lo: usize, hi: Option<usize>) {
        let Some(view) = self.ed.magit.as_deref().cloned() else {
            return;
        };
        let origin = self.cur;
        let reverse = matches!(
            how,
            PatchUse::Reverse
                | PatchUse::ReverseIndex
                | PatchUse::DiscardUnstaged
                | PatchUse::DiscardStaged
        );
        self.start_magit(move || {
            let repo = view.repo.clone();
            let patch = match hi {
                Some(hi) => diff_patch_region(&view, lo, hi, reverse)?,
                None => diff_patch_at(&view, lo)?,
            };
            let arg_slice: &[String] = match &view.kind {
                Kind::Diff(_, args) | Kind::StashPatch(_, args) => args,
                Kind::Patch(_) => &view.patch_args,
                _ => &[],
            };
            let zero_context = arg_slice.iter().any(|a| a == "-U0" || a == "--unified=0")
                || (!arg_slice
                    .iter()
                    .any(|a| a.starts_with("-U") || a.starts_with("--unified="))
                    && repo
                        .read(&["config", "--get", "diff.context"])
                        .ok()
                        .and_then(|o| String::from_utf8_lossy(&o).trim().parse::<usize>().ok())
                        == Some(0));
            let base_argv = |extra: &[&str]| -> Vec<OsString> {
                let mut argv: Vec<OsString> = vec![
                    "apply".into(),
                    "--recount".into(),
                    "--whitespace=nowarn".into(),
                ];
                if zero_context {
                    argv.push("--unidiff-zero".into());
                }
                argv.extend(extra.iter().map(Into::into));
                argv
            };
            let run_checked = |extra: &[&str]| -> Result<Vec<u8>, String> {
                let argv = base_argv(extra);
                let mut check = argv.clone();
                check.push("--check".into());
                repo.run(&check, Some(&patch))
                    .and_then(|_| repo.run(&argv, Some(&patch)))
            };
            let r = match how {
                PatchUse::Apply => run_checked(&[]),
                PatchUse::Stage => run_checked(&["--cached"]),
                PatchUse::ReverseIndex => run_checked(&["--reverse", "--cached"]),
                PatchUse::DiscardUnstaged => run_checked(&["--reverse"]),
                PatchUse::DiscardStaged => {
                    // Try --reverse --index first; if the file also has unstaged edits,
                    // reverse in index then best-effort --reject in worktree.
                    match run_checked(&["--reverse", "--index"]) {
                        Ok(o) => Ok(o),
                        Err(_) => {
                            let res = run_checked(&["--reverse", "--cached"])?;
                            let _ = repo.run(&base_argv(&["--reverse", "--reject"]), Some(&patch));
                            Ok(res)
                        }
                    }
                }
                PatchUse::Reverse => {
                    let partial = !crate::magit::options::flag("magit-reverse-atomically", false);
                    if partial {
                        repo.run(&base_argv(&["--reverse", "--reject"]), Some(&patch))
                    } else {
                        run_checked(&["--reverse"])
                    }
                }
            };
            if r.is_ok() {
                match how {
                    PatchUse::Stage => {
                        crate::magit::options::run_hook("magit-post-stage-hook", &repo.root);
                    }
                    PatchUse::ReverseIndex => {
                        crate::magit::options::run_hook("magit-post-unstage-hook", &repo.root);
                    }
                    _ => {}
                }
            }
            let what = if hi.is_some() { " region" } else { "" };
            let next = crate::magit::branch::Next::Done(r.map(|_| match how {
                PatchUse::Apply => format!("Applied{what} to the worktree"),
                PatchUse::Stage => format!("Staged{what}"),
                PatchUse::DiscardUnstaged | PatchUse::DiscardStaged => {
                    format!("Discarded{what}")
                }
                PatchUse::Reverse => format!("Reversed{what} in the worktree"),
                PatchUse::ReverseIndex => format!("Reversed{what} in the index"),
            }));
            Ok(branch_outcome(repo, next, origin))
        });
    }
    fn handle_smerge(&mut self, how: crate::magit::smerge::Keep) {
        if self.ed.magit.is_none() {
            if !crate::magit::smerge::keep(&mut self.ed, how) {
                self.ed.set_err("No conflict here");
            }
            return;
        }
        let Some(view) = self.ed.magit.as_deref() else {
            return;
        };
        let repo = view.repo.clone();
        let target = match view.action_at(self.ed.cur.line) {
            Some(RowAction::Hunk(p, _, _, file_line)) => Some((p, file_line)),
            Some(RowAction::File(p, Section::Conflicts | Section::Unstaged)) => Some((p, 0)),
            _ if matches!(view.kind, Kind::Diff(..)) => {
                let raw = view.raw_text();
                let raw_lines: Vec<&str> = raw.lines().collect();
                view.raw_at(self.ed.cur.line)
                    .and_then(|rl| crate::magit::diff::location(&raw_lines, rl))
                    .map(|loc| (loc.file, loc.line.saturating_sub(1)))
            }
            _ => None,
        };
        let Some((rel, line)) = target else {
            return self.ed.set_err("No conflict at point");
        };
        self.resolve_smerge_file(&repo, &rel, line, how, true);
    }
    /// Try `Keep::Current` on `rel` at `line` without prompting; returns true if
    /// `line` was inside a conflict side and was resolved.
    fn try_smerge_current_in_file(&mut self, repo: &Repo, rel: &Path, line: usize) -> bool {
        let abs = repo.root.join(rel);
        let Ok(content) = std::fs::read_to_string(&abs) else {
            return false;
        };
        let lines: Vec<String> = content.lines().map(str::to_owned).collect();
        if crate::magit::smerge::keep_lines(
            &lines,
            line,
            crate::magit::smerge::Keep::Current,
            false,
        )
        .is_none()
        {
            return false;
        }
        self.resolve_smerge_file(repo, rel, line, crate::magit::smerge::Keep::Current, false);
        true
    }
    fn resolve_smerge_file(
        &mut self,
        repo: &Repo,
        rel: &Path,
        line: usize,
        how: crate::magit::smerge::Keep,
        allow_forward: bool,
    ) {
        let abs = repo.root.join(rel);
        // Never silently overwrite unsaved edits in an open buffer.
        if self.editors_mut().any(|ed| {
            ed.buf.modified && ed.path.as_deref().is_some_and(|p| same_or_inside(p, &abs))
        }) {
            return self
                .ed
                .set_err(format!("Save {} before resolving conflicts", label(rel)));
        }
        let content = match std::fs::read_to_string(&abs) {
            Ok(c) => c,
            Err(e) => return self.ed.set_err(e.to_string()),
        };
        let eol = if content.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let trailing_nl = content.ends_with('\n');
        let mut lines: Vec<String> = content.lines().map(str::to_owned).collect();
        let Some((start, end, replacement)) =
            crate::magit::smerge::keep_lines(&lines, line, how, allow_forward)
        else {
            return self.ed.set_err("No conflict here");
        };
        lines.splice(start..=end, replacement);
        let mut out = lines.join(eol);
        if trailing_nl && !out.is_empty() {
            out.push_str(eol);
        }
        if let Err(e) = std::fs::write(&abs, out) {
            return self.ed.set_err(e.to_string());
        }
        self.auto_revert_buffers(&repo.root);
        self.magit_action(Action::Refresh);
    }
    fn handle_region(&mut self, kind: crate::magit::apply::RegionKind, lo: usize, hi: usize) {
        use crate::magit::apply::{Kind as AK, Op, RegionKind as RK, Thing};
        let Some(view) = self.ed.magit.as_deref().cloned() else {
            return;
        };
        // Diff / Patch / StashPatch Visual region operations.
        if matches!(
            view.kind,
            Kind::Diff(..) | Kind::Patch(_) | Kind::StashPatch(..)
        ) {
            use crate::magit::diff::Target;
            let is_unstaged = matches!(view.kind, Kind::Diff(Target::Unstaged, _));
            let is_staged = matches!(view.kind, Kind::Diff(Target::Staged, _));
            match kind {
                RK::Apply => {
                    if is_unstaged || is_staged {
                        return self.ed.set_err("Change is already in the working tree");
                    }
                    if matches!(view.kind, Kind::Diff(Target::Paths(..), _)) {
                        return self.ed.set_err("Cannot apply a diff between files");
                    }
                    return self.apply_diff_region(PatchUse::Apply, lo, hi);
                }
                RK::Stage => {
                    if is_unstaged {
                        return self.apply_diff_region(PatchUse::Stage, lo, hi);
                    }
                    if is_staged {
                        return self.ed.set_err("Already staged");
                    }
                    return self.ed.set_err("Cannot stage committed changes");
                }
                RK::Discard => {
                    if is_unstaged || is_staged {
                        let side = if is_staged { "staged" } else { "unstaged" };
                        crate::magit::prompt(
                            &mut self.ed,
                            crate::magit::Prompt::Ask(
                                view.repo.clone(),
                                Question::DiscardDiff(lo, Some(hi)),
                                vec![],
                                vec![format!("Discard {side} region? (y or n) ")],
                                vec![],
                            ),
                        );
                        return;
                    }
                    return self.ed.set_err("Cannot discard committed changes");
                }
                RK::Reverse => {
                    if is_unstaged {
                        return self.ed.set_err("Cannot reverse unstaged changes");
                    }
                    if matches!(view.kind, Kind::Diff(Target::Paths(..), _)) {
                        return self.ed.set_err("Cannot apply a diff between files");
                    }
                    crate::magit::prompt(
                        &mut self.ed,
                        crate::magit::Prompt::Ask(
                            view.repo.clone(),
                            Question::ReverseRegion(lo, hi, false),
                            vec![],
                            vec!["Reverse selected region in the worktree? (y or n) ".into()],
                            vec![],
                        ),
                    );
                    return;
                }
                RK::Unstage => {
                    if is_staged {
                        return self.apply_diff_region(PatchUse::ReverseIndex, lo, hi);
                    }
                    if is_unstaged {
                        return self.ed.set_err("Already unstaged");
                    }
                    if !crate::magit::options::flag("magit-unstage-committed", true) {
                        return self.ed.set_err("Cannot unstage committed changes");
                    }
                    if !crate::magit::committed_diff(&view.kind) {
                        return self.ed.set_err("Cannot reverse this change in the index");
                    }
                    crate::magit::prompt(
                        &mut self.ed,
                        crate::magit::Prompt::Ask(
                            view.repo.clone(),
                            Question::ReverseRegion(lo, hi, true),
                            vec![],
                            vec!["Reverse selected region in the index? (y or n) ".into()],
                            vec![],
                        ),
                    );
                    return;
                }
            }
        }
        if view.kind != Kind::Status {
            return self.ed.set_err("Cannot act on this region");
        }
        if kind == RK::Apply {
            return self.ed.set_err("Change is already in the working tree");
        }
        // Inspect Status rows in lo..=hi:
        // 1) All within hunks of the same (file, staged) -> HunkRegion (single hunk) or Hunks (multi-hunk).
        let mut hunk_rows: Vec<(PathBuf, bool, usize, usize)> = vec![]; // (path, staged, hunk_idx, row_idx)
        let mut file_rows: Vec<(PathBuf, Section)> = vec![];
        for row in lo..=hi {
            match view.action_at(row) {
                Some(RowAction::Hunk(p, st, h, _)) => hunk_rows.push((p, st, h, row)),
                Some(RowAction::File(p, s))
                    if !file_rows.iter().any(|(ep, es)| ep == &p && es == &s) =>
                {
                    file_rows.push((p, s));
                }
                _ => {}
            }
        }
        let same_hunk_file = !hunk_rows.is_empty()
            && file_rows.is_empty()
            && hunk_rows
                .iter()
                .all(|(p, st, _, _)| *p == hunk_rows[0].0 && *st == hunk_rows[0].1);
        let origin = self.cur;
        if same_hunk_file {
            let (path, staged) = (hunk_rows[0].0.clone(), hunk_rows[0].1);
            let Some(diff) = view.diffs.get(&(path.clone(), staged)).cloned() else {
                return self.ed.set_err("Refresh the diff first");
            };
            let mut hunks: Vec<usize> = hunk_rows.iter().map(|(_, _, h, _)| *h).collect();
            hunks.sort_unstable();
            hunks.dedup();
            let thing = if hunks.len() == 1 {
                let h = hunks[0];
                // Find the `@@` header row index for this hunk.
                let header_row = (0..view.rows.len()).find(|&r| {
                    view.rows[r].text.starts_with("@@")
                        && matches!(
                            view.rows[r].action,
                            Some(RowAction::Hunk(ref p, st, hi_idx, _))
                                if p == &path && st == staged && hi_idx == h
                        )
                });
                let Some(hdr) = header_row else {
                    return self.ed.set_err("Refresh the diff first");
                };
                let lo_in = lo.saturating_sub(hdr).max(1);
                let hi_in = hi.saturating_sub(hdr).max(lo_in);
                Thing::HunkRegion(diff, h, lo_in, hi_in)
            } else {
                Thing::Hunks(diff, hunks)
            };
            match kind {
                RK::Stage | RK::Unstage => {
                    let want_staged = kind == RK::Unstage;
                    if staged != want_staged {
                        return self.ed.set_err(if want_staged {
                            "Already unstaged"
                        } else {
                            "Already staged"
                        });
                    }
                    let repo = view.repo.clone();
                    let mode: Vec<&'static str> = if want_staged {
                        vec!["--reverse", "--cached"]
                    } else {
                        vec!["--cached"]
                    };
                    let hook = if want_staged {
                        "magit-post-unstage-hook"
                    } else {
                        "magit-post-stage-hook"
                    };
                    let label_msg = if want_staged { "Unstaged" } else { "Staged" };
                    self.start_magit(move || {
                        let res = match thing {
                            Thing::HunkRegion(d, h, l, r) => {
                                repo.apply_hunk_region(&d, h, l, r, &mode)
                            }
                            Thing::Hunks(d, hs) => repo.apply_hunks(&d, &hs, &mode),
                            _ => Err("Invalid region".into()),
                        };
                        if res.is_ok() {
                            crate::magit::options::run_hook(hook, &repo.root);
                        }
                        let next = crate::magit::branch::Next::Done(
                            res.map(|()| format!("{label_msg} region")),
                        );
                        Ok(branch_outcome(repo, next, origin))
                    });
                    return;
                }
                RK::Discard | RK::Reverse => {
                    let op = Op {
                        kind: if kind == RK::Discard {
                            AK::Discard
                        } else {
                            AK::Reverse
                        },
                        thing: Some(thing),
                    };
                    let repo = view.repo.clone();
                    match op.question() {
                        Err(e) => self.ed.set_err(e),
                        Ok(Some(q)) => crate::magit::prompt(
                            &mut self.ed,
                            crate::magit::Prompt::Ask(
                                repo,
                                Question::Apply(op),
                                vec![],
                                vec![q],
                                vec![],
                            ),
                        ),
                        Ok(None) => self.start_magit(move || {
                            let next = repo
                                .apply_step(op, "")
                                .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                            Ok(branch_outcome(repo, next, origin))
                        }),
                    }
                    return;
                }
                RK::Apply => unreachable!(),
            }
        }
        // If selection mixed hunks and file headings, include the hunk files too.
        for (p, st, _, _) in &hunk_rows {
            let s = if *st {
                Section::Staged
            } else {
                Section::Unstaged
            };
            if !file_rows.iter().any(|(ep, es)| ep == p && *es == s) {
                file_rows.push((p.clone(), s));
            }
        }
        // 2) Multiple files in the same section.
        if !file_rows.is_empty() && file_rows.iter().all(|(_, s)| *s == file_rows[0].1) {
            let sec = file_rows[0].1;
            let files: Vec<PathBuf> = file_rows.into_iter().map(|(p, _)| p).collect();
            match kind {
                RK::Stage => {
                    if !matches!(sec, Section::Untracked | Section::Unstaged) {
                        return self.ed.set_err("Already staged");
                    }
                    let repo = view.repo.clone();
                    self.start_magit(move || {
                        for f in &files {
                            repo.stage_file(f)?;
                        }
                        crate::magit::options::run_hook("magit-post-stage-hook", &repo.root);
                        Ok(branch_outcome(
                            repo,
                            crate::magit::branch::Next::Done(Ok(format!(
                                "Staged {} files",
                                files.len()
                            ))),
                            origin,
                        ))
                    });
                    return;
                }
                RK::Unstage => {
                    let targets: Vec<PathBuf> = if sec == Section::Staged {
                        files
                    } else if sec == Section::Unstaged {
                        // magit-unstage-intent on multiple intent-to-add files.
                        files
                            .into_iter()
                            .filter(|p| {
                                view.snapshot
                                    .entries
                                    .iter()
                                    .any(|e| &e.path == p && (e.xy == ".A" || e.xy == " A"))
                            })
                            .collect()
                    } else {
                        vec![]
                    };
                    if targets.is_empty() {
                        return self.ed.set_err("Already unstaged");
                    }
                    let repo = view.repo.clone();
                    self.start_magit(move || {
                        for f in &targets {
                            repo.unstage_file(f)?;
                        }
                        crate::magit::options::run_hook("magit-post-unstage-hook", &repo.root);
                        Ok(branch_outcome(
                            repo,
                            crate::magit::branch::Next::Done(Ok(format!(
                                "Unstaged {} files",
                                targets.len()
                            ))),
                            origin,
                        ))
                    });
                    return;
                }
                RK::Discard | RK::Reverse => {
                    let op = Op {
                        kind: if kind == RK::Discard {
                            AK::Discard
                        } else {
                            AK::Reverse
                        },
                        thing: Some(Thing::Section(sec, files)),
                    };
                    let repo = view.repo.clone();
                    match op.question() {
                        Err(e) => self.ed.set_err(e),
                        Ok(Some(q)) => crate::magit::prompt(
                            &mut self.ed,
                            crate::magit::Prompt::Ask(
                                repo,
                                Question::Apply(op),
                                vec![],
                                vec![q],
                                vec![],
                            ),
                        ),
                        Ok(None) => self.start_magit(move || {
                            let next = repo
                                .apply_step(op, "")
                                .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                            Ok(branch_outcome(repo, next, origin))
                        }),
                    }
                    return;
                }
                RK::Apply => unreachable!(),
            }
        }
        self.ed
            .set_err("Select lines within one hunk or files in one section");
    }
    /// magit-auto-revert-mode: reload unmodified buffers of files under ROOT
    /// that changed on disk (auto-revert-buffer, without its timer).
    fn auto_revert_buffers(&mut self, root: &Path) {
        let origin = self.cur;
        let stale: Vec<usize> = (0..self.bufs.len())
            .filter(|&i| {
                let (ed, stamp) = if i == self.cur {
                    (&self.ed, self.stamp.as_ref())
                } else {
                    match &self.bufs[i] {
                        Some(p) => (&p.ed, p.stamp.as_ref()),
                        None => return false,
                    }
                };
                !ed.buf.modified
                    && ed.magit.is_none()
                    && ed.commit_repo.is_none()
                    && !ed.generated()
                    && ed.path.as_ref().is_some_and(|p| {
                        swap::canonical(p).starts_with(root)
                            && p.is_file()
                            && fileio::changed_on_disk(p, stamp)
                            // magit-auto-revert-tracked-only.
                            && (!crate::magit::options::flag("magit-auto-revert-tracked-only", true)
                                || Repo { root: root.to_path_buf() }
                                    .run(
                                        &[
                                            "ls-files".into(),
                                            "--error-unmatch".into(),
                                            "--".into(),
                                            crate::magit::repo::literal_pathspec(
                                                &swap::canonical(p)
                                                    .strip_prefix(root)
                                                    .map(Path::to_path_buf)
                                                    .unwrap_or_default(),
                                            ),
                                        ],
                                        None,
                                    )
                                    .is_ok())
                    })
            })
            .collect();
        for i in stale {
            self.show(i);
            self.edit(None, false);
        }
        if self.cur != origin {
            self.show(origin);
        }
    }
    /// magit-save-repository-buffers t: ask about each buffer, then run ACTION.
    fn ask_save(&mut self, mut rest: Vec<PathBuf>, action: Box<Action>) {
        if rest.is_empty() {
            return self.magit_action(Action::Saved(action));
        }
        let path = rest.remove(0);
        crate::magit::prompt(
            &mut self.ed,
            crate::magit::Prompt::SaveBuffer(path, rest, action),
        );
    }
    /// browse-url: the system's opener, detached.
    pub(super) fn browse(&mut self, url: &str) {
        match crate::shell::browse(url) {
            Ok(()) => self.ed.set_msg(format!("Opened {url}")),
            Err(e) => self.ed.set_err(e),
        }
    }
    /// magit-wip-after-save-local-mode: the saved file's worktree wip ref.
    pub(super) fn wip_after_save(&mut self, path: &Path) {
        // ponytail: synchronous; a few local plumbing calls per save.
        let result = Repo::discover(path).and_then(|r| {
            let file = repo_relative(&r, path)?;
            // Only tracked files have wip state.
            r.read(&["ls-files", "--error-unmatch", "--", &file.to_string_lossy()])?;
            r.wip_commit_file(&file)
        });
        match result {
            // magit-wip-debug: report each autosave.
            Ok(m) if crate::magit::options::flag("magit-wip-debug", false) => {
                self.ed.set_msg(format!("magit-wip: {m}"));
            }
            Ok(_) => {}
            Err(e) if !e.contains("did not match") && !e.contains("not a git repository") => {
                self.ed.set_err(format!("magit-wip: {e}"));
            }
            Err(_) => {}
        }
    }
    /// Finish the commit draft (or the message Git is waiting for).
    fn commit_draft(&mut self) {
        // with-editor-pre-finish-hook: save non-empty message to the message ring.
        crate::magit::message::save_message_quiet(&self.ed);
        if self.ed.commit_external {
            self.close_commit_diff_win();
            let repo_root = self.ed.commit_repo.as_ref().map(|r| r.root.clone());
            self.perform(crate::ex::ExEffect::Write {
                path: None,
                force: false,
                range: None,
                then_quit: true,
            });
            if self.quit
                && let Some(root) = repo_root
            {
                crate::magit::options::run_hook("git-commit-post-finish-hook", &root);
            }
            return;
        }
        let own_draft = self
            .ed
            .path
            .as_deref()
            .is_some_and(|p| self.is_own_draft(p));
        if !own_draft {
            // Manually toggled `:Magit git-commit-mode` on a normal file: save if visiting a file,
            // disable commit mode, and run the post-finish hook without wiping the file.
            self.close_commit_diff_win();
            let repo_root = self.ed.commit_repo.as_ref().map(|r| r.root.clone());
            if self.ed.path.is_some() {
                self.perform(crate::ex::ExEffect::Write {
                    path: None,
                    force: false,
                    range: None,
                    then_quit: false,
                });
            }
            self.ed.commit_repo = None;
            self.ed.commit_external = false;
            self.ed.commit_comment_char = '#';
            if let Some(root) = repo_root {
                crate::magit::options::run_hook("git-commit-post-finish-hook", &root);
            }
            return;
        }
        if let Some(repo) = self.ed.commit_repo.clone() {
            if self.ed.readonly {
                self.ed.set_err("commit draft is read-only");
                return;
            }
            if self
                .ed
                .path
                .as_ref()
                .is_some_and(|p| fileio::changed_on_disk(p, self.stamp.as_ref()))
            {
                self.ed
                    .set_err("commit draft changed on disk; reload before submitting");
                return;
            }
            if let Some(target) = self.ed.commit_mode.target() {
                match repo.read(&["rev-parse", "--verify", "HEAD"]) {
                    Ok(head) if String::from_utf8_lossy(&head).trim() == target => (),
                    _ => {
                        self.ed
                            .set_err("HEAD changed; reopen amend/reword for the current commit");
                        return;
                    }
                }
            }
            let message = self.ed.buf.to_bytes();
            let draft = self.ed.path.clone().unwrap_or_default();
            match repo.commit_invocation(message, draft) {
                Ok(mut inv) => {
                    inv.args
                        .extend(self.ed.commit_args.iter().map(OsString::from));
                    if let Some(target) = self.ed.commit_mode.target() {
                        inv.args.push("--amend".into());
                        inv.expected_head = Some(target.into());
                    }
                    if matches!(self.ed.commit_mode, crate::magit::CommitMode::Reword(_)) {
                        inv.args.push("--only".into());
                        inv.args.push("--allow-empty".into());
                        // magit-commit-reword-override-date nil: keep the date.
                        if !crate::magit::options::flag("magit-commit-reword-override-date", true) {
                            inv.env.extend(keep_committer_date(&repo));
                        }
                    }
                    self.pending_git = Some(inv);
                }
                Err(e) => self.ed.set_err(e),
            }
        }
    }
    /// magit-repolist-fetch (git remote update in each, in the terminal) or
    /// -find-file-other-frame (open the file in each repository).
    fn repolist_act(&mut self, fetch: bool, repos: Vec<PathBuf>) {
        if fetch {
            let q = crate::magit::misc::shell_quote;
            let n = repos.len();
            let cmd = repos
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    let dir = r.to_string_lossy();
                    format!(
                        "echo {}; (cd {} && git remote update)",
                        q(&format!("({}/{n}) Fetching in {dir}...", i + 1)),
                        q(&dir)
                    )
                })
                .collect::<Vec<_>>()
                .join("; ");
            self.pending_shell = Some(cmd);
            return;
        }
        self.repolist_files = Some(repos);
        crate::magit::prompt(
            &mut self.ed,
            crate::magit::Prompt::Ask(
                Repo {
                    root: PathBuf::new(),
                },
                Question::Misc(crate::magit::misc::Op::RepolistFile),
                vec![],
                vec!["Find file in repositories: ".into()],
                vec![],
            ),
        );
    }
    /// magit-log-move-to-revision: in this log buffer, else the log of all
    /// branches.
    fn log_jump(&mut self, repo: Repo, answers: Vec<String>) {
        let rev = answers.first().cloned().unwrap_or_default();
        let in_log = self
            .ed
            .magit
            .as_deref()
            .filter(|v| {
                v.repo == repo
                    && matches!(v.kind, Kind::Log(..) | Kind::FileLog(..) | Kind::Reflog(_))
            })
            .cloned();
        let origin = self.cur;
        let args = crate::magit::effective_menu_arguments(&self.ed, 'l');
        self.start_magit(move || {
            if rev.is_empty() || rev.starts_with('-') || rev.chars().any(char::is_control) {
                return Err(format!("invalid revision {rev:?}"));
            }
            let id = repo
                .read(&[
                    "rev-parse",
                    "--verify",
                    "-q",
                    "--end-of-options",
                    &format!("{rev}^{{commit}}"),
                ])
                .map_err(|_| format!("unknown revision {rev:?}"))?;
            let id = String::from_utf8_lossy(&id).trim().to_owned();
            let view = match in_log {
                Some(v) => v,
                None => {
                    let mut revs = vec!["--branches".into(), "--remotes".into()];
                    if repo.current_branch().is_err() {
                        revs.insert(0, "HEAD".into());
                    }
                    let mut v = View::status(repo.clone(), Default::default());
                    v.kind = Kind::Log(revs, args);
                    v.rows.clear();
                    v.return_to = origin;
                    refresh_view(&mut v)?;
                    v
                }
            };
            if !view
                .rows
                .iter()
                .any(|r| r.action == Some(RowAction::Commit(id.clone())))
            {
                return Err(format!("{rev} isn't visible in the current log buffer"));
            }
            Ok(Outcome::View(
                Box::new(view),
                Some(RowAction::Commit(id)),
                0,
            ))
        });
    }
    /// magit-next-reference: the next line naming a ref (a log's
    /// decorations, a refs buffer's refs, status headers & decorated commits).
    fn next_reference(&mut self, previous: bool) {
        let Some(view) = self.ed.magit.as_deref() else {
            return;
        };
        let is_ref = |i: usize| {
            let text = view.rows.get(i).map_or("", |r| r.text.as_str());
            match &view.kind {
                Kind::Refs(..) => view.refnames.contains_key(&i),
                Kind::Status => {
                    ["Head:", "Merge:", "Rebase:", "Push:", "Tag:", "Tags:"]
                        .iter()
                        .any(|p| text.starts_with(p))
                        || view.labelled.contains(&i)
                }
                _ => view.labelled.contains(&i),
            }
        };
        let cur = self.ed.cur.line;
        let found = if previous {
            (0..cur).rev().find(|&i| is_ref(i))
        } else {
            (cur + 1..view.rows.len()).find(|&i| is_ref(i))
        };
        match found {
            Some(i) => self.ed.set_cursor(i, 0),
            None => self.ed.set_msg("No more references"),
        }
    }
    /// magit-section-cycle-diffs: in status, show every staged and unstaged
    /// file's diff, or hide them all when they are all shown.
    fn cycle_diffs(&mut self) {
        let Some(mut view) = self.ed.magit.as_deref().cloned() else {
            return;
        };
        let selected = view.action_at(self.ed.cur.line);
        let fallback = self.ed.cur.line;
        if matches!(
            view.kind,
            Kind::Diff(..) | Kind::Patch(_) | Kind::StashPatch(..)
        ) {
            // 3-state cycle in diff/revision/stash buffers:
            // all files collapsed -> file headings (hunks folded) -> all expanded -> collapsed.
            let raw = view.raw_text().into_owned();
            let raw_lines: Vec<&str> = raw.lines().collect();
            let secs = crate::magit::diff::file_sections(&raw_lines);
            if secs.is_empty() {
                return self.ed.set_msg("No diff sections to cycle here");
            }
            let all_collapsed = secs
                .iter()
                .all(|(f, del, ..)| (*del) != view.diff_toggled.contains(f));
            let has_hunks = secs.iter().any(|(_, _, _, _, hs)| !hs.is_empty());
            let all_hunks_folded = !all_collapsed
                && has_hunks
                && secs
                    .iter()
                    .flat_map(|(_, _, _, _, hs)| hs.iter())
                    .all(|h| view.diff_closed_hunks.contains(h));
            if all_collapsed {
                // -> headings (files open, hunks folded; if no hunks, files open directly)
                for (f, del, _, _, hs) in &secs {
                    if *del {
                        view.diff_toggled.insert(f.clone());
                    } else {
                        view.diff_toggled.remove(f);
                    }
                    for h in hs {
                        view.diff_closed_hunks.insert(*h);
                    }
                }
            } else if all_hunks_folded {
                // -> all expanded
                view.diff_closed_hunks.clear();
            } else {
                // -> all collapsed
                view.diff_closed_hunks.clear();
                for (f, del, ..) in &secs {
                    if *del {
                        view.diff_toggled.remove(f);
                    } else {
                        view.diff_toggled.insert(f.clone());
                    }
                }
            }
            let raw = std::mem::take(&mut view.raw);
            view.set_diff(raw);
            return self.install_magit(view, selected, fallback);
        }
        if view.kind != Kind::Status {
            return self.ed.set_msg("No diff sections to cycle here");
        }
        let files: Vec<(PathBuf, bool)> = view
            .snapshot
            .entries
            .iter()
            .filter(|e| status_matches_filter(&view, &e.path))
            .flat_map(|e| {
                let mut v = vec![];
                if e.staged && !e.conflict {
                    v.push((e.path.clone(), true));
                }
                if e.unstaged && !e.conflict && !e.untracked {
                    v.push((e.path.clone(), false));
                }
                v
            })
            .collect();
        view.closed.remove(&Section::Staged);
        view.closed.remove(&Section::Unstaged);
        if files.iter().all(|f| view.expanded.contains(f)) {
            view.expanded.clear();
            view.closed_hunks.clear();
            view.rebuild();
            return self.install_magit(view, selected, fallback);
        }
        self.start_magit(move || {
            let diff_args = view.status_diff_args.clone();
            for key in files {
                let diff = view.repo.diff_with_args(&key.0, key.1, &diff_args)?;
                view.diffs.insert(key.clone(), diff);
                view.expanded.insert(key);
            }
            view.closed_hunks.clear();
            view.rebuild();
            Ok(Outcome::View(Box::new(view), selected, fallback))
        });
    }
    /// The file and function (from the hunk header) of the change at point.
    fn hunk_defun(&self) -> Option<(String, Option<String>)> {
        let view = self.ed.magit.as_deref()?;
        let line = self.ed.cur.line;
        match view.action_at(line) {
            Some(RowAction::Hunk(path, staged, hunk, _)) => {
                let diff = view.diffs.get(&(path.clone(), staged))?;
                let h = diff.hunks.get(hunk)?;
                let text = String::from_utf8_lossy(&diff.bytes[h.start..h.end]);
                let ctx = crate::magit::message::hunk_defun(text.lines());
                return Some((path.to_string_lossy().into_owned(), ctx));
            }
            Some(RowAction::File(path, _)) => {
                return Some((path.to_string_lossy().into_owned(), None));
            }
            _ => {}
        }
        // A diff buffer's raw lines: the nearest hunk header and file above.
        let raw = view.raw_text();
        let rows: Vec<&str> = raw.lines().collect();
        let line = view.raw_at(line)?;
        let mut defun = None;
        for i in (0..=line.min(rows.len().checked_sub(1)?)).rev() {
            let t = rows[i];
            if defun.is_none() && t.starts_with("@@") {
                defun = Some(crate::magit::message::hunk_defun(
                    rows[i..]
                        .iter()
                        .copied()
                        .take_while(|l| !l.starts_with("diff ")),
                ));
            }
            if let Some(f) = t.strip_prefix("+++ b/") {
                return Some((f.to_owned(), defun.flatten()));
            }
            if let Some(rest) = t.strip_prefix("diff --git a/") {
                let f = rest.rsplit_once(" b/").map_or(rest, |(_, b)| b);
                return Some((f.to_owned(), defun.flatten()));
            }
        }
        None
    }
    /// magit-add-change-log-entry: a dated ChangeLog item for the change at
    /// point, in the nearest ChangeLog (add-log's find-change-log).
    fn add_change_log_entry(&mut self, file: String, defun: Option<String>) {
        let Some(view) = self.ed.magit.as_deref() else {
            return;
        };
        let repo = view.repo.clone();
        let dir = repo.root.join(&file);
        let log = dir
            .ancestors()
            .skip(1)
            .take_while(|d| d.starts_with(&repo.root))
            .map(|d| d.join("ChangeLog"))
            .find(|p| p.is_file())
            .unwrap_or_else(|| repo.root.join("ChangeLog"));
        let rel = log
            .parent()
            .and_then(|d| {
                repo.root
                    .join(&file)
                    .strip_prefix(d)
                    .ok()
                    .map(Path::to_path_buf)
            })
            .unwrap_or_else(|| PathBuf::from(&file));
        let ident = crate::magit::message::ident(&repo);
        let (name, email) = ident
            .rsplit_once(" <")
            .map(|(n, e)| (n.to_owned(), e.trim_end_matches('>').to_owned()))
            .unwrap_or((ident.clone(), String::new()));
        let today = crate::magit::message::today();
        let old = std::fs::read_to_string(&log).unwrap_or_default();
        let text = crate::magit::message::change_log_add(
            &old,
            &format!("{today}  {name}  <{email}>"),
            &rel.to_string_lossy(),
            defun.as_deref(),
        );
        if let Err(e) = crate::fileio::write(&log, text.as_bytes(), None, false) {
            return self.ed.set_err(e);
        }
        self.open_pick(log, None);
        if let Some(i) = self
            .ed
            .buf
            .text()
            .lines()
            .position(|l| l.starts_with('\t') && l.ends_with(": "))
        {
            let len = self.ed.buf.line(i).len();
            self.ed.set_cursor(i, len);
        }
    }
    /// magit-copy-diff-as-kill: the hunk or file diff at point, else the
    /// commit at point (or the buffer's revision) as a patch.
    fn copy_diff(&mut self) {
        let Some(view) = self.ed.magit.as_deref().cloned() else {
            return self.ed.set_err("Cannot copy this as a diff");
        };
        let line = self.ed.cur.line;
        let revision = crate::magit::buffer_revision(&self.ed)
            .filter(|_| matches!(view.kind, Kind::Patch(_) | Kind::Diff(Target::Commit(_), _)));
        self.start_magit(move || {
            let repo = view.repo.clone();
            let text = match view.action_at(line) {
                Some(RowAction::Hunk(path, staged, hunk, _)) => {
                    let diff = view
                        .diffs
                        .get(&(path, staged))
                        .ok_or("refresh the diff first")?;
                    let h = diff.hunks.get(hunk).ok_or("Cannot copy this as a diff")?;
                    let header = diff.hunks.first().map_or(0, |h| h.start);
                    let mut patch = diff.bytes[..header].to_vec();
                    patch.extend_from_slice(&diff.bytes[h.start..h.end]);
                    patch
                }
                Some(RowAction::File(_, Section::Untracked | Section::Conflicts)) => {
                    return Err("Cannot copy this as a diff".into());
                }
                Some(RowAction::File(path, section)) => {
                    repo.diff(&path, section == Section::Staged)?.bytes
                }
                Some(RowAction::Commit(id)) => repo.read(&["show", "-p", "--format=", &id])?,
                _ => match diff_patch_at(&view, line) {
                    Ok(patch) => patch,
                    Err(_) => match &revision {
                        Some(rev) => repo.read(&["show", "-p", "--format=", rev])?,
                        None => return Err("Cannot copy this as a diff".into()),
                    },
                },
            };
            Ok(Outcome::Copy(
                String::from_utf8_lossy(&text).into_owned(),
                "Copied diff".into(),
            ))
        });
    }
    fn file_action(&mut self, op: crate::magit::blob::FileOp) {
        use crate::magit::blob::FileOp as O;
        use crate::magit::misc::Op as M;
        // magit-file-dispatch offers magit-stage-files / -unstage-files when
        // no file is visited.
        let visiting = self.ed.blob.is_some()
            || self.ed.dired.is_some()
            || (self.ed.path.is_some() && !self.ed.generated());
        if !visiting && matches!(op, O::Stage | O::Unstage) {
            let files = if op == O::Stage {
                M::StageFiles(false)
            } else {
                M::UnstageFiles
            };
            return self.magit_action(Action::Misc(files));
        }
        // magit-dired-stage / -unstage: the marked files or the one at point.
        if self.ed.dired.is_some() && matches!(op, O::Stage | O::Unstage) {
            let files = crate::dired::selection(&self.ed);
            let (origin, from) = (self.cur, self.magit_from());
            self.start_magit(move || {
                let repo = Repo::discover(&from)?;
                for f in &files {
                    let rel = repo_relative(&repo, f)?;
                    if op == O::Stage {
                        repo.stage_file(&rel)?;
                    } else {
                        repo.unstage_file(&rel)?;
                    }
                }
                let verb = if op == O::Stage { "Staged" } else { "Unstaged" };
                Ok(branch_outcome(
                    repo,
                    crate::magit::branch::Next::Done(Ok(format!("{verb} {} files", files.len()))),
                    origin,
                ))
            });
            return;
        }
        let from = self.magit_from();
        let blob = self.ed.blob.clone();
        let path = self
            .ed
            .path
            .clone()
            .filter(|_| !self.ed.generated() && self.ed.dired.is_none());
        let at_point_file =
            self.ed
                .magit
                .as_ref()
                .and_then(|v| match v.action_at(self.ed.cur.line) {
                    Some(RowAction::File(p, _) | RowAction::Hunk(p, ..)) => Some(p),
                    Some(RowAction::Module(m)) => Some(PathBuf::from(m)),
                    _ if matches!(
                        v.kind,
                        Kind::Diff(..) | Kind::Patch(_) | Kind::StashPatch(..)
                    ) =>
                    {
                        let raw = v.raw_text();
                        let raw_lines: Vec<&str> = raw.lines().collect();
                        v.raw_at(self.ed.cur.line)
                            .and_then(|rl| crate::magit::diff::location(&raw_lines, rl))
                            .map(|loc| loc.file)
                    }
                    _ => None,
                });
        let rev = blob.as_ref().map_or("HEAD".into(), |b| b.rev.clone());
        self.start_magit(move || {
            let repo = Repo::discover(&from)?;
            let current = match (&blob, &path, &at_point_file) {
                (Some(b), _, _) => Some(b.file.clone()),
                (None, Some(p), _) => repo_relative(&repo, p).ok(),
                (None, None, Some(p)) => Some(p.clone()),
                _ => None,
            };
            let name = current
                .as_deref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let ask = |prompts: Vec<String>, args: Vec<String>| {
                Ok(Outcome::Ask(
                    repo.clone(),
                    Question::File(op),
                    args,
                    prompts,
                ))
            };
            match op {
                O::Stage | O::Unstage => {
                    let (Some(file), Some(_)) = (current.clone(), path) else {
                        return Err("Not visiting a file".into());
                    };
                    if op == O::Stage && repo.ignored(&file) {
                        return Ok(Outcome::Ask(
                            repo,
                            Question::File(O::StageIgnored),
                            vec![name],
                            vec!["Visited file is ignored; stage anyway? (y or n) ".into()],
                        ));
                    }
                    let result = repo.file_op(op, &[file], "");
                    Ok(Outcome::Saved(repo, result))
                }
                O::Untrack => ask(vec![format!("Untrack file (default {name}): ")], vec![name]),
                O::Delete => ask(vec![format!("Delete file (default {name}): ")], vec![name]),
                O::Rename => ask(
                    vec![
                        format!("Rename file (default {name}): "),
                        "Move to destination: ".into(),
                    ],
                    vec![name, String::new()],
                ),
                O::Checkout => {
                    let rev = if rev.starts_with('{') {
                        "HEAD".into()
                    } else {
                        rev
                    };
                    ask(
                        vec![
                            format!("Checkout from revision (default {rev}): "),
                            format!("Checkout file (default {name}): "),
                        ],
                        vec![rev, name],
                    )
                }
                O::StageIgnored | O::DeleteDir => Err("confirmation without a question".into()),
            }
        });
    }
    fn file_answered(
        &mut self,
        repo: Repo,
        op: crate::magit::blob::FileOp,
        answers: Vec<String>,
        args: Vec<String>,
    ) {
        use crate::magit::blob::{FileOp as O, relative};
        let pick = |i: usize| {
            answers
                .get(i)
                .filter(|a| !a.is_empty())
                .or(args.get(i))
                .cloned()
                .unwrap_or_default()
        };
        let (file, rev) = match op {
            O::StageIgnored => {
                if !answers
                    .first()
                    .is_some_and(|a| matches!(a.trim(), "y" | "yes"))
                {
                    return self.ed.set_msg("Abort");
                }
                (args.first().cloned().unwrap_or_default(), String::new())
            }
            O::DeleteDir => {
                // Prompt asks "(yes or no) " — require typed "yes" for destructive recursive/untracked delete.
                if !answers.first().is_some_and(|a| a.trim() == "yes") {
                    return self.ed.set_msg("Abort");
                }
                (args.first().cloned().unwrap_or_default(), String::new())
            }
            O::Checkout => (pick(1), pick(0)),
            _ => (pick(0), String::new()),
        };
        let file = match relative(&file) {
            Ok(f) => f,
            Err(e) => return self.ed.set_err(e),
        };
        let root = repo.root.clone();
        let checked = |rel: &Path, must_exist| crate::magit::blob::exact(&root, rel, must_exist);
        let mut paths = vec![file.clone()];
        if matches!(op, O::Rename | O::Delete | O::DeleteDir)
            && let Err(e) = checked(&file, true)
        {
            return self.ed.set_err(e);
        }
        if op == O::Rename {
            // magit-file-rename: a directory destination keeps the file name.
            let raw = pick(1);
            // An existing destination must be an exact, real directory; the file
            // then keeps its name inside it, which must not exist yet.
            let dest = match raw.trim_end_matches('/') {
                "" | "." => Ok(PathBuf::new()),
                d => relative(d),
            }
            .and_then(|d| {
                let existing = d.as_os_str().is_empty() || root.join(&d).symlink_metadata().is_ok();
                if !existing {
                    if raw.ends_with('/') {
                        return Err("Destination directory does not exist".into());
                    }
                    return checked(&d, false);
                }
                let dir = if d.as_os_str().is_empty() {
                    root.clone()
                } else {
                    checked(&d, true)?
                };
                if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
                    return Err(format!("{} already exists", label(&d)));
                }
                checked(&d.join(file.file_name().unwrap_or_default()), false)
            });
            match dest {
                Ok(d) => paths.push(d.strip_prefix(&root).unwrap_or(&d).to_path_buf()),
                Err(e) => return self.ed.set_err(e),
            }
        }
        // Never overwrite or orphan unsaved source buffers.
        let abs = repo.root.join(&file);
        if matches!(op, O::Rename | O::Delete | O::DeleteDir | O::Checkout)
            && self.editors_mut().any(|ed| {
                ed.buf.modified && ed.path.as_deref().is_some_and(|p| same_or_inside(p, &abs))
            })
        {
            return self
                .ed
                .set_err(format!("Save {} before changing it", label(&file)));
        }
        // Fred has no trash: untracked files and directories need a typed "yes",
        // and ignored files (outside upstream's completion list) are refused.
        if op == O::Delete && (abs.is_dir() || !repo.tracked(&file)) {
            if repo.ignored(&file) {
                return self
                    .ed
                    .set_err(format!("{} is ignored; not deleting", label(&file)));
            }
            let question = if abs.is_dir() {
                format!(
                    "Recursively delete directory {}? (yes or no) ",
                    label(&file)
                )
            } else {
                format!(
                    "Delete untracked {} permanently? (yes or no) ",
                    label(&file)
                )
            };
            return crate::magit::prompt(
                &mut self.ed,
                crate::magit::Prompt::Ask(
                    repo,
                    Question::File(O::DeleteDir),
                    vec![file.to_string_lossy().into_owned()],
                    vec![question],
                    vec![],
                ),
            );
        }
        let op = if op == O::DeleteDir { O::Delete } else { op };
        self.start_magit(move || {
            let result = repo.file_op(op, &paths, &rev);
            if op == O::Rename {
                let (from, to) = (repo.root.join(&paths[0]), repo.root.join(&paths[1]));
                return Ok(Outcome::Moved(repo, result, from, to));
            }
            Ok(Outcome::Saved(repo, result))
        });
    }
    fn install_blob(&mut self, blob: crate::magit::blob::Blob, bytes: &[u8], line: usize) {
        let text = String::from_utf8_lossy(bytes);
        if let Some(i) = (0..self.bufs.len()).find(|i| self.ed_at(*i).blob.as_ref() == Some(&blob))
        {
            self.show(i);
        } else {
            // Synthetic identity; the real file name keeps syntax highlighting.
            let mut h = std::collections::hash_map::DefaultHasher::new();
            blob.repo.root.hash(&mut h);
            blob.rev.hash(&mut h);
            blob.file.hash(&mut h);
            let path = self
                .swap_dir
                .with_file_name("magit-blobs")
                .join(format!("{:016x}", h.finish()))
                .join(blob.file.file_name().unwrap_or_default());
            let mut ed = make_editor(Buffer::default(), self.ed.opts.for_new_buffer(), &self.cfg);
            ed.path = Some(path);
            let swap = swap::swap_path_in(&self.swap_dir, ed.path.as_deref());
            self.switch_to(
                Opened {
                    ed,
                    stamp: None,
                    lossy: false,
                },
                swap,
            );
        }
        self.no_swap = true;
        self.ed.git = crate::git::Gutter::default();
        self.ed.buf = Buffer::from_text(&text);
        self.ed.undo = crate::undo::Undo::default();
        self.ed.saved_state = 0;
        self.ed.readonly = true;
        self.ed.blame = None;
        self.ed.blob = Some(blob);
        let last = self.ed.line_count().saturating_sub(1);
        self.ed.set_cursor(line.min(last), 0);
        self.reloaded = true;
    }
    fn install_magit(&mut self, mut view: View, selected: Option<RowAction>, fallback: usize) {
        // Like magit-diff-mode, one diff buffer per repository is refreshed in
        // place, unless locked to its value (magit-toggle-buffer-lock).
        let slot = |v: &View| match &v.kind {
            Kind::Diff(..) if !v.locked => "Diff".to_owned(),
            Kind::Diff(target, args) => {
                let files: Vec<&str> = args
                    .iter()
                    .filter(|a| a.starts_with("-- "))
                    .map(String::as_str)
                    .collect();
                format!("Diff:{target:?}:{files:?}")
            }
            Kind::StashPatch(..) if !v.locked => "Stash".to_owned(),
            Kind::StashPatch(stash, _) => format!("Stash:{}", stash.id),
            // magit-revision-use-dedicated-buffers nil: one revision buffer.
            Kind::Patch(_)
                if !v.locked
                    && !crate::magit::options::flag(
                        "magit-revision-use-dedicated-buffers",
                        false,
                    ) =>
            {
                "Revision".to_owned()
            }
            Kind::Log(..) if !v.locked && v.select.is_none() => "Log".to_owned(),
            Kind::Log(revs, args) => {
                let files: Vec<&str> = args
                    .iter()
                    .filter(|a| a.starts_with("-- "))
                    .map(String::as_str)
                    .collect();
                if v.select.is_some() {
                    format!("LogSelect:{revs:?}:{files:?}")
                } else {
                    format!("Log:{revs:?}:{files:?}")
                }
            }
            Kind::FileLog(path, _) => {
                if v.locked {
                    format!("FileLog:{}", path.display())
                } else {
                    "Log".to_owned()
                }
            }
            Kind::Refs(..) if !v.locked => "Refs".to_owned(),
            Kind::Refs(base, _, _) => format!("Refs:{base}"),
            Kind::Reflog(_) if !v.locked => "Reflog".to_owned(),
            Kind::Reflog(r) => format!("Reflog:{r}"),
            Kind::Shortlog(..) if !v.locked => "Shortlog".to_owned(),
            Kind::Shortlog(rev, _) => format!("Shortlog:{rev}"),
            Kind::Cherry(..) if !v.locked => "Cherry".to_owned(),
            Kind::Stashes => "Stashes".to_owned(),
            kind => format!("{kind:?}"),
        };
        let kind = slot(&view);
        let repo = view.repo.clone();
        let same = |ed: &Editor| {
            ed.magit
                .as_ref()
                .is_some_and(|v| v.repo == repo && slot(v) == kind)
        };
        if !same(&self.ed) {
            if let Some(i) = self
                .bufs
                .iter()
                .position(|p| p.as_ref().is_some_and(|p| same(&p.ed)))
            {
                // We are about to install a fresh view into slot `i`; suppress
                // show(i)'s dirty-triggered redundant Refresh.
                if let Some(p) = self.bufs[i].as_mut()
                    && let Some(v) = p.ed.magit.as_mut()
                {
                    v.dirty = false;
                }
                let origin = self.cur;
                self.show(i);
                if self.ed.magit.is_some() {
                    view.return_to = origin;
                }
            } else {
                // Synthetic state-directory identity, not a repository source path.
                let mut h = std::collections::hash_map::DefaultHasher::new();
                repo.root.hash(&mut h);
                kind.hash(&mut h);
                let hash = h.finish();
                let mut n = 0usize;
                let path = loop {
                    let candidate = self.swap_dir.with_file_name("magit-views").join(if n == 0 {
                        format!("{hash:016x}")
                    } else {
                        format!("{hash:016x}-{n}")
                    });
                    let used = self.ed.path.as_ref() == Some(&candidate)
                        || self.bufs.iter().any(|p| {
                            p.as_ref()
                                .is_some_and(|p| p.ed.path.as_ref() == Some(&candidate))
                        });
                    if !used {
                        break candidate;
                    }
                    n += 1;
                };
                let mut ed =
                    make_editor(Buffer::default(), self.ed.opts.for_new_buffer(), &self.cfg);
                ed.path = Some(path);
                ed.magit = Some(Box::new(view.clone()));
                ed.readonly = true;
                let swap = swap::swap_path_in(&self.swap_dir, ed.path.as_deref());
                self.switch_to(
                    Opened {
                        ed,
                        stamp: None,
                        lossy: false,
                    },
                    swap,
                );
            }
        } else if let Some(old) = &self.ed.magit {
            view.return_to = old.return_to;
        }
        // A reused buffer keeps its settings and records the value it showed
        // (magit-go-backward), unless this is that navigation.
        if let Some(old) = self
            .ed
            .magit
            .as_deref()
            .filter(|o| o.repo == repo && slot(o) == kind)
        {
            if old.kind != view.kind && view.back.is_empty() && view.forward.is_empty() {
                view.back = old.back.clone();
                view.back.push(old.kind.clone());
            }
            view.refine = old.refine;
            view.fontify = old.fontify;
            view.locked |= old.locked;
            if old.margin.is_some() {
                view.margin = old.margin.clone();
                if view.margin.as_ref().is_some_and(|m| m.shown) {
                    let _ = view.load_stamps();
                }
            }
        }
        self.no_swap = true;
        self.ed.git = crate::git::Gutter::default();
        self.ed.buf = Buffer::from_text(&view.text());
        self.ed.undo = crate::undo::Undo::default();
        self.ed.saved_state = 0;
        self.ed.set_cursor(view.selection(&selected, fallback), 0);
        self.ed.magit = Some(Box::new(view));
        self.reloaded = true;
        let unsaved = self
            .editors_mut()
            .filter(|ed| {
                ed.magit.is_none()
                    && ed.commit_repo.is_none()
                    && ed.buf.modified
                    && ed
                        .path
                        .as_ref()
                        .is_some_and(|p| swap::canonical(p).starts_with(&repo.root))
            })
            .count();
        self.ed.set_msg(if unsaved > 0 {
            format!("{unsaved} unsaved source buffer(s); Git uses saved files")
        } else {
            "Git status refreshed".into()
        });
        crate::magit::options::run_hook("magit-post-refresh-hook", &repo.root);
        // magit-log-select-show-usage: also in the echo area.
        if let Some(select) = self.ed.magit.as_ref().and_then(|v| v.select.as_deref()) {
            let usage = crate::magit::options::string("magit-log-select-show-usage", Some("both"));
            if matches!(usage.as_deref(), Some("both" | "echo-area")) {
                let msg = select.message.clone();
                self.ed.set_msg(msg);
            }
        }
        // magit-refresh-verbose / magit-profile-refresh-buffer.
        let profile = self.profile_once.take();
        if self.is_refresh_verbose() || profile.is_some() {
            let title = self
                .ed
                .magit
                .as_ref()
                .map(|v| v.title())
                .unwrap_or_default();
            let mut msg = format!("Refreshing buffer `{title}'...done");
            if let Some((start, calls)) = profile {
                let n = crate::magit::repo::CALLS_COUNT
                    .load(std::sync::atomic::Ordering::Relaxed)
                    .saturating_sub(calls);
                msg.push_str(&format!(
                    " ({:.3}s, {n} Git calls)",
                    start.elapsed().as_secs_f64()
                ));
            }
            self.ed.set_msg(msg);
        }
    }
    fn refresh_gutters(&mut self) {
        for ed in self.editors_mut() {
            if ed.magit.is_none()
                && ed.commit_repo.is_none()
                && let Some(path) = &ed.path
            {
                ed.git = crate::git::Gutter::load(path);
            }
        }
    }
    pub fn finish_git(&mut self, inv: GitInvocation, result: Result<(), String>) {
        self.finish_git_with(inv, result, None, false);
    }
    fn finish_git_with(
        &mut self,
        inv: GitInvocation,
        result: Result<(), String>,
        refresh_notice: Option<String>,
        skip_refresh: bool,
    ) {
        self.git_busy = false;
        let line = inv
            .args
            .iter()
            .map(|a| a.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ");
        let line = crate::magit::repo::stamp_line(line);
        self.git_log
            .push((inv.repo.root.clone(), line, result.clone()));
        // magit-process-log-max sections (nil keeps them all).
        let max = crate::magit::options::int_or_nil("magit-process-log-max", Some(32))
            .map_or(usize::MAX, |n| n.max(0) as usize);
        if self.git_log.len() > max {
            let excess = self.git_log.len() - max;
            self.git_log.drain(..excess);
        }
        // magit-refresh-status-buffer nil: only the current buffer refreshes.
        let refresh_status = crate::magit::options::flag("magit-refresh-status-buffer", true);
        for ed in self.editors_mut() {
            if let Some(view) = &mut ed.magit
                && view.repo == inv.repo
                && (refresh_status || view.kind != Kind::Status)
            {
                view.dirty = true;
            }
        }
        self.refresh_gutters();
        if let Some(crate::magit::repo::After::RemoveFile(ref path)) = inv.after {
            let _ = std::fs::remove_file(path);
        }
        if let Err(raw_err) = result {
            // magit-delete-remote-branch-sentinel: if `git push --delete` failed because
            // the remote ref(s) are already gone on the remote, prune local tracking refs
            // in a background worker (off the UI thread) matching exact remote refspecs.
            if let Some(crate::magit::repo::After::DeleteRemoteFallback(remote, pairs)) = inv.after
            {
                let repo = inv.repo;
                let view_opt = self.ed.magit.as_deref().cloned();
                let selected = view_opt
                    .as_ref()
                    .and_then(|v| v.action_at(self.ed.cur.line));
                let fallback = self.ed.cur.line;
                let hint = crate::magit::options::flag("magit-show-process-buffer-hint", true);
                let err_msg = if hint {
                    format!("{raw_err} [Space m $ for details]")
                } else {
                    raw_err.clone()
                };
                self.start_magit(move || {
                    if let Ok(out) = repo.read(&["ls-remote", "--", &remote]) {
                        let on_remote: std::collections::HashSet<String> =
                            String::from_utf8_lossy(&out)
                                .lines()
                                .filter_map(|l| l.split_once('\t').map(|(_, r)| r.trim().to_owned()))
                                .collect();
                        let mut pruned = 0usize;
                        for (local_tracking, remote_ref) in &pairs {
                            if !on_remote.contains(remote_ref)
                                && repo.read(&["show-ref", "--verify", "-q", local_tracking]).is_ok()
                                && repo.read(&["update-ref", "-d", local_tracking]).is_ok()
                            {
                                pruned += 1;
                            }
                        }
                        if pruned > 0 {
                            let notice = "Some remote branches no longer exist. Deleted local tracking refs instead.";
                            if let Some(mut view) = view_opt {
                                refresh_view(&mut view)?;
                                return Ok(Outcome::RefreshNotice(
                                    Box::new(view),
                                    notice.into(),
                                    selected,
                                    fallback,
                                ));
                            }
                            return Ok(Outcome::Message(notice.into()));
                        }
                    }
                    if let Some(mut view) = view_opt {
                        let err_for_header =
                            (view.kind == Kind::Status && view.repo == repo).then_some(raw_err.clone());
                        refresh_view_with_error(&mut view, err_for_header.as_deref())?;
                        return Ok(Outcome::ErrorView(
                            Box::new(view),
                            err_msg,
                            selected,
                            fallback,
                        ));
                    }
                    Err(err_msg)
                });
                return;
            }
            // magit-show-process-buffer-hint.
            let e = if crate::magit::options::flag("magit-show-process-buffer-hint", true) {
                format!("{raw_err} [Space m $ for details]")
            } else {
                raw_err.clone()
            };
            if let Some(mut view) = self.ed.magit.as_deref().cloned() {
                let selected = view.action_at(self.ed.cur.line);
                let fallback = self.ed.cur.line;
                let err_for_header =
                    (view.kind == Kind::Status && view.repo == inv.repo).then_some(raw_err.clone());
                if err_for_header.is_none() {
                    self.last_git_error = Some((inv.repo.root.clone(), raw_err));
                }
                self.start_magit(move || {
                    refresh_view_with_error(&mut view, err_for_header.as_deref())?;
                    Ok(Outcome::ErrorView(Box::new(view), e, selected, fallback))
                });
            } else {
                self.last_git_error = Some((inv.repo.root.clone(), raw_err));
                self.ed.set_err(e);
            }
            return;
        }
        if self
            .last_git_error
            .as_ref()
            .is_some_and(|(r, _)| *r == inv.repo.root)
        {
            self.last_git_error = None;
        }
        if self.auto_revert {
            self.auto_revert_buffers(&inv.repo.root);
        }
        // git-commit-post-finish-hook after commits with an edited message,
        // and magit-post-commit-hook after commits made without editing one
        // (extend, fixup, squash, instant-fixup, instant-squash; NOT -C/--reuse-message or plain `r f`).
        let is_commit = inv.subcommand() == Some("commit");
        let has_edit = inv.args.iter().any(|a| a == "--edit");
        let has_reuse = inv.args.iter().any(|a| {
            a.to_str()
                .is_some_and(|s| s.starts_with("--reuse-message="))
        });
        let is_instant_autosquash = inv.subcommand() == Some("rebase")
            && inv.args.iter().any(|a| a == "--autosquash")
            && inv.args.iter().any(|a| a == "sequence.editor=true");
        if inv.draft.is_some() || (is_commit && has_edit) {
            crate::magit::options::run_hook("git-commit-post-finish-hook", &inv.repo.root);
        } else if (is_commit && !has_reuse) || is_instant_autosquash {
            crate::magit::options::run_hook("magit-post-commit-hook", &inv.repo.root);
        }
        // magit-wip-after-apply-mode: record the state Git left behind.
        if self.wip_mode
            && inv.draft.is_none()
            && let Err(e) = inv.repo.wip_commit("wip-save tracked files after Git")
            && !e.contains("No commit")
        {
            self.ed.set_err(format!("magit-wip: {e}"));
        }
        if let Some(crate::magit::repo::After::Git(args)) = inv.after {
            self.pending_git = Some(GitInvocation {
                expected_head: None,
                repo: inv.repo,
                args: args.into_iter().map(OsString::from).collect(),
                input: None,
                draft: None,
                draft_stamp: None,
                editor: false,
                env: vec![],
                after: None,
            });
            return;
        }
        if let Some(crate::magit::repo::After::ShowRefs(rev)) = inv.after {
            let (origin, repo) = (self.cur, inv.repo);
            let args = self.direct_menu_args(&repo, 'y');
            let count = crate::magit::refs::initial_count();
            self.start_magit(move || {
                Ok(branch_outcome(
                    repo,
                    crate::magit::branch::Next::View(Kind::Refs(rev, args, count)),
                    origin,
                ))
            });
            return;
        }
        if let Some(crate::magit::repo::After::Clone(after)) = inv.after {
            let (origin, repo) = (self.cur, inv.repo);
            self.start_magit(move || {
                let next = after
                    .finish()
                    .unwrap_or_else(|e| crate::magit::branch::Next::Done(Err(e)));
                Ok(branch_outcome(repo, next, origin))
            });
            return;
        }
        if let Some(path) = inv.draft {
            self.close_commit_diff_win();
            let stamp = match fileio::write(&path, &[], inv.draft_stamp.as_ref(), false) {
                Ok(stamp) => stamp,
                Err(e) => {
                    self.ed.set_err(format!("committed; draft preserved: {e}"));
                    return;
                }
            };
            let canon_draft = swap::canonical(&path);
            for ed in self.editors_mut() {
                if ed
                    .path
                    .as_deref()
                    .is_some_and(|p| swap::canonical(p) == canon_draft)
                {
                    ed.buf = Buffer::default();
                    ed.undo = crate::undo::Undo::default();
                    ed.saved_state = 0;
                    ed.set_cursor(0, 0);
                }
            }
            if self
                .ed
                .path
                .as_deref()
                .is_some_and(|p| swap::canonical(p) == canon_draft)
            {
                self.stamp = Some(stamp.clone());
                self.release_swap();
                self.lock();
                self.magit_action(Action::Status);
            } else {
                self.ed.set_msg("Committed staged changes");
            }
            for parked in self.bufs.iter_mut().flatten() {
                if parked
                    .ed
                    .path
                    .as_deref()
                    .is_some_and(|p| swap::canonical(p) == canon_draft)
                {
                    parked.stamp = Some(stamp.clone());
                    release(&parked.swap_path);
                    parked.swap_state = SwapState::None;
                }
            }
        } else if self.ed.magit.is_some() {
            if !skip_refresh {
                if let Some(msg) = refresh_notice {
                    if let Some(mut view) = self.ed.magit.as_deref().cloned() {
                        let selected = view.action_at(self.ed.cur.line);
                        let fallback = self.ed.cur.line;
                        self.start_magit(move || {
                            refresh_view(&mut view)?;
                            Ok(Outcome::RefreshNotice(
                                Box::new(view),
                                msg,
                                selected,
                                fallback,
                            ))
                        });
                    }
                } else {
                    self.magit_action(Action::Refresh);
                }
            }
        } else {
            self.ed.set_msg("Git operation completed");
        }
    }
}
/// Whether a `configure::Op` targets a remote config key (uses `magit_remote_scope`).
fn is_remote_configure(op: &crate::magit::configure::Op) -> bool {
    use crate::magit::configure::Op as C;
    match op {
        C::RemoteUrl
        | C::RemoteFetch
        | C::RemotePushurl
        | C::RemotePush
        | C::RemoteTagopt
        | C::RemoteFollowHead
        | C::Unshallow
        | C::UnshallowRefspec(_) => true,
        C::ReadVar(inner, _) => is_remote_configure(inner),
        _ => false,
    }
}
/// The prefix whose arguments a sequence suffix reads.
fn sequence_menu(op: &crate::magit::sequence::Op) -> char {
    use crate::magit::sequence::Op as S;
    match op {
        S::Revert | S::StrictRevert | S::RevertNoCommit => 'v',
        S::Mainline(inner, _) => sequence_menu(inner),
        _ => 'x',
    }
}
/// Prompt answers with empty ones replaced by their defaults.
fn merge_answers(answers: &[String], defaults: &[String]) -> Vec<String> {
    answers
        .iter()
        .enumerate()
        .map(|(i, a)| {
            if a.is_empty() {
                defaults.get(i).cloned().unwrap_or_default()
            } else {
                a.clone()
            }
        })
        .collect()
}
fn branch_outcome(repo: Repo, next: crate::magit::branch::Next, origin: usize) -> Outcome {
    use crate::magit::branch::Next;
    match next {
        Next::Done(Ok(message)) => Outcome::Done(repo, message),
        Next::Done(Err(e)) => Outcome::Saved(repo, Err(e)),
        Next::Ask(question, prompts, defaults) => Outcome::Ask(repo, question, defaults, prompts),
        Next::Git(args) => Outcome::Git(GitInvocation {
            expected_head: None,
            repo,
            args: args.into_iter().map(OsString::from).collect(),
            input: None,
            draft: None,
            draft_stamp: None,
            editor: false,
            env: vec![],
            after: None,
        }),
        Next::GitEditor(args) => Outcome::Git(GitInvocation {
            expected_head: None,
            repo,
            args: args.into_iter().map(OsString::from).collect(),
            input: None,
            draft: None,
            draft_stamp: None,
            editor: true,
            env: vec![],
            after: None,
        }),
        Next::Todo(plan) => Outcome::Todo(plan),
        Next::Status(dir) => {
            let view = Repo::discover(&dir).and_then(|repo| {
                let snapshot = repo.status()?;
                let mut v = View::new_status(repo, snapshot);
                v.load_stamps()?;
                Ok(v)
            });
            match view {
                Ok(mut view) => {
                    view.return_to = origin;
                    let line = view.initial_line(None, false);
                    Outcome::View(Box::new(view), None, line)
                }
                Err(e) => Outcome::Saved(repo, Err(e)),
            }
        }
        Next::Visit(path) => Outcome::VisitFile(path, 0),
        Next::Shell(cmd) => Outcome::Shell(cmd),
        Next::ConfigureBranch(branch) => Outcome::ConfigureBranch(repo, branch),
        Next::ConfigureRemote(remote) => Outcome::ConfigureRemote(repo, remote),
        Next::Invoke(inv) => Outcome::Git(inv),
        Next::View(kind) => {
            let mut view = View::status(repo.clone(), Default::default());
            view.kind = kind;
            view.rows.clear();
            view.return_to = origin;
            match refresh_view(&mut view) {
                Ok(()) => Outcome::View(Box::new(view), None, 0),
                Err(e) => Outcome::Saved(repo, Err(e)),
            }
        }
        Next::Replay(plan) => match plan.replay() {
            Ok(inv) => Outcome::Git(inv),
            Err(e) => Outcome::Saved(repo, Err(e)),
        },
        Next::Draft(message, commit_args) => {
            Outcome::Draft(repo, crate::magit::CommitMode::New, message, commit_args)
        }
        Next::Show(target) => {
            match diff_view(
                repo.clone(),
                target,
                crate::magit::default_arguments('d'),
                origin,
            ) {
                Ok(outcome) => outcome,
                Err(e) => Outcome::Saved(repo, Err(e)),
            }
        }
    }
}
/// The revision (or worktree) and 0-based line a diff line points to, by
/// magit-diff-visit--sides: the old side for removed lines, else the new.
fn diff_visit(view: &View, line: usize, worktree: bool) -> Option<(String, PathBuf, usize)> {
    use crate::magit::blob::{INDEX, WORKTREE};
    use crate::magit::diff::Target;
    let raw = view.raw_text();
    let lines: Vec<&str> = raw.lines().collect();
    let raw_line = view.raw_at(line)?;
    let loc = crate::magit::diff::location(&lines, raw_line)?;
    let args: &[String] = match &view.kind {
        Kind::Diff(_, a) | Kind::StashPatch(_, a) => a,
        Kind::Patch(_) => &view.patch_args,
        _ => &[],
    };
    let reversed = args.iter().any(|a| a == "-R");
    let cached_range = args.iter().any(|a| a == "--cached");
    // magit-diff-paths: files on disk, no revisions.
    if let Kind::Diff(Target::Paths(a, b), _) = &view.kind {
        let (a, b) = if reversed { (b, a) } else { (a, b) };
        if worktree {
            return Some((WORKTREE.to_owned(), b.clone(), loc.line - 1));
        }
        let previous = crate::magit::options::flag("magit-diff-visit-previous-blob", true);
        return if loc.removed && previous {
            Some((WORKTREE.to_owned(), a.clone(), loc.old_line - 1))
        } else {
            Some((WORKTREE.to_owned(), b.clone(), loc.line - 1))
        };
    }
    let sides: (String, String) = match &view.kind {
        Kind::Diff(Target::Staged, _) => ("HEAD".into(), INDEX.into()),
        Kind::Diff(Target::Unstaged, _) => (INDEX.into(), WORKTREE.into()),
        Kind::Diff(Target::Range(r), _) => {
            let or_head = |s: &str| {
                if s.is_empty() {
                    "HEAD".to_owned()
                } else {
                    s.to_owned()
                }
            };
            if let Some((a, b)) = r.split_once("...") {
                let base = view
                    .repo
                    .read(&["merge-base", "--end-of-options", &or_head(a), &or_head(b)])
                    .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                    .unwrap_or_else(|_| or_head(a));
                (base, or_head(b))
            } else if let Some((a, b)) = r.split_once("..") {
                (or_head(a), or_head(b))
            } else if cached_range {
                (r.clone(), INDEX.into())
            } else {
                (r.clone(), WORKTREE.into())
            }
        }
        Kind::Diff(Target::Commit(id), _) | Kind::Patch(id) => (format!("{id}^"), id.clone()),
        Kind::StashPatch(stash, _) => {
            let id = &stash.id;
            let section = lines
                .get(..=raw_line)?
                .iter()
                .rev()
                .find(|l| matches!(**l, "Unstaged" | "Staged" | "Untracked files"))?;
            match *section {
                "Unstaged" => (format!("{id}^2"), id.clone()),
                "Staged" => (format!("{id}^1"), format!("{id}^2")),
                _ => (format!("{id}^3"), format!("{id}^3")),
            }
        }
        _ => return None,
    };
    let (old_rev, new_rev) = if reversed { (sides.1, sides.0) } else { sides };
    let prefer_worktree = worktree
        || (matches!(view.kind, Kind::Diff(Target::Staged | Target::Unstaged, _))
            && crate::magit::options::flag("magit-diff-visit-prefer-worktree", false));
    if prefer_worktree {
        let target_line = match new_rev.as_str() {
            WORKTREE => loc.line - 1,
            INDEX => crate::magit::diff::visit_offset(&view.repo, loc.line, &[], &loc.file)
                .saturating_sub(1),
            rev => crate::magit::diff::visit_offset(&view.repo, loc.line, &[rev], &loc.file)
                .saturating_sub(1),
        };
        return Some((WORKTREE.to_owned(), loc.file, target_line));
    }
    let previous = crate::magit::options::flag("magit-diff-visit-previous-blob", true);
    if loc.removed && previous {
        Some((old_rev, loc.old_file, loc.old_line - 1))
    } else {
        Some((new_rev, loc.file, loc.line - 1))
    }
}
fn blob_outcome(
    repo: Repo,
    rev: String,
    file: PathBuf,
    line: usize,
    message: Option<String>,
    then: Option<crate::magit::blame::Kind>,
) -> Result<Outcome, String> {
    if rev == crate::magit::blob::WORKTREE {
        return Ok(Outcome::VisitFile(repo.root.join(file), line));
    }
    // magit-find-file-noselect: a conflicted index has no single blob.
    if rev == crate::magit::blob::INDEX && repo.conflicted(&file) {
        return Ok(Outcome::VisitFile(repo.root.join(file), line));
    }
    let bytes = repo.blob_bytes(&rev, &file)?;
    let blob = crate::magit::blob::Blob { repo, rev, file };
    Ok(Outcome::Blob(blob, bytes, line, message, then))
}
/// An absolute path with its directory aliases resolved (macOS /var -> /private/var),
/// keeping the file's own name so a symlink is not followed.
fn canonical_file(path: &Path) -> Option<PathBuf> {
    let absolute = std::path::absolute(path).ok()?;
    let parent = absolute.parent()?;
    // Directories removed since (e.g. just renamed) are kept literally.
    let existing = parent.ancestors().find(|p| p.is_dir())?;
    let rest = parent.strip_prefix(existing).ok()?;
    Some(
        existing
            .canonicalize()
            .ok()?
            .join(rest)
            .join(absolute.file_name()?),
    )
}
/// Whether a buffer's file is `target` or lies inside it, through case aliases
/// or symlinks too: compare fully resolved paths and file identity.
fn same_or_inside(buffer: &Path, target: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    if let (Ok(b), Ok(t)) = (buffer.canonicalize(), target.canonicalize())
        && b.starts_with(&t)
    {
        return true;
    }
    if let (Ok(b), Ok(t)) = (std::fs::metadata(buffer), std::fs::metadata(target))
        && (b.dev(), b.ino()) == (t.dev(), t.ino())
    {
        return true;
    }
    // A directory reached through another spelling: check the buffer's ancestors.
    std::fs::metadata(target).is_ok_and(|t| {
        t.is_dir()
            && buffer.ancestors().skip(1).any(|a| {
                std::fs::metadata(a).is_ok_and(|m| (m.dev(), m.ino()) == (t.dev(), t.ino()))
            })
    })
}
/// A visited path relative to its repository. Directory aliases resolve, a
/// tracked symlink keeps its own name, and since-deleted directories stay literal.
fn repo_relative(repo: &Repo, path: &Path) -> Result<PathBuf, String> {
    canonical_file(path)
        .ok_or("file has no existing parent")?
        .strip_prefix(&repo.root)
        .map(Path::to_path_buf)
        .map_err(|_| "file is outside the repository".into())
}
/// magit-diff--dwim and the at-point defaults of show-commit/stash-show.
/// Ok is a diff target, Err a stash to show; None means ask.
fn diff_context(
    op: DiffOp,
    kind: Option<&Kind>,
    selected: Option<RowAction>,
) -> Option<Result<Target, crate::magit::workflows::Stash>> {
    let commit = |id: &str| Ok(Target::Range(format!("{id}^..{id}")));
    match op {
        DiffOp::Unstaged => Some(Ok(Target::Unstaged)),
        DiffOp::Staged => Some(Ok(Target::Staged)),
        DiffOp::Worktree => Some(Ok(Target::Range("HEAD".into()))),
        DiffOp::Range | DiffOp::Paths => None,
        DiffOp::ShowCommit => match (selected.as_ref(), kind) {
            (Some(RowAction::Commit(id)), _) | (_, Some(Kind::Patch(id))) => {
                Some(Ok(Target::Commit(id.clone())))
            }
            (_, Some(Kind::Diff(Target::Commit(id), _))) => Some(Ok(Target::Commit(id.clone()))),
            _ => None,
        },
        DiffOp::ShowStash => match (selected, kind) {
            (Some(RowAction::Stash(stash)), _) => Some(Err(stash)),
            (_, Some(Kind::StashPatch(stash, _))) => Some(Err(stash.clone())),
            _ => None,
        },
        DiffOp::Dwim => match (selected, kind) {
            (Some(RowAction::Commit(id)), _) => Some(commit(&id)),
            (Some(RowAction::Stash(stash)), _) => Some(Err(stash)),
            (Some(RowAction::Section(Section::Staged)), _)
            | (Some(RowAction::File(_, Section::Staged)), _)
            | (Some(RowAction::Hunk(_, true, ..)), _) => Some(Ok(Target::Staged)),
            // Log sections diff their range as endpoints (magit-diff--range-to-endpoints).
            (Some(RowAction::Section(Section::UnpushedUpstream)), _) => {
                Some(Ok(Target::Range("@{upstream}...".into())))
            }
            (Some(RowAction::Section(Section::UnpulledUpstream)), _) => {
                Some(Ok(Target::Range("...@{upstream}".into())))
            }
            (Some(RowAction::Section(Section::UnpushedPush)), _) => {
                Some(Ok(Target::Range("@{push}...".into())))
            }
            (Some(RowAction::Section(Section::UnpulledPush)), _) => {
                Some(Ok(Target::Range("...@{push}".into())))
            }
            // Merging section diffs incoming merge range (magit-diff-unmerged).
            (Some(RowAction::Section(Section::Merging)), _) => {
                Some(Ok(Target::Range("HEAD...MERGE_HEAD".into())))
            }
            (Some(RowAction::Section(Section::Unstaged | Section::Conflicts)), _)
            | (Some(RowAction::File(_, Section::Unstaged | Section::Conflicts)), _)
            | (Some(RowAction::Hunk(_, false, ..)), _) => Some(Ok(Target::Unstaged)),
            // Non-diff sections fall through to the range prompt.
            (Some(RowAction::Section(_) | RowAction::File(..)), _) => None,
            (_, Some(Kind::Patch(id))) => Some(commit(id)),
            // In magit-stash-mode dwim is (commit . stash): the worktree part.
            (_, Some(Kind::StashPatch(stash, _))) => Some(commit(&stash.id)),
            (_, Some(Kind::Diff(target, _))) => Some(Ok(target.clone())),
            _ => None,
        },
    }
}
fn diff_view(
    repo: Repo,
    target: Target,
    args: Vec<String>,
    origin: usize,
) -> Result<Outcome, String> {
    if let Target::Commit(id) = target {
        let mut view = View::status(repo.clone(), repo.status().unwrap_or_default());
        view.kind = Kind::Patch(id);
        view.patch_args = args;
        view.return_to = origin;
        refresh_view(&mut view)?;
        return Ok(Outcome::View(Box::new(view), None, 0));
    }
    let snapshot = if matches!(target, Target::Paths(..)) {
        repo.status().unwrap_or_default()
    } else {
        repo.status()?
    };
    let mut view = View::status(repo, snapshot);
    view.kind = Kind::Diff(target, args);
    view.return_to = origin;
    refresh_view(&mut view)?;
    Ok(Outcome::View(Box::new(view), None, 0))
}
fn stash_diff_args(mut args: Vec<String>) -> Vec<String> {
    // magit-stash-mode default: --no-ext-diff, with --stat removed.
    args.retain(|a| a != "--stat");
    if !args.iter().any(|a| a == "--no-ext-diff") {
        args.push("--no-ext-diff".into());
    }
    args
}
fn stash_view(
    repo: Repo,
    stash: crate::magit::workflows::Stash,
    args: Vec<String>,
    origin: usize,
) -> Result<Outcome, String> {
    let args = stash_diff_args(args);
    let mut view = View::status(repo.clone(), repo.status()?);
    view.set_diff(repo.stash_patch(&stash, &args)?);
    view.kind = Kind::StashPatch(stash, args);
    view.return_to = origin;
    Ok(Outcome::View(Box::new(view), None, 0))
}
pub(crate) fn refresh_view(view: &mut View) -> Result<(), String> {
    refresh_view_with_error(view, None)
}
pub(crate) fn refresh_view_with_error(
    view: &mut View,
    last_error: Option<&str>,
) -> Result<(), String> {
    refresh_rows(view, last_error)?;
    view.load_stamps()
}
fn refresh_rows(view: &mut View, last_error: Option<&str>) -> Result<(), String> {
    view.dirty = false;
    if view.kind == Kind::Repos {
        // tabulated-list: a header line, then a marker column and the cells.
        let (cols, table) = crate::magit::repos::table()?;
        let header: Vec<String> = cols
            .iter()
            .map(|c| crate::magit::repos::pad(&c.header, c))
            .collect();
        view.marked.retain(|p| table.iter().any(|(_, q, _)| q == p));
        // tabulated-list-padding: none until something is marked (then two).
        // shortcut: unmarking everything drops it again, upstream keeps it.
        let pad = if view.marked.is_empty() { "" } else { "  " };
        // Emacs's header line, as the first row.
        let mut rows = vec![Row {
            text: format!("{pad}{}", header.join(" ").trim_end()),
            action: None,
        }];
        for (_, path, cells) in table {
            let text: Vec<String> = cols
                .iter()
                .zip(&cells)
                .map(|(c, v)| crate::magit::repos::pad(&label(Path::new(v)), c))
                .collect();
            let mark = match (pad.is_empty(), view.marked.contains(&path)) {
                (true, _) => "",
                (false, true) => "* ",
                (false, false) => "  ",
            };
            rows.push(Row {
                text: format!("{mark}{}", text.join(" ").trim_end()),
                action: Some(RowAction::Repo(path)),
            });
        }
        view.rows = rows;
        return Ok(());
    }
    if let Kind::Diff(target, args) = &view.kind {
        let bytes = view.repo.diff_output(target, args)?;
        view.diff_closed_hunks.clear();
        view.set_diff(bytes);
        return Ok(());
    }
    if let Kind::Patch(id) = &view.kind {
        let bytes = view.repo.commit_patch_with_args(id, &view.patch_args)?;
        view.diff_closed_hunks.clear();
        view.set_diff(bytes);
        return Ok(());
    }
    if matches!(
        view.kind,
        Kind::Log(..) | Kind::FileLog(..) | Kind::Reflog(_)
    ) {
        return refresh_log(view);
    }
    // Output views run their command once (request-pull reaches the network);
    // later refreshes keep the text, like upstream's mail buffer.
    if let Kind::Output(title, argv) = &view.kind
        && view.rows.is_empty()
    {
        let mut rows = vec![Row {
            text: format!("{} (gr refresh, q return)", label(Path::new(title))),
            action: None,
        }];
        let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
        rows.extend(display_patch(&view.repo.read_network(&argv)?));
        view.rows = rows;
        return Ok(());
    }
    if matches!(view.kind, Kind::Output(..) | Kind::Process) {
        return Ok(());
    }
    if let Kind::Refs(focus, args, count) = &view.kind {
        // magit-refs-mode: each ref is a section whose body, its cherries
        // against the focus, shows when expanded ("…" until then).
        let mut rows = vec![];
        view.refnames.clear();
        view.remote_headings.clear();
        let indicator = crate::magit::visibility_indicator();
        for (text, id, name) in view.repo.refs_rows_named(focus, args, *count)? {
            if let Some(remote) = name.as_deref().and_then(|n| n.strip_prefix("remote:")) {
                view.remote_headings.insert(rows.len(), remote.to_owned());
                rows.push(Row {
                    text: label(Path::new(&text)),
                    action: None,
                });
                continue;
            }
            let expandable = name.is_some() && id.is_some();
            let open = expandable && name.as_ref().is_some_and(|n| view.open_refs.contains(n));
            let more = if expandable && !open {
                indicator.as_str()
            } else {
                ""
            };
            if let Some(n) = &name {
                view.refnames.insert(rows.len(), n.clone());
            }
            rows.push(Row {
                text: format!("{}{more}", label(Path::new(&text))),
                action: id.map(RowAction::Commit),
            });
            if let Some(n) = name.filter(|_| open) {
                // magit-refs--insert-cherry-commits: git cherry, newest first.
                let indent = if *count == crate::magit::refs::Count::Nothing {
                    String::new()
                } else {
                    " ".repeat(
                        crate::magit::options::int("magit-refs-focus-column-width", 5).max(1)
                            as usize
                            - 1,
                    )
                };
                let out = view
                    .repo
                    .read(&["cherry", "-v", "--end-of-options", focus, &n])?;
                for line in String::from_utf8_lossy(&out).lines().rev() {
                    let mut f = line.splitn(3, ' ');
                    let (sign, id, msg) = (
                        f.next().unwrap_or(""),
                        f.next().unwrap_or(""),
                        f.next().unwrap_or(""),
                    );
                    rows.push(Row {
                        text: label(Path::new(&format!(
                            "{indent}{sign} {} {msg}",
                            &id[..id.len().min(7)]
                        ))),
                        action: Some(RowAction::Commit(id.to_owned())),
                    });
                }
            }
        }
        view.rows = rows;
        return Ok(());
    }
    if view.kind == Kind::Modules {
        // Emacs's header line, as the first row; the tag columns once
        // something is marked.
        let (header, modules) = view.repo.module_rows()?;
        let pad = if view.marked.is_empty() { "" } else { "  " };
        let mut rows = vec![Row {
            text: format!("{pad}{}", label(Path::new(&header))),
            action: None,
        }];
        for (text, module) in modules {
            let tag = match (
                pad.is_empty(),
                view.marked.contains(&view.repo.root.join(&module)),
            ) {
                (true, _) => "",
                (false, true) => "* ",
                (false, false) => "  ",
            };
            rows.push(Row {
                text: format!("{tag}{}", label(Path::new(&text))),
                action: Some(RowAction::Module(module)),
            });
        }

        view.rows = rows;
        return Ok(());
    }
    if let Kind::Cherry(head, upstream) = &view.kind {
        // magit-insert-cherry-headers, then magit-insert-cherry-commits.
        let summary = |r: &str| view.repo.summary(r).unwrap_or_default();
        let resolve = |r: &str| {
            view.repo
                .read(&[
                    "rev-parse",
                    "--verify",
                    "-q",
                    "--end-of-options",
                    &format!("{r}^{{commit}}"),
                ])
                .ok()
                .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                .filter(|s| !s.is_empty())
        };
        let cherries = view.repo.cherry(head, upstream)?;
        let show_counts = crate::magit::options::flag("magit-section-show-child-count", true);
        let heading = if show_counts {
            format!("Cherry commits ({})", cherries.len())
        } else {
            "Cherry commits".into()
        };
        view.labelled.clear();
        view.labelled.insert(0);
        view.labelled.insert(1);
        let mut rows = vec![
            Row {
                text: format!("Head:     {} {}", label(Path::new(head)), summary(head)),
                action: resolve(head).map(RowAction::Commit),
            },
            Row {
                text: format!(
                    "Upstream: {} {}",
                    label(Path::new(upstream)),
                    summary(upstream)
                ),
                action: resolve(upstream).map(RowAction::Commit),
            },
            Row {
                text: String::new(),
                action: None,
            },
            Row {
                text: heading,
                action: None,
            },
        ];
        for (sign, id, subject) in cherries {
            rows.push(Row {
                text: format!(
                    "{sign} {} {}",
                    &id[..id.len().min(7)],
                    label(Path::new(&subject))
                ),
                action: Some(RowAction::Commit(id)),
            });
        }
        view.rows = rows;
        return Ok(());
    }
    if let Kind::Shortlog(rev, args) = &view.kind {
        let mut rows = vec![Row {
            text: format!(
                "git shortlog {} {} (gr refresh, q return)",
                label(Path::new(&args.join(" "))),
                label(Path::new(rev))
            ),
            action: None,
        }];
        rows.extend(display_patch(&view.repo.shortlog(rev, args)?));
        view.rows = rows;
        return Ok(());
    }
    if let Kind::StashPatch(stash, args) = &view.kind {
        let bytes = view.repo.stash_patch(stash, args)?;
        view.diff_closed_hunks.clear();
        view.set_diff(bytes);
        return Ok(());
    }
    if matches!(view.kind, Kind::Stashes | Kind::Tags) {
        view.snapshot = view.repo.status()?;
        return refresh_refs(view);
    }
    if view.kind != Kind::Status {
        return Ok(());
    }
    view.snapshot = view.repo.status()?;
    view.snapshot.extra =
        view.repo
            .status_extra_with(&view.status_diff_args, &view.status_log_args, last_error);
    view.diffs.clear();
    for (path, staged) in view.expanded.clone() {
        if view.snapshot.entries.iter().any(|e| {
            e.path == path
                && if staged {
                    e.staged
                } else {
                    e.unstaged || e.conflict
                }
        }) {
            view.diffs.insert(
                (path.clone(), staged),
                view.repo
                    .diff_with_args(&path, staged, &view.status_diff_args)?,
            );
        } else {
            view.expanded.remove(&(path, staged));
        }
    }
    view.rebuild();
    Ok(())
}
fn reflog_view(repo: Repo, target: String, origin: usize) -> Result<Outcome, String> {
    if target.is_empty() || target.starts_with('-') || target.chars().any(char::is_control) {
        return Err(format!("invalid ref {target:?}"));
    }
    repo.read(&["rev-parse", "--verify", "-q", "--end-of-options", &target])
        .map_err(|_| format!("unknown ref {target:?}"))?;
    let mut view = View::status(repo.clone(), Default::default());
    view.kind = Kind::Reflog(target);
    view.return_to = origin;
    refresh_view(&mut view)?;
    Ok(Outcome::View(Box::new(view), None, 0))
}
fn refresh_log(view: &mut View) -> Result<(), String> {
    if let Kind::Reflog(target) = &view.kind {
        // magit-reflog-refresh-buffer: honors buffer-local `reflog_limit` (seeded from
        // `magit-reflog-limit`) and captures per-entry reflog timestamps (`--date=unix`).
        let lim = match view.reflog_limit {
            Some(v) => v,
            None => {
                let def = crate::magit::options::int("magit-reflog-limit", 256);
                let seeded = (def > 0).then_some(def as usize);
                view.reflog_limit = Some(seeded);
                seeded
            }
        };
        let limit_arg = lim.map(|n| format!("-n{n}"));
        let mut argv: Vec<&str> = vec![
            "reflog",
            "show",
            "--date=unix",
            "--format=%x1e%H%x1f%h%x1f%gd%x1f%gN%x1f%ct%x1f%gs",
        ];
        if let Some(ref arg) = limit_arg {
            argv.push(arg);
        }
        argv.extend(["--end-of-options", target.as_str(), "--"]);
        let out = view.repo.read(&argv)?;
        // magit-log-wash-rev's reflog style: hash, index, then the
        // subject's command (magit-reflog-format-subject) and message.
        let mut rows = vec![];
        view.row_stamps.clear();
        let text = String::from_utf8_lossy(&out);
        for (n, record) in text.split('\x1e').skip(1).enumerate() {
            let f: Vec<&str> = record
                .trim_end_matches(['\r', '\n'])
                .splitn(6, '\x1f')
                .collect();
            if f.len() < 6 || f[0].is_empty() {
                continue;
            }
            let id = f[0].trim().to_owned();
            let short = f[1];
            let gd = f[2];
            let author = f[3].trim();
            let fallback_time = f[4].trim().parse::<i64>().unwrap_or(0);
            let reflog_time = gd
                .rsplit_once("@{")
                .and_then(|(_, r)| r.strip_suffix('}'))
                .and_then(|ts| ts.parse::<i64>().ok())
                .unwrap_or(fallback_time);
            let subject = f[5];
            let (command, message) = crate::magit::log::reflog_subject(subject);
            let row_idx = rows.len();
            view.row_stamps.insert(
                row_idx,
                crate::magit::margin::Stamp {
                    author: author.to_owned(),
                    time: reflog_time,
                    stat: None,
                },
            );
            rows.push(Row {
                text: label(Path::new(&format!(
                    "{short} {n:<2} {command:<16} {message}"
                ))),
                action: Some(RowAction::Commit(id)),
            });
        }
        if lim.is_some_and(|n| n == rows.len()) {
            rows.push(Row {
                text: "Type + to show more history".into(),
                action: None,
            });
        }
        view.rows = rows;
        return Ok(());
    }
    if let Kind::Log(revs, args) = &view.kind {
        // magit-log-refresh-buffer: the washed log. A magit-log-select
        // buffer's usage (upstream's header line) comes first unless disabled.
        let mut rows = vec![];
        if let Some(select) = &view.select {
            let usage = crate::magit::options::value("magit-log-select-show-usage");
            let show_header = match usage {
                Some(toml::Value::Boolean(false)) => false,
                Some(toml::Value::String(ref s)) if matches!(s.as_str(), "none" | "echo-area") => {
                    false
                }
                _ => true,
            };
            if show_header {
                rows.push(Row {
                    text: select.message.clone(),
                    action: None,
                });
            }
        }
        // magit-git-wash shows Git's error (a bad revision) in the buffer.
        let lines = match view.repo.log_lines(revs, args, &[]) {
            Ok(lines) => lines,
            Err(e) => vec![crate::magit::log::Line {
                text: e
                    .find("fatal:")
                    .map_or(e.as_str(), |i| &e[i..])
                    .lines()
                    .next()
                    .unwrap_or("")
                    .to_owned(),
                commit: None,
                refs: false,
                ref_names: vec![],
            }],
        };
        view.labelled.clear();
        view.log_refs.clear();
        for l in lines {
            if l.refs {
                view.labelled.insert(rows.len());
            }
            if !l.ref_names.is_empty() {
                view.log_refs.insert(rows.len(), l.ref_names);
            }
            rows.push(Row {
                text: l.text,
                action: l.commit.map(RowAction::Commit),
            });
        }
        view.rows = rows;
        return Ok(());
    }
    // magit-log-buffer-file: full log buffer over a file (honoring blob rev & full log args).
    if let Kind::FileLog(path, follow) = &view.kind {
        let rev = view
            .file_log_rev
            .clone()
            .unwrap_or_else(|| view.repo.current_branch().unwrap_or_else(|_| "HEAD".into()));
        let args = view.file_log_args.get_or_insert_with(|| {
            if *follow {
                vec!["-n256".into(), "--follow".into()]
            } else {
                vec!["-n256".into(), "--graph".into(), "--decorate".into()]
            }
        });
        let lines = view
            .repo
            .log_lines(&[rev], args, std::slice::from_ref(path))?;
        view.labelled.clear();
        view.log_refs.clear();
        let mut rows = vec![];
        for l in lines {
            if l.refs {
                view.labelled.insert(rows.len());
            }
            if !l.ref_names.is_empty() {
                view.log_refs.insert(rows.len(), l.ref_names);
            }
            rows.push(Row {
                text: l.text,
                action: l.commit.map(RowAction::Commit),
            });
        }
        view.rows = rows;
        return Ok(());
    }
    Ok(())
}

fn display_patch(bytes: &[u8]) -> Vec<Row> {
    let limit = bytes.len().min(1024 * 1024);
    let text = String::from_utf8_lossy(&bytes[..limit]);
    let mut rows: Vec<_> = text
        .lines()
        .map(|line| Row {
            text: label(Path::new(&line.chars().take(20_000).collect::<String>())),
            action: None,
        })
        .collect();
    if bytes.len() > limit {
        rows.push(Row {
            text: "[output truncated]".into(),
            action: None,
        });
    }
    rows
}

fn refresh_refs(view: &mut View) -> Result<(), String> {
    if view.kind == Kind::Stashes {
        // magit-stashes-refresh-buffer: heading (with child count when enabled),
        // optional rebase AUTOSTASH, then magit-log-wash-rev's stash lines.
        let mut stashes = Vec::new();
        if let Some(auto) = view.repo.autostash() {
            stashes.push(auto);
        }
        stashes.extend(view.repo.stashes()?);
        let total = stashes.len();
        let truncated = view.stashes_limit.is_some_and(|lim| total > lim);
        let shown: Vec<_> = match view.stashes_limit {
            Some(lim) => stashes.into_iter().take(lim).collect(),
            None => stashes,
        };
        let heading = if crate::magit::options::flag("magit-section-show-child-count", true) {
            format!("Stashes ({})", shown.len())
        } else {
            "Stashes".into()
        };
        view.rows = vec![Row {
            text: heading,
            action: Some(RowAction::Section(Section::Stashes)),
        }];
        for stash in shown {
            view.rows.push(Row {
                text: format!("{} {}", stash.selector, label(Path::new(&stash.subject))),
                action: Some(RowAction::Stash(stash)),
            });
        }
        if truncated {
            view.rows.push(Row {
                text: "Type + to show more history".into(),
                action: None,
            });
        }
        return Ok(());
    }
    let bytes = view.repo.read(&[
        "for-each-ref",
        "--format=%(objectname)%00%(refname)",
        "refs/tags/",
    ])?;
    view.refnames.clear();
    view.rows = vec![Row {
        text: "Enter inspect  gr refresh  q return".into(),
        action: None,
    }];
    for line in bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        let mut parts = line.splitn(2, |b| *b == 0);
        let id = String::from_utf8_lossy(parts.next().unwrap_or_default()).to_string();
        let full = String::from_utf8_lossy(parts.next().ok_or("invalid reference listing")?);
        let text = label(Path::new(full.strip_prefix("refs/tags/").unwrap_or(&full)));
        let idx = view.rows.len();
        view.refnames.insert(idx, full.into_owned());
        view.rows.push(Row {
            text,
            action: Some(RowAction::Commit(id)),
        });
    }
    if view.rows.len() == 1 {
        view.rows.push(Row {
            text: "No entries".into(),
            action: None,
        });
    }
    Ok(())
}

/// GIT_COMMITTER_DATE set to HEAD's (magit-rev-format "%cD").
/// Resolve a commit revision (`-C` / `-c`) safely via `--end-of-options`,
/// rejecting empty or control-character inputs and returning its verified OID.
fn resolve_commit_oid(repo: &Repo, rev: &str) -> Result<String, String> {
    if rev.is_empty() || rev.chars().any(char::is_control) {
        return Err(format!("unknown commit {rev:?}"));
    }
    let spec = format!("{rev}^{{commit}}");
    let out = repo
        .read(&["rev-parse", "--verify", "-q", "--end-of-options", &spec])
        .map_err(|_| format!("unknown commit {rev:?}"))?;
    let oid = String::from_utf8_lossy(&out).trim().to_owned();
    if oid.is_empty() {
        return Err(format!("unknown commit {rev:?}"));
    }
    Ok(oid)
}

/// Complete `magit-commit-create` (after `commit_ready` or `DraftAll`/`DraftMergeUnstaged`):
/// `--reuse-message` commits directly with a verified OID; `--reedit-message` seeds the draft
/// from that commit and preserves its author and date unless overridden.
fn finish_commit_create(
    repo: Repo,
    mut rest: Vec<String>,
    reuse: Option<String>,
    reedit: Option<String>,
) -> Result<Outcome, String> {
    if let Some(r) = reuse {
        let oid = resolve_commit_oid(&repo, &r)?;
        let mut args: Vec<OsString> = vec!["commit".into()];
        args.extend(rest.iter().map(OsString::from));
        args.push(format!("--reuse-message={oid}").into());
        return Ok(Outcome::Git(GitInvocation {
            expected_head: None,
            repo,
            args,
            input: None,
            draft: None,
            draft_stamp: None,
            editor: false,
            env: vec![],
            after: None,
        }));
    }
    let message = match reedit {
        Some(r) => {
            let oid = resolve_commit_oid(&repo, &r)?;
            let msg = repo
                .read(&["log", "-1", "--format=%B", "--end-of-options", &oid])
                .map_err(|_| format!("unknown commit {r:?}"))?;
            // Preserve author & author date like `git commit -c REV` unless overridden.
            if !rest
                .iter()
                .any(|a| a == "--reset-author" || a.starts_with("--author="))
                && let Ok(a) =
                    repo.read(&["log", "-1", "--format=%an <%ae>", "--end-of-options", &oid])
            {
                let a = String::from_utf8_lossy(&a).trim().to_owned();
                if !a.is_empty() {
                    rest.push(format!("--author={a}"));
                }
            }
            if !rest
                .iter()
                .any(|a| a == "--reset-author" || a.starts_with("--date="))
                && let Ok(d) = repo.read(&[
                    "log",
                    "-1",
                    "--format=%ad",
                    "--date=raw",
                    "--end-of-options",
                    &oid,
                ])
            {
                let d = String::from_utf8_lossy(&d).trim().to_owned();
                if !d.is_empty() {
                    rest.push(format!("--date={d}"));
                }
            }
            msg
        }
        None => initial_commit_message(&repo),
    };
    Ok(Outcome::Draft(
        repo,
        crate::magit::CommitMode::New,
        message,
        rest,
    ))
}

/// Initial commit message for `magit-commit-create`: `MERGE_MSG`, `SQUASH_MSG`,
/// or `git config commit.template` (supporting `~/` expansion).
fn initial_commit_message(repo: &Repo) -> Vec<u8> {
    for name in ["MERGE_MSG", "SQUASH_MSG"] {
        if let Ok(p) = repo.read(&["rev-parse", "--git-path", name]) {
            let path = repo.root.join(String::from_utf8_lossy(&p).trim());
            if let Ok(bytes) = std::fs::read(&path)
                && !bytes.is_empty()
            {
                return bytes;
            }
        }
    }
    if let Ok(t) = repo.read(&["config", "--path", "commit.template"]) {
        let s = String::from_utf8_lossy(&t).trim().to_owned();
        if !s.is_empty() {
            let p = PathBuf::from(&s);
            let full = if p.is_absolute() {
                p
            } else {
                repo.root.join(p)
            };
            if let Ok(bytes) = std::fs::read(&full) {
                return bytes;
            }
        }
    }
    vec![]
}
fn keep_committer_date(repo: &Repo) -> Option<(String, String)> {
    repo.read(&["log", "-1", "--format=%cD", "HEAD"])
        .ok()
        .map(|o| {
            (
                "GIT_COMMITTER_DATE".into(),
                String::from_utf8_lossy(&o).trim().to_owned(),
            )
        })
}
/// What magit-visit-ref does instead of showing the commit.
enum VisitRef {
    /// focus-on-ref: re-focus the refs buffer on this ref.
    Focus(String),
    /// create-branch: a local branch for this remote branch.
    Create(String),
    /// checkout-any / checkout-branch.
    Checkout(String),
}
/// magit-visit-ref-behavior: ["focus-on-ref", "create-branch", "checkout-any",
/// "checkout-branch"].
fn visit_ref(name: &str) -> Option<VisitRef> {
    let how = crate::magit::options::strings("magit-visit-ref-behavior", &[]);
    let has = |s: &str| how.iter().any(|h| h == s);
    let short = name
        .strip_prefix("refs/heads/")
        .or_else(|| name.strip_prefix("refs/remotes/"))
        .or_else(|| name.strip_prefix("refs/tags/"))
        .unwrap_or(name);
    if has("focus-on-ref") {
        return Some(VisitRef::Focus(short.to_owned()));
    }
    if let Some(remote) = name.strip_prefix("refs/remotes/")
        && has("create-branch")
    {
        return Some(VisitRef::Create(remote.to_owned()));
    }
    if has("checkout-any") || (has("checkout-branch") && name.starts_with("refs/heads/")) {
        return Some(VisitRef::Checkout(short.to_owned()));
    }
    None
}
/// The verb magit-commit-squash-internal's log-select message uses.
fn op_verb(op: &crate::magit::commit::Op) -> &'static str {
    use crate::magit::commit::Op as C;
    match op {
        C::Fixup | C::InstantFixup => "fixup",
        C::Squash | C::InstantSquash => "squash into",
        C::Alter => "alter",
        C::Augment => "augment",
        _ => "revise",
    }
}

/// A repository-list row's repository (submodule lists are repository lists).
fn list_repo(view: &crate::magit::View, action: Option<&RowAction>) -> Option<PathBuf> {
    match action? {
        RowAction::Repo(p) => Some(p.clone()),
        RowAction::Module(m) => Some(view.repo.root.join(m)),
        _ => None,
    }
}

/// A worker with this thread's name (the test, for coverage) and, in tests,
/// its Magit option override.
fn spawn_like_this_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> JoinHandle<T> {
    let options = crate::magit::options::test_snapshot();
    let global_cfg = crate::magit::repo::test_global_config_snapshot();
    let mut builder = std::thread::Builder::new();
    if let Some(name) = std::thread::current().name() {
        builder = builder.name(name.to_owned());
    }
    builder
        .spawn(move || {
            crate::magit::options::test_install(options);
            crate::magit::repo::test_global_config_install(global_cfg);
            work()
        })
        .expect("spawn a Git worker")
}
