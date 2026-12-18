//! A status-centered Git component; rendered text is never used as an operation path.
pub mod apply;
pub mod bisect;
pub mod blame;
pub mod blob;
pub mod branch;
pub mod bundle;
pub mod clone;
pub mod commands;
pub mod commit;
pub mod configure;
pub mod coverage;
pub mod diff;
pub mod ediff;
pub mod ignore;
pub mod levels;
pub mod log;
pub mod margin;
pub mod merge;
pub mod message;
pub mod misc;
pub mod names;
pub mod network;
pub mod notes;
pub mod options;
pub mod paint;
pub mod patch;
pub mod rebase;
pub mod refs;
pub mod remote;
pub mod repo;
pub mod repos;
pub mod reset;
pub mod sequence;
pub mod smerge;
pub mod stash;
pub mod status;
pub mod submodule;
pub mod subtree;
pub mod tag;
pub mod wip;
pub mod workflows;
pub mod worktree;
use crate::{
    editor::{Editor, Mode},
    ex::ExEffect,
    key::{Key, KeyCode},
};
use repo::{Diff, Repo, Snapshot, label};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub const HELP: &str = "Magit: s status  p push  P pull  f fetch  c commit menu  l log menu  L file log  b branch menu  r revert  z stash  t tag  C commit  M merge  R rebase  x cherry-pick";
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Open a Magit menu (e.g. 'b', 'c', 'd', 'l').
    Menu(char),
    /// Run a Magit action with a C-u prefix argument (from `:Magit! NAME`).
    WithPrefix(Box<Action>),
    ToggleOption(MenuOption),
    CycleOption(&'static str),
    /// A transient-option read from the minibuffer: its argument prefix.
    ReadOption(&'static str),
    AmendDraft,
    RewordDraft,
    Stashes,
    Tags,
    Workflow(workflows::Operation),
    Submit(repo::Repo, workflows::Operation, String, Vec<String>),
    Status,
    /// magit-status-here: save repo buffers and jump to the visited file's position.
    StatusHere,
    /// magit-status-quick: display an unshown status buffer without refreshing.
    StatusQuick,
    Net(network::Op),
    Diff(diff::Op),
    Init,
    /// Blame the visited file or blob.
    Blame(blame::Kind),
    BlameQuit,
    /// magit-find-file: prompt for revision and file.
    FindFile,
    /// Visit REV:FILE ({worktree} visits the file itself).
    BlobVisit(String, PathBuf),
    /// magit-blame-visit-other-file, then blame that blob the same way.
    BlobVisitBlame(String, PathBuf, blame::Kind, usize),
    BlobPrevious,
    BlobNext,
    /// magit-blob-visit-file: the worktree file of this blob.
    BlobVisitFile,
    BlobQuit,
    /// A magit-branch.el suffix.
    Branch(branch::Op),
    /// A magit-tag.el suffix.
    Tag(tag::Op),
    /// A magit-merge.el suffix.
    Merge(merge::Op),
    /// A magit-reset.el suffix.
    Reset(reset::Op),
    /// A magit-remote.el suffix.
    Remote(remote::Op),
    /// A cherry-pick or revert suffix from magit-sequence.el.
    Sequence(sequence::Op),
    /// A rebase suffix from magit-sequence.el.
    Rebase(rebase::Op),
    /// A fixup/squash suffix from magit-commit.el.
    CommitEdit(commit::Op),
    /// A stash transform from magit-stash.el.
    StashOp(stash::Op),
    /// A magit-worktree.el suffix.
    Worktree(worktree::Op),
    /// A magit-notes.el suffix.
    Notes(notes::Op),
    /// A magit-bisect.el suffix.
    Bisect(bisect::Op),
    /// A magit-log.el suffix.
    LogOp(log::Op),
    /// A magit-submodule.el suffix.
    Submodule(submodule::Op),
    /// A magit-subtree.el suffix.
    Subtree(subtree::Op),
    /// A magit-patch.el or magit-am suffix.
    Patch(patch::Op),
    /// A magit-bundle.el suffix.
    Bundle(bundle::Op),
    /// A magit-refs.el suffix.
    Refs(refs::Op),
    /// Branch/remote configuration, orphan, shelve and unshallow.
    Configure(configure::Op),
    /// magit-discard / -reverse / -stage-modified / -unstage-all at point.
    ApplyOp(apply::Kind),
    /// magit-diff-refresh suffixes for the diff buffer.
    DiffRefresh(diff::Refresh),
    /// A magit-gitignore.el or magit-sparse-checkout.el suffix.
    Ignore(ignore::Op),
    /// A magit-clone.el suffix.
    Clone(clone::Op),
    /// magit-reflog-current / -head / -other (None asks for a ref).
    Reflog(Option<String>),
    /// git-rebase-show-commit: the commit on the todo line at point.
    RebaseShowCommit,
    /// ZZ / ZQ in a rebase todo buffer.
    RebaseFinish,
    RebaseCancel,
    /// magit-file-stage/unstage/untrack/rename/delete/checkout.
    File(blob::FileOp),
    BlameCycle,
    /// Directory to initialize, and whether nesting/reinitializing was confirmed.
    InitDir(PathBuf, bool),
    /// All of a question's prompts answered: repo, question, answers, arguments.
    Answered(repo::Repo, Question, Vec<String>, Vec<String>),
    Commit,
    Log,
    FileLog,
    LogHead,
    Branches,
    /// Branch picker result: the selected row and the typed text.
    Switch(Option<String>, String),
    Refresh,
    /// magit-diff-visit-worktree-file (C-j under evil-collection).
    VisitWorktree,
    /// magit-section show/hide/children/levels (evil-collection z keys).
    Fold(Fold),
    /// magit-diff-buffer-file.
    DiffBufferFile,
    /// magit-refresh-all: every Magit buffer of the repository.
    RefreshAll,
    /// A fixed terminal Git command (magit-fetch-all-prune and the like).
    GitRun(&'static [&'static str]),
    /// magit-stash-push with menu Q's arguments.
    StashPush,
    /// magit-git-command, reset-quickly, remote set/unset-head.
    Misc(misc::Op),
    /// magit-process-buffer.
    ProcessBuffer,
    /// A git-commit trailer by key, read for the current draft.
    Trailer(&'static str),
    /// A trailer with the user's own identity (git-commit-get-ident).
    TrailerSelf(&'static str),
    /// transient-set (C-x s) or, when true, transient-save (C-x C-s): the
    /// menu's arguments become its defaults (saved: in later sessions too).
    TransientSet(bool),
    /// git-rebase-mode command invoked via `:Magit git-rebase-*`.
    RebaseTodo(rebase::TodoOp),
    /// git-rebase-show-or-scroll-up (false) / -down (true).
    RebaseScrollCommit(bool),
    /// magit-checkout-stage: check out ours/theirs/merge stage for a file.
    CheckoutStage,
    /// A magit-ediff.el command (difftool / mergetool in the terminal).
    Ediff(ediff::Op),
    /// magit-ediff-dwim: by the thing at point.
    EdiffDwim,
    /// magit-dired-jump.
    DiredJump,
    /// magit-jump-to-revision-* in a commit buffer.
    RevisionJump(&'static str),
    /// magit-blame-visit-file: the blob of the chunk at point.
    BlameVisitFile,
    /// magit-log-half-commit-limit.
    LogHalfLimit,
    /// magit-version.
    Version,
    /// magit-diff-unmerged: the changes a merge in progress brings in.
    DiffUnmerged,
    /// magit-log-refresh's g: the menu's arguments for this log buffer.
    LogRefresh,
    /// magit-apply / magit-reverse of the diff hunk or file at point (true
    /// reverses) to the worktree.
    ApplyDiff(bool),
    /// Visual-mode region apply/stage/unstage/discard/reverse over lines `lo..=hi`.
    Region(apply::RegionKind, usize, usize),
    /// magit-smerge-keep-* on a conflict block in a file or Magit buffer.
    Smerge(smerge::Keep),
    /// magit-diff-more/less/default-context (delta: +1, -1, 0; count >= 1).
    DiffContext(i8, usize),
    /// magit-reverse-in-index: reverse a committed change in the index only.
    ReverseInIndex,
    /// magit-copy-diff-as-kill.
    CopyDiff,
    /// git-commit-save-message.
    SaveMessage,
    /// Abort/cancel a commit message draft (with-editor-cancel / C-c C-k).
    CommitAbort,
    /// git-commit-prev-message (true) / git-commit-next-message (false).
    CommitHistory(bool),
    /// git-commit-search-message-backward (true) / -forward (false).
    CommitHistorySearch(bool),
    /// git-commit-mode: toggle commit editing keys on the current buffer.
    GitCommitMode,
    /// global-git-commit-mode: toggle automatic commit mode on Git message files.
    GlobalGitCommitMode,
    /// magit-margin-settings' suffixes: L toggle, l cycle style, d details,
    /// x shortstat (magit-toggle-log-margin-style).
    Margin(char),
    /// magit-toggle-buffer-lock.
    BufferLock,
    /// magit-log-select-pick and -quit.
    SelectPick,
    SelectQuit,
    /// magit-next-reference (false) / magit-previous-reference (true).
    NextReference(bool),
    /// magit-log-move-to-revision.
    LogMoveTo,
    /// magit-section-cycle-diffs.
    CycleDiffs,
    /// magit-go-backward (true) / magit-go-forward.
    Go(bool),
    /// magit-describe-section (true) / -briefly.
    DescribeSection(bool),
    /// magit-run-git-gui-blame on the visited file and line.
    GitGuiBlame,
    /// magit-abort-dwim.
    AbortDwim,
    /// magit-toggle-git-debug ('d'), -subprocess-record ('r'), -profiling
    /// ('p') and -verbose-refresh ('v').
    DebugToggle(char),
    /// magit-profile-refresh-buffer.
    ProfileRefresh,
    /// magit-zap-caches.
    ZapCaches,
    /// magit-save-repository-buffers.
    SaveRepositoryBuffers,
    /// magit-wip-commit-buffer-file.
    WipCommitFile,
    /// magit-wip-mode: autosave wip refs after saving files and Git commands.
    WipMode,
    /// magit-dired-am-apply-patches: the marked patch files.
    DiredAm,
    /// magit-do-async-shell-command (&): a shell command on the file at point.
    AsyncShell,
    /// magit-ediff-stage, adapted: git add --patch for the file at point.
    EdiffStage,
    /// magit-update-index: an index blob buffer's text becomes the index entry.
    UpdateIndex,
    /// magit-edit-thing (e), -browse-thing (o) and -copy-thing (w).
    Thing(char),
    /// magit-info: the Magit manual.
    Info,
    /// magit-auto-revert-mode (on by default, as upstream).
    AutoRevertMode,
    /// magit-process-kill.
    ProcessKill,
    /// git-rebase-mode-menu: the todo buffer's commands.
    TodoHelp,
    /// magit-list-repositories.
    ListRepositories,
    /// Finish a draft despite git-commit-style-convention-checks.
    CommitAnyway,
    /// RebaseCancel after git-rebase-confirm-cancel's question.
    RebaseCancelConfirmed,
    /// A magit-save-repository-buffers answer: the buffer, whether to save
    /// it, the buffers still to ask about and the action to run then.
    SaveAnswered(PathBuf, bool, Vec<PathBuf>, Box<Action>),
    /// Run the action without magit-save-repository-buffers asking again.
    Saved(Box<Action>),
    /// magit-repolist-mark (true) / -unmark.
    RepolistMark(bool),
    /// magit-repolist-fetch.
    RepolistFetch,
    /// magit-repolist-find-file-other-frame.
    RepolistFindFile,
    /// magit-diff-trace-definition (C-c C-t) and magit-diff-edit-hunk-commit
    /// (C-c C-e) from a hunk.
    DiffTrace,
    DiffEditHunk,
    /// magit-diff-toggle-refine-hunk (t) and -fontify-hunk (T).
    DiffToggle(char),
    /// git-commit-insert-changelog-gnu (true) / -plain.
    Changelog(bool),
    /// magit-commit-add-log: the hunk at point as a draft changelog entry.
    CommitAddLog,
    /// magit-add-change-log-entry: the same in the ChangeLog file.
    AddChangeLogEntry,
    /// A magit-wip.el command.
    Wip(wip::Op),
    /// magit-jump-to-*: a status section by name.
    Jump(&'static str),
    /// magit-parent-status: the superproject or enclosing repository.
    ParentStatus,
    /// magit-log-trace-definition: git log -L for the name at point.
    TraceDefinition,
    /// magit-edit-line-commit: rebase to edit the commit that added the line.
    EditLineCommit,
    /// magit-diff-while-committing (C-c C-d in a commit draft).
    DiffWhileCommitting,
    /// evil-collection-magit-toggle-text-mode (C-t / \).
    ToggleTextMode,
    Toggle,
    Stage,
    Unstage,
    /// git add --intent-to-add on an untracked file (evil-collection's I).
    StageIntent,
    Visit,
    Return,
}
/// magit-section visibility commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    Show,
    Hide,
    ShowChildren,
    HideChildren,
    ToggleChildren,
    /// magit-section-show-headings (recursively show child headings of section at point).
    ShowHeadings,
    /// magit-section-cycle (3-state cycle for the section at point).
    Cycle,
    /// magit-section-cycle-global (3-state cycle for the whole buffer).
    CycleGlobal,
    /// magit-section-show-level-N-all.
    Level(u8),
    /// magit-section-show-level-N: the top-level section at point only.
    LevelHere(u8),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Conflicts,
    Untracked,
    Unstaged,
    Staged,
    Tracked,
    Ignored,
    AssumeUnchanged,
    SkipWorktree,
    Stashes,
    UnpushedPush,
    /// Unmerged into upstream, or recent commits.
    UnpushedUpstream,
    /// Standalone `magit-insert-recent-commits` section.
    Recent,
    UnpulledPush,
    UnpulledUpstream,
    /// magit-insert-merge-log, -rebase/-am/-sequencer-sequence and the
    /// bisect sections.
    Merging,
    Sequence,
    BisectOutput,
    BisectRest,
    BisectLog,
}
impl Section {
    fn name(self) -> &'static str {
        match self {
            Self::Conflicts => "Conflicts",
            Self::Untracked => "Untracked files",
            Self::Unstaged => "Unstaged changes",
            Self::Staged => "Staged changes",
            Self::Tracked => "Tracked files",
            Self::Ignored => "Ignored files",
            Self::AssumeUnchanged => "Assume-unchanged files",
            Self::SkipWorktree => "Skip-worktree files",
            Self::Stashes => "Stashes",
            Self::UnpushedPush => "Unpushed to <push-remote>",
            Self::UnpushedUpstream => "Unpushed to @{upstream}",
            Self::Recent => "Recent commits",
            Self::UnpulledPush => "Unpulled from <push-remote>",
            Self::UnpulledUpstream => "Unpulled from @{upstream}",
            Self::Merging => "Merging",
            Self::Sequence => "Sequence",
            Self::BisectOutput => "Bisect output",
            Self::BisectRest => "Bisect Rest",
            Self::BisectLog => "Bisect Log",
        }
    }
    pub(crate) fn contains(self, e: &repo::Entry) -> bool {
        match self {
            Self::Conflicts => e.conflict,
            Self::Untracked => e.untracked,
            Self::Unstaged => e.unstaged,
            Self::Staged => e.staged,
            _ => false,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowAction {
    Section(Section),
    File(PathBuf, Section),
    Hunk(PathBuf, bool, usize, usize),
    Stash(workflows::Stash),
    Commit(String),
    /// A module path (magit-list-submodules).
    Module(String),
    /// A repository's toplevel (magit-list-repositories).
    Repo(PathBuf),
    /// A collapsible bisect log item (`git bisect ...`) by index.
    BisectItem(usize),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub text: String,
    pub action: Option<RowAction>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Status,
    /// magit-log-mode: revisions and git-log arguments.
    Log(Vec<String>, Vec<String>),
    FileLog(PathBuf, bool),
    Stashes,
    Tags,
    StashPatch(workflows::Stash, Vec<String>),
    Patch(String),
    Diff(diff::Target, Vec<String>),
    /// magit-reflog-mode for a ref.
    Reflog(String),
    /// magit-process-mode: the session's Git command log.
    Process,
    /// magit-submodule-list-mode.
    Modules,
    /// magit-refs-mode: focus ref, arguments and commit-count display.
    Refs(String, Vec<String>, refs::Count),
    /// Output of a read-only Git command: title and arguments.
    Output(String, Vec<String>),
    /// magit-cherry-mode: head and upstream.
    Cherry(String, String),
    /// *magit-shortlog*: revision or range and arguments.
    Shortlog(String, Vec<String>),
    /// magit-repolist-mode.
    Repos,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub dirty: bool,
    pub repo: Repo,
    pub kind: Kind,
    pub snapshot: Snapshot,
    pub rows: Vec<Row>,
    pub return_to: usize,
    pub closed: HashSet<Section>,
    pub expanded: HashSet<(PathBuf, bool)>,
    pub diffs: HashMap<(PathBuf, bool), Diff>,
    /// magit-buffer-diff-files-suspended: a diff buffer's file limit while
    /// toggled off.
    pub suspended: Vec<String>,
    /// magit--right-margin-config, once the buffer has been set up.
    pub margin: Option<margin::Margin>,
    /// Author and date of the commits (and stashes) shown, by object id.
    pub stamps: HashMap<String, margin::Stamp>,
    /// Per-row stamps (e.g., reflog action timestamps that differ per reflog entry).
    pub row_stamps: HashMap<usize, margin::Stamp>,
    /// Parsed ref decorations per row in `Kind::Log`/`Kind::FileLog` (`branches_at`).
    pub log_refs: HashMap<usize, Vec<String>>,
    /// Extra state for `Kind::FileLog` (blob revision & full log arguments).
    pub file_log_rev: Option<String>,
    pub file_log_args: Option<Vec<String>>,
    /// Buffer-local commit limits for `Kind::Reflog` (`None` = uninitialized,
    /// `Some(Some(n))` = limited to `n`, `Some(None)` = unlimited) and `Kind::Stashes`.
    pub reflog_limit: Option<Option<usize>>,
    pub stashes_limit: Option<usize>,
    /// Remote heading rows in `Kind::Refs` (`row -> remote name`).
    pub remote_headings: HashMap<usize, String>,
    /// magit-diff-refine-hunk and magit-diff-fontify-hunk (both nil by default).
    pub refine: bool,
    pub fontify: bool,
    /// magit-toggle-buffer-lock: never reused to show another value.
    pub locked: bool,
    /// magit-log-select-mode: the question the picked commit answers.
    pub select: Option<Box<Select>>,
    /// magit-go-backward / -forward: values this buffer showed before (and
    /// after, once gone back).
    pub back: Vec<Kind>,
    pub forward: Vec<Kind>,
    /// magit-repolist-mark: the marked repositories.
    pub marked: HashSet<PathBuf>,
    /// A refs buffer's full ref name per row.
    pub refnames: HashMap<usize, String>,
    /// A log buffer's rows whose commit has refs (magit-next-reference).
    pub labelled: HashSet<usize>,
    /// A refs buffer's expanded refs, which show their cherries.
    pub open_refs: HashSet<String>,
    /// A diff, commit or stash buffer's Git output, the raw line each row
    /// shows (diff::wash's layout), its file headings, and the files whose
    /// fold TAB toggled (deleted files start folded).
    pub raw: Vec<u8>,
    /// Where each raw line starts.
    pub raw_starts: Vec<usize>,
    pub row_raw: Vec<Option<usize>>,
    pub diff_files: HashMap<usize, String>,
    pub diff_toggled: HashSet<String>,
    /// Status hunks folded with TAB: (path, staged, hunk_index).
    pub closed_hunks: HashSet<(PathBuf, bool, usize)>,
    /// Diff/revision/stash hunks folded with TAB, keyed by `@@` raw line index.
    pub diff_closed_hunks: HashSet<usize>,
    /// Expanded bisect log items in Status (`BisectLog`), by index.
    pub open_bisect_items: HashSet<usize>,
    /// evil-collection-magit-toggle-text-mode: pass keys through to plain Vim.
    pub text_mode: bool,
    /// Diff arguments used to render a `Kind::Patch` revision buffer.
    pub patch_args: Vec<String>,
    /// Buffer-local diff/log arguments for `Kind::Status` (`magit-status-use-buffer-arguments`).
    pub status_diff_args: Vec<String>,
    pub status_log_args: Vec<String>,
}
/// magit-log-select's pick function: answer QUESTION with the commit, after
/// the answers already given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Select {
    pub question: Question,
    pub answers: Vec<String>,
    pub defaults: Vec<String>,
    pub message: String,
}
impl View {
    /// Default `magit-status-mode` diff arguments (magit-status.el:475).
    pub fn default_status_diff_args() -> Vec<String> {
        vec!["--no-ext-diff".into(), "--ignore-submodules=none".into()]
    }
    /// Default `magit-status-mode` log arguments (magit-status.el:477).
    pub fn default_status_log_args() -> Vec<String> {
        vec!["-n256".into(), "--decorate".into()]
    }
    /// A new status buffer: sections start hidden as upstream inserts them
    /// (magit-section-initial-visibility-alist and the log sections' HIDE).
    pub fn new_status(repo: Repo, snapshot: Snapshot) -> Self {
        Self::new_status_with(
            repo,
            snapshot,
            Self::default_status_diff_args(),
            Self::default_status_log_args(),
            None,
        )
    }
    pub fn new_status_with(
        repo: Repo,
        mut snapshot: Snapshot,
        diff_args: Vec<String>,
        log_args: Vec<String>,
        last_error: Option<&str>,
    ) -> Self {
        snapshot.extra = repo.status_extra_with(&diff_args, &log_args, last_error);
        let mut v = Self::status(repo, snapshot);
        v.status_diff_args = diff_args;
        v.status_log_args = log_args;
        // magit-insert-files, magit-insert-stashes and magit-insert-recent-commits insert hidden.
        v.closed.insert(Section::Untracked);
        v.closed.insert(Section::Tracked);
        v.closed.insert(Section::Ignored);
        v.closed.insert(Section::AssumeUnchanged);
        v.closed.insert(Section::SkipWorktree);
        v.closed.insert(Section::Stashes);
        v.closed.insert(Section::Recent);
        for (section, heading, _) in &v.snapshot.extra.logs {
            if *section != Section::UnpushedUpstream || heading == "Recent commits" {
                v.closed.insert(*section);
            }
        }
        // magit-section-initial-visibility-alist: { stashes = "hide", ... }.
        if let Some(toml::Value::Table(t)) =
            options::value("magit-section-initial-visibility-alist")
        {
            for (name, how) in t {
                let sections: &[Section] = match name.as_str() {
                    "untracked" => &[Section::Untracked],
                    "unstaged" => &[Section::Unstaged],
                    "staged" => &[Section::Staged],
                    "tracked" => &[Section::Tracked],
                    "ignored" => &[Section::Ignored],
                    "assume-unchanged" => &[Section::AssumeUnchanged],
                    "skip-worktree" => &[Section::SkipWorktree],
                    "stashes" => &[Section::Stashes],
                    "unpushed" => &[Section::UnpushedPush, Section::UnpushedUpstream],
                    "recent" => &[Section::Recent, Section::UnpushedUpstream],
                    "unpulled" => &[Section::UnpulledPush, Section::UnpulledUpstream],
                    _ => &[],
                };
                for s in sections {
                    match how.as_str() {
                        Some("show") => {
                            v.closed.remove(s);
                        }
                        Some("hide") => {
                            v.closed.insert(*s);
                        }
                        _ => {}
                    }
                }
            }
        }
        v.rebuild();
        v
    }
    /// Expand and locate `file` at 0-based `target_line` in Unstaged or Staged changes
    /// (magit-status--goto-file-position & magit-diff--locate-file-position:
    /// unstaged `+` > staged `+` > unstaged context > staged context >
    /// unstaged past-last-hunk > staged past-last-hunk > unstaged file > staged file).
    pub fn goto_file_position(
        &mut self,
        file: &std::path::Path,
        target_line: usize,
    ) -> Option<usize> {
        #[derive(Clone, Copy)]
        enum Target {
            Line(usize),       // exact `+` or context line inside hunk_idx
            HunkHeader(usize), // past last hunk -> land on hunk_idx's `@@` header
            FileHeading,       // before/between hunks -> land on file heading
        }
        let has = |staged: bool| {
            self.snapshot.entries.iter().any(|e| {
                e.path == file && (if staged { e.staged } else { e.unstaged } || e.conflict)
            })
        };
        let mut best: Option<(u8, bool, Target)> = None;
        for staged in [false, true] {
            if !has(staged) {
                continue;
            }
            let diff = match self
                .repo
                .diff_with_args(file, staged, &self.status_diff_args)
            {
                Ok(d) => d,
                Err(_) => continue,
            };
            let body = file_body(&diff, file, staged, &HashSet::new(), "");
            let mut added_match = None;
            let mut context_match = None;
            let mut last_hunk: Option<(usize, usize)> = None; // (hunk_idx, max_line_in_hunk)
            for r in &body {
                let Some(RowAction::Hunk(_, _, h, l)) = &r.action else {
                    continue;
                };
                if r.text.starts_with("@@") {
                    last_hunk = Some((*h, *l));
                    continue;
                }
                if r.text.starts_with('-') {
                    continue;
                }
                if let Some((lh, max_l)) = &mut last_hunk
                    && *lh == *h
                    && *l > *max_l
                {
                    *max_l = *l;
                }
                if *l == target_line {
                    if r.text.starts_with('+') && added_match.is_none() {
                        added_match = Some(*h);
                    } else if !r.text.starts_with('+') && context_match.is_none() {
                        context_match = Some(*h);
                    }
                }
            }
            let candidate = if let Some(h) = added_match {
                (if staged { 2 } else { 1 }, staged, Target::Line(h))
            } else if let Some(h) = context_match {
                (if staged { 4 } else { 3 }, staged, Target::Line(h))
            } else if let Some((h, max_l)) = last_hunk
                && target_line > max_l
            {
                (if staged { 6 } else { 5 }, staged, Target::HunkHeader(h))
            } else {
                (if staged { 8 } else { 7 }, staged, Target::FileHeading)
            };
            self.diffs.insert((file.to_path_buf(), staged), diff);
            if best.is_none_or(|b| candidate.0 < b.0) {
                best = Some(candidate);
            }
        }
        let (_, staged, target) = best?;
        let sec = if staged {
            Section::Staged
        } else {
            Section::Unstaged
        };
        self.closed.remove(&sec);
        match target {
            Target::Line(h) => {
                self.expanded.insert((file.to_path_buf(), staged));
                self.closed_hunks.remove(&(file.to_path_buf(), staged, h));
            }
            Target::HunkHeader(h) => {
                self.expanded.insert((file.to_path_buf(), staged));
                self.closed_hunks.remove(&(file.to_path_buf(), staged, h));
            }
            Target::FileHeading => {}
        }
        self.rebuild();
        // Search strictly within `sec` (bounded by the next Section heading).
        let sec_start = self
            .rows
            .iter()
            .position(|r| r.action == Some(RowAction::Section(sec)))?;
        let sec_end = (sec_start + 1..self.rows.len())
            .find(|&i| matches!(self.rows[i].action, Some(RowAction::Section(_))))
            .unwrap_or(self.rows.len());
        match target {
            Target::Line(h) => (sec_start + 1..sec_end)
                .find(|&i| {
                    let r = &self.rows[i];
                    !r.text.starts_with("@@")
                        && !r.text.starts_with('-')
                        && matches!(
                            &r.action,
                            Some(RowAction::Hunk(p, st, hi, l))
                                if p == file && *st == staged && *hi == h && *l == target_line
                        )
                })
                .or_else(|| {
                    (sec_start + 1..sec_end).find(|&i| {
                        matches!(&self.rows[i].action, Some(RowAction::File(p, _)) if p == file)
                    })
                }),
            Target::HunkHeader(h) => (sec_start + 1..sec_end)
                .find(|&i| {
                    let r = &self.rows[i];
                    r.text.starts_with("@@")
                        && matches!(
                            &r.action,
                            Some(RowAction::Hunk(p, st, hi, _))
                                if p == file && *st == staged && *hi == h
                        )
                })
                .or_else(|| {
                    (sec_start + 1..sec_end).find(|&i| {
                        matches!(&self.rows[i].action, Some(RowAction::File(p, _)) if p == file)
                    })
                }),
            Target::FileHeading => (sec_start + 1..sec_end).find(
                |&i| matches!(&self.rows[i].action, Some(RowAction::File(p, _)) if p == file),
            ),
        }
    }
    /// magit-status-goto-file-position (FILE's row), else
    /// magit-status-initial-section: [N] for the Nth section after headers
    /// (`1` jumps over headers per upstream magit-status.el:102-103; `false`
    /// stays on line 0), or section names (untracked unstaged staged tracked
    /// ignored assume-unchanged skip-worktree stashes unpushed unpulled recent).
    pub fn initial_line(
        &mut self,
        file: Option<(&std::path::Path, usize)>,
        force_goto: bool,
    ) -> usize {
        if let Some((f, cur_line)) = file
            && (force_goto || options::flag("magit-status-goto-file-position", false))
            && let Some(i) = self.goto_file_position(f, cur_line)
        {
            return i;
        }
        let sections_rows: Vec<usize> = (0..self.rows.len())
            .filter(|&i| matches!(self.rows[i].action, Some(RowAction::Section(_))))
            .collect();
        let wanted = match options::value("magit-status-initial-section") {
            Some(toml::Value::Array(a)) => a,
            Some(toml::Value::Boolean(false)) => return 0,
            _ => vec![toml::Value::Integer(1)],
        };
        let mut target = None;
        for w in wanted {
            let found = match &w {
                toml::Value::Integer(n) if *n >= 1 => sections_rows.get(*n as usize - 1).copied(),
                toml::Value::Integer(_) => Some(0),
                toml::Value::String(name) => {
                    let sections: &[Section] = match name.as_str() {
                        "untracked" => &[Section::Untracked],
                        "unstaged" => &[Section::Unstaged],
                        "staged" => &[Section::Staged],
                        "tracked" => &[Section::Tracked],
                        "ignored" => &[Section::Ignored],
                        "assume-unchanged" => &[Section::AssumeUnchanged],
                        "skip-worktree" => &[Section::SkipWorktree],
                        "stashes" => &[Section::Stashes],
                        "unpushed" => &[Section::UnpushedPush, Section::UnpushedUpstream],
                        "recent" => &[Section::Recent, Section::UnpushedUpstream],
                        "unpulled" => &[Section::UnpulledPush, Section::UnpulledUpstream],
                        _ => &[],
                    };
                    self.rows.iter().position(
                        |r| matches!(r.action, Some(RowAction::Section(s)) if sections.contains(&s)),
                    )
                }
                _ => None,
            };
            if let Some(i) = found {
                target = Some(i);
                break;
            }
        }
        let Some(i) = target else {
            return 0;
        };
        // magit-section-initial-visibility-alist: `magit-status-initial-section` entry.
        if let Some(RowAction::Section(sec)) = self.rows.get(i).and_then(|r| r.action.clone())
            && let Some(toml::Value::Table(t)) =
                options::value("magit-section-initial-visibility-alist")
            && let Some(vis) = t
                .get("magit-status-initial-section")
                .and_then(|v| v.as_str())
        {
            match vis {
                "show" => {
                    self.closed.remove(&sec);
                    self.rebuild();
                }
                "hide" => {
                    self.closed.insert(sec);
                    self.rebuild();
                }
                _ => {}
            }
            if let Some(pos) = self
                .rows
                .iter()
                .position(|r| r.action == Some(RowAction::Section(sec)))
            {
                return pos;
            }
        }
        i
    }
    pub fn status(repo: Repo, snapshot: Snapshot) -> Self {
        let mut v = Self {
            dirty: false,
            repo,
            snapshot,
            kind: Kind::Status,
            rows: vec![],
            return_to: 0,
            closed: HashSet::new(),
            expanded: HashSet::new(),
            diffs: HashMap::new(),
            suspended: vec![],
            margin: None,
            stamps: HashMap::new(),
            row_stamps: HashMap::new(),
            log_refs: HashMap::new(),
            file_log_rev: None,
            file_log_args: None,
            reflog_limit: None,
            stashes_limit: None,
            remote_headings: HashMap::new(),
            // nil, t (each hunk once selected) or all: Fred refines all.
            refine: options::flag("magit-diff-refine-hunk", false),
            fontify: options::flag("magit-diff-fontify-hunk", false),
            locked: false,
            select: None,
            back: vec![],
            forward: vec![],
            marked: HashSet::new(),
            refnames: HashMap::new(),
            labelled: HashSet::new(),
            open_refs: HashSet::new(),
            raw: vec![],
            raw_starts: vec![],
            row_raw: vec![],
            diff_files: HashMap::new(),
            diff_toggled: HashSet::new(),
            closed_hunks: HashSet::new(),
            diff_closed_hunks: HashSet::new(),
            open_bisect_items: HashSet::new(),
            text_mode: false,
            patch_args: default_arguments('d'),
            status_diff_args: Self::default_status_diff_args(),
            status_log_args: Self::default_status_log_args(),
        };
        v.rebuild();
        v
    }
    pub fn title(&self) -> String {
        match &self.kind {
            Kind::Status => "Magit status".into(),
            Kind::Log(revs, _) => {
                format!("Magit log {}", label(std::path::Path::new(&revs.join(" "))))
            }
            Kind::FileLog(path, _) => format!("Magit file log {}", label(path)),
            Kind::Stashes => "Magit stashes".into(),
            Kind::Tags => "Magit tags".into(),
            Kind::StashPatch(stash, _) => format!("Magit {}", stash.selector),
            Kind::Patch(id) => format!("Magit {id}"),
            Kind::Diff(target, _) => format!("Magit diff: {}", target.title()),
            Kind::Reflog(r) => format!("Magit reflog {}", label(std::path::Path::new(r))),
            Kind::Modules => "Magit modules".into(),
            Kind::Process => "Magit process".into(),
            Kind::Refs(focus, ..) => format!("Magit refs {}", label(std::path::Path::new(focus))),
            Kind::Output(title, _) => format!("Magit {}", label(std::path::Path::new(title))),
            Kind::Cherry(h, u) => format!(
                "Magit cherry {}",
                label(std::path::Path::new(&format!("{u}..{h}")))
            ),
            Kind::Shortlog(r, _) => format!("Magit shortlog {}", label(std::path::Path::new(r))),
            Kind::Repos => "Magit Repositories".into(),
        }
    }
    pub fn text(&self) -> String {
        self.rows
            .iter()
            .map(|r| r.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
    pub fn action_at(&self, line: usize) -> Option<RowAction> {
        self.rows.get(line).and_then(|r| r.action.clone())
    }
    /// The margin text for a line, when the margin is shown.
    pub fn margin_at(&self, line: usize, now: i64) -> Option<String> {
        let m = self.margin.as_ref().filter(|m| m.shown)?;
        // magit-refs-margin-for-tags: tag rows get a margin only when set.
        if matches!(self.kind, Kind::Refs(..))
            && !options::flag("magit-refs-margin-for-tags", false)
            && self
                .refnames
                .get(&line)
                .is_some_and(|r| r.starts_with("refs/tags/"))
        {
            return None;
        }
        if let Some(stamp) = self.row_stamps.get(&line) {
            return Some(m.text(stamp, now));
        }
        let id = match &self.rows.get(line)?.action {
            Some(RowAction::Commit(id)) => id,
            Some(RowAction::Stash(s)) => &s.id,
            _ => return None,
        };
        Some(m.text(self.stamps.get(id)?, now))
    }
    /// magit-local-branch-at-point and magit-remote-branch-at-point: from
    /// a refs buffer row, or a log row's ref labels (`View::log_refs`).
    pub fn branches_at(&self, line: usize) -> (Option<String>, Option<String>) {
        if let Some(r) = self.refnames.get(&line) {
            return match (
                r.strip_prefix("refs/heads/"),
                r.strip_prefix("refs/remotes/"),
            ) {
                (Some(l), _) => (Some(l.to_owned()), None),
                (_, Some(rm)) => (None, Some(rm.to_owned())),
                _ => (None, None),
            };
        }
        if !matches!(self.kind, Kind::Log(..) | Kind::FileLog(..)) {
            return (None, None);
        }
        let Some(labels) = self.log_refs.get(&line) else {
            return (None, None);
        };
        let remotes = self.repo.remotes().unwrap_or_default();
        let (mut local, mut remote) = (None, None);
        for raw in labels {
            let l = raw
                .strip_prefix("HEAD -> ")
                .or_else(|| raw.split_once("/HEAD -> ").map(|(_, r)| r))
                .unwrap_or(raw.as_str());
            if l == "HEAD"
                || l.starts_with("tag: ")
                || l.ends_with("/HEAD")
                || l.starts_with("refs/")
            {
                continue;
            }
            if remotes.iter().any(|r| l.starts_with(&format!("{r}/"))) {
                remote.get_or_insert_with(|| l.to_owned());
            } else {
                local.get_or_insert_with(|| l.to_owned());
            }
        }
        (local, remote)
    }
    /// Local or remote branch at `line` (without falling back to bare commits or stashes).
    pub fn branch_at(&self, line: usize) -> Option<String> {
        let (l, r) = self.branches_at(line);
        if options::flag("magit-prefer-remote-upstream", false) {
            r.or(l)
        } else {
            l.or(r)
        }
    }
    /// Shelved ref at `line` (stripped of `refs/shelved/`), if any.
    pub fn shelved_at(&self, line: usize) -> Option<String> {
        self.refnames
            .get(&line)
            .and_then(|r| r.strip_prefix("refs/shelved/"))
            .map(str::to_owned)
    }
    /// magit--default-starting-point: branch at point, else stash at point, else commit at point.
    pub fn start_point_at(&self, line: usize) -> Option<String> {
        if let Some(b) = self.branch_at(line) {
            return Some(b);
        }
        match self.action_at(line) {
            Some(RowAction::Stash(s)) => Some(s.selector),
            Some(RowAction::Commit(id)) => Some(id),
            _ => match &self.kind {
                Kind::Patch(id) | Kind::Diff(diff::Target::Commit(id), _) => Some(id.clone()),
                _ => None,
            },
        }
    }
    pub fn kind_is_refs(&self) -> bool {
        matches!(self.kind, Kind::Refs(..))
    }
    /// The margin's width when it is shown.
    pub fn margin_width(&self) -> usize {
        self.margin
            .as_ref()
            .filter(|m| m.shown)
            .map_or(0, margin::Margin::width)
    }
    /// magit-set-buffer-margins: the defaults for this kind of buffer, then
    /// the author and date of every commit row while the margin is shown.
    pub fn load_stamps(&mut self) -> Result<(), String> {
        if self.margin.is_none() {
            self.margin = margin::Margin::for_kind(&self.kind);
            // magit-log-select-margin for selection logs (defaults author details to true).
            if self.select.is_some() {
                if let Some(m) = margin::Margin::parse_option("magit-log-select-margin") {
                    self.margin = Some(m);
                } else if let Some(m) = self.margin.as_mut() {
                    m.details = true;
                }
            }
        }
        let Some(m) = self.margin.clone().filter(|m| m.shown) else {
            return Ok(());
        };
        // Reflog rows already carry per-entry reflog timestamps in `row_stamps`.
        if matches!(self.kind, Kind::Reflog(_)) && !self.row_stamps.is_empty() {
            return Ok(());
        }
        let mut id_set: HashSet<String> = self
            .rows
            .iter()
            .filter_map(|r| match &r.action {
                Some(RowAction::Commit(id)) => Some(id.clone()),
                Some(RowAction::Stash(s)) => Some(s.id.clone()),
                _ => None,
            })
            .collect();
        if self.kind == Kind::Status {
            for (_, _, commits) in &self.snapshot.extra.logs {
                for c in commits {
                    id_set.insert(c.id.clone());
                }
            }
            for c in &self.snapshot.extra.recent_only {
                id_set.insert(c.id.clone());
            }
            for s in &self.snapshot.extra.stashes {
                id_set.insert(s.id.clone());
            }
        }
        let ids: Vec<String> = id_set
            .into_iter()
            .filter(|id| {
                self.stamps
                    .get(id)
                    .is_none_or(|s| m.shortstat && s.stat.is_none())
            })
            .collect();
        // magit-refs--maybe-format-margin uses the committer.
        let committer = matches!(self.kind, Kind::Refs(..));
        for chunk in ids.chunks(500) {
            self.stamps
                .extend(self.repo.stamps(chunk, committer, m.shortstat)?);
        }
        Ok(())
    }
    /// Show BYTES (git diff or show output) as upstream lays diffs out.
    pub fn set_diff(&mut self, bytes: Vec<u8>) {
        let hide_cr = options::flag("magit-diff-hide-trailing-cr-characters", cfg!(windows));
        let text = String::from_utf8_lossy(&bytes[..bytes.len().min(4 * 1024 * 1024)]).into_owned();
        let trimmed = text.strip_suffix('\n').unwrap_or(&text);
        let lines: Vec<&str> = if trimmed.is_empty() {
            vec![]
        } else {
            trimmed
                .split('\n')
                .map(|l| {
                    if hide_cr {
                        l.strip_suffix('\r').unwrap_or(l)
                    } else {
                        l
                    }
                })
                .collect()
        };
        let toggled = &self.diff_toggled;
        let closed_hunks = &self.diff_closed_hunks;
        let indicator = visibility_indicator();
        let washed = diff::wash_with_hunks(
            &lines,
            &|f, status| (status == "deleted") != toggled.contains(f),
            &|raw_line| closed_hunks.contains(&raw_line),
            &indicator,
        );
        self.rows.clear();
        self.row_raw.clear();
        self.diff_files.clear();
        for w in washed {
            if let Some(f) = w.file {
                self.diff_files.insert(self.rows.len(), f);
            }
            self.row_raw.push(w.raw);
            self.rows.push(Row {
                text: label(std::path::Path::new(
                    &w.text.chars().take(20_000).collect::<String>(),
                )),
                action: None,
            });
        }
        if bytes.len() > text.len() {
            self.rows.push(Row {
                text: "[output truncated]".into(),
                action: None,
            });
        }
        self.raw_starts = std::iter::once(0)
            .chain(
                bytes
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| **b == b'\n')
                    .map(|(i, _)| i + 1),
            )
            .collect();
        self.raw = bytes;
    }
    /// Raw line K (without its newline).
    pub fn raw_line(&self, k: usize) -> Option<std::borrow::Cow<'_, str>> {
        let hide_cr = options::flag("magit-diff-hide-trailing-cr-characters", cfg!(windows));
        let start = *self.raw_starts.get(k)?;
        let end = self.raw_starts.get(k + 1).map_or(self.raw.len(), |e| e - 1);
        let line = self.raw.get(start..end.max(start))?;
        let line = if hide_cr {
            line.strip_suffix(b"\r").unwrap_or(line)
        } else {
            line
        };
        Some(String::from_utf8_lossy(line))
    }
    /// The raw Git output's text (see set_diff).
    pub fn raw_text(&self) -> std::borrow::Cow<'_, str> {
        String::from_utf8_lossy(&self.raw)
    }
    /// The raw line ROW shows.
    pub fn raw_at(&self, row: usize) -> Option<usize> {
        self.row_raw.get(row).copied().flatten()
    }
    /// The row showing raw line RAW (or the first after it).
    pub fn row_of_raw(&self, raw: usize) -> Option<usize> {
        self.row_raw
            .iter()
            .position(|r| r.is_some_and(|r| r >= raw))
    }
    /// ROW is inside a file's diff (below its "diff" line).
    pub fn in_diff(&self, row: usize) -> bool {
        self.raw_at(row).is_some_and(|r| {
            let mut in_file = false;
            for l in self.raw_text().lines().take(r + 1) {
                if l.starts_with("diff ") {
                    in_file = true;
                } else if matches!(l, "Unstaged" | "Staged" | "Untracked files" | "Notes")
                    || l.is_empty()
                {
                    in_file = false;
                }
            }
            in_file
        })
    }
    pub fn rebuild(&mut self) {
        if self.kind != Kind::Status {
            return;
        }
        // magit-status-mode as a terminal shows it: render sections in
        // `magit-status-sections-hook` order (default matches upstream).
        let mut rows: Vec<Row> = vec![];
        let closed = &self.closed;
        let indicator = visibility_indicator();
        let show_counts = options::flag("magit-section-show-child-count", true);
        let file_filters: Vec<String> = self
            .status_diff_args
            .iter()
            .filter_map(|a| a.strip_prefix("-- "))
            .flat_map(|rest| status::split_filter_paths(&self.repo.root, rest))
            .collect();
        let matches_filter = |p: &std::path::Path| -> bool {
            if file_filters.is_empty() {
                return true;
            }
            let s = p.to_string_lossy();
            file_filters.iter().any(|f| {
                let f = f.trim_end_matches('/');
                f.is_empty()
                    || f == "."
                    || s == f
                    || s.strip_prefix(f).is_some_and(|r| r.starts_with('/'))
            })
        };
        let section = |rows: &mut Vec<Row>, section: Section, heading: String, body: Vec<Row>| {
            let shut = closed.contains(&section);
            rows.push(Row {
                text: format!("{heading}{}", if shut { indicator.as_str() } else { "" }),
                action: Some(RowAction::Section(section)),
            });
            if !shut {
                rows.extend(body);
                rows.push(Row {
                    text: String::new(),
                    action: None,
                });
            }
        };
        let emit_file_list = |rows: &mut Vec<Row>, sec: Section, list: &[PathBuf]| {
            if list.is_empty() {
                return;
            }
            let count = list.len();
            let limit = options::int("magit-status-file-list-limit", 100).max(0) as usize;
            let mut body: Vec<Row> = list
                .iter()
                .take(limit)
                .map(|p| Row {
                    text: label(p),
                    action: Some(RowAction::File(p.clone(), sec)),
                })
                .collect();
            if count > limit {
                body.push(Row {
                    text: format!("{} files not listed", count - limit),
                    action: None,
                });
            }
            let heading = if show_counts {
                format!("{} ({count})", sec.name())
            } else {
                sec.name().to_owned()
            };
            section(rows, sec, heading, body);
        };
        let status_limit = log::limit(&self.status_log_args).unwrap_or(status::LIMIT);
        let refname_after = options::flag("magit-log-show-refname-after-summary", false);
        let mut status_labelled = HashSet::new();
        let mut emit_log =
            |rows: &mut Vec<Row>, s: Section, heading: &str, commits: &[repo::Commit]| {
                if commits.is_empty() {
                    return;
                }
                let start = rows.len() + 1;
                let body: Vec<Row> = commits
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        let subj = label(std::path::Path::new(&c.subject));
                        let hash = &c.id[..c.id.len().min(7)];
                        let parts: [&str; 3] = if refname_after {
                            [hash, &subj, &c.refs]
                        } else {
                            [hash, &c.refs, &subj]
                        };
                        if !c.refs.is_empty() && !self.closed.contains(&s) {
                            status_labelled.insert(start + i);
                        }
                        Row {
                            text: parts
                                .iter()
                                .filter(|p| !p.is_empty())
                                .copied()
                                .collect::<Vec<_>>()
                                .join(" "),
                            action: Some(RowAction::Commit(c.id.clone())),
                        }
                    })
                    .collect();
                // magit-section-show-child-count, except for recent commits.
                let count = if heading == "Recent commits" || !show_counts {
                    String::new()
                } else if body.len() >= status_limit {
                    format!(" ({}+)", body.len())
                } else {
                    format!(" ({})", body.len())
                };
                section(rows, s, format!("{heading}{count}"), body);
            };
        let mut emitted_sequence = false;
        for hook_fn in status::sections_hook() {
            match hook_fn.as_str() {
                "magit-insert-status-headers" => {
                    rows.extend(self.snapshot.extra.headers.iter().map(|h| Row {
                        text: h.clone(),
                        action: None,
                    }));
                    rows.push(Row {
                        text: String::new(),
                        action: None,
                    });
                }
                "magit-insert-merge-log" => {
                    for (s, heading, lines) in &self.snapshot.extra.sequences {
                        if *s == Section::Merging {
                            let body = lines
                                .iter()
                                .map(|(text, commit)| Row {
                                    text: label(std::path::Path::new(text)),
                                    action: commit.clone().map(RowAction::Commit),
                                })
                                .collect();
                            section(&mut rows, *s, heading.clone(), body);
                        }
                    }
                }
                "magit-insert-rebase-sequence"
                | "magit-insert-am-sequence"
                | "magit-insert-sequencer-sequence" => {
                    if !emitted_sequence {
                        emitted_sequence = true;
                        for (s, heading, lines) in &self.snapshot.extra.sequences {
                            if *s == Section::Sequence {
                                let body = lines
                                    .iter()
                                    .map(|(text, commit)| Row {
                                        text: label(std::path::Path::new(text)),
                                        action: commit.clone().map(RowAction::Commit),
                                    })
                                    .collect();
                                section(&mut rows, *s, heading.clone(), body);
                            }
                        }
                    }
                }
                "magit-insert-bisect-output" => {
                    for (s, heading, lines) in &self.snapshot.extra.sequences {
                        if *s == Section::BisectOutput {
                            let body = lines
                                .iter()
                                .map(|(text, commit)| Row {
                                    text: label(std::path::Path::new(text)),
                                    action: commit.clone().map(RowAction::Commit),
                                })
                                .collect();
                            section(&mut rows, *s, heading.clone(), body);
                        }
                    }
                }
                "magit-insert-bisect-rest" => {
                    for (s, heading, lines) in &self.snapshot.extra.sequences {
                        if *s == Section::BisectRest {
                            let body = lines
                                .iter()
                                .map(|(text, commit)| Row {
                                    text: label(std::path::Path::new(text)),
                                    action: commit.clone().map(RowAction::Commit),
                                })
                                .collect();
                            section(&mut rows, *s, heading.clone(), body);
                        }
                    }
                }
                "magit-insert-bisect-log" => {
                    for (s, _, _) in &self.snapshot.extra.sequences {
                        if *s != Section::BisectLog {
                            continue;
                        }
                        let mut body = vec![];
                        for (idx, (cmd, details)) in
                            self.snapshot.extra.bisect_log.iter().enumerate()
                        {
                            let open = self.open_bisect_items.contains(&idx);
                            let suffix = if !open && !details.is_empty() {
                                indicator.as_str()
                            } else {
                                ""
                            };
                            body.push(Row {
                                text: format!("{}{suffix}", label(std::path::Path::new(cmd))),
                                action: Some(RowAction::BisectItem(idx)),
                            });
                            if open {
                                for (line, commit) in details {
                                    body.push(Row {
                                        text: label(std::path::Path::new(line)),
                                        action: commit.clone().map(RowAction::Commit),
                                    });
                                }
                            }
                        }
                        for (line, commit) in &self.snapshot.extra.bisect_tail {
                            body.push(Row {
                                text: label(std::path::Path::new(line)),
                                action: commit.clone().map(RowAction::Commit),
                            });
                        }
                        let n = self.snapshot.extra.bisect_log.len();
                        let h = if show_counts {
                            format!("Bisect Log ({n})")
                        } else {
                            "Bisect Log".into()
                        };
                        section(&mut rows, *s, h, body);
                    }
                }
                "magit-insert-untracked-files"
                | "magit-insert-unstaged-changes"
                | "magit-insert-staged-changes" => {
                    let s = match hook_fn.as_str() {
                        "magit-insert-untracked-files" => Section::Untracked,
                        "magit-insert-unstaged-changes" => Section::Unstaged,
                        _ => Section::Staged,
                    };
                    // Conflicted paths are "unmerged" in both change sections.
                    let entries: Vec<_> = self
                        .snapshot
                        .entries
                        .iter()
                        .filter(|e| {
                            (s.contains(e) || e.conflict && s != Section::Untracked)
                                && matches_filter(&e.path)
                        })
                        .collect();
                    if entries.is_empty() {
                        continue;
                    }
                    let count = entries.len();
                    let limit = if s == Section::Untracked {
                        options::int("magit-status-file-list-limit", 100).max(0) as usize
                    } else {
                        usize::MAX
                    };
                    let mut body = vec![];
                    for e in entries.iter().take(limit) {
                        let name = e.old_path.as_ref().map_or_else(
                            || label(&e.path),
                            |old| format!("{} -> {}", label(old), label(&e.path)),
                        );
                        if s == Section::Untracked {
                            body.push(Row {
                                text: name,
                                action: Some(RowAction::File(e.path.clone(), s)),
                            });
                            continue;
                        }
                        let staged = s == Section::Staged;
                        let key = (e.path.clone(), staged);
                        let expanded = self.expanded.contains(&key);
                        let xy = e.xy.as_bytes();
                        let word = if e.conflict {
                            "unmerged"
                        } else {
                            status_word(xy[usize::from(!staged)])
                        };
                        // A staged conflict has no diff to show.
                        let more = if expanded || e.conflict && staged {
                            ""
                        } else {
                            indicator.as_str()
                        };
                        body.push(Row {
                            text: format!("{word:<11}{name}{more}"),
                            action: Some(RowAction::File(
                                e.path.clone(),
                                if e.conflict { Section::Conflicts } else { s },
                            )),
                        });
                        if expanded && let Some(d) = self.diffs.get(&key) {
                            body.extend(file_body(
                                d,
                                &e.path,
                                staged,
                                &self.closed_hunks,
                                &indicator,
                            ));
                        }
                    }
                    if count > limit {
                        body.push(Row {
                            text: format!("{} files not listed", count - limit),
                            action: None,
                        });
                    }
                    let heading = if show_counts {
                        format!("{} ({count})", s.name())
                    } else {
                        s.name().to_owned()
                    };
                    section(&mut rows, s, heading, body);
                }
                "magit-insert-tracked-files" => {
                    emit_file_list(&mut rows, Section::Tracked, &self.snapshot.extra.tracked);
                }
                "magit-insert-ignored-files" => {
                    emit_file_list(&mut rows, Section::Ignored, &self.snapshot.extra.ignored);
                }
                "magit-insert-assume-unchanged-files" => {
                    emit_file_list(
                        &mut rows,
                        Section::AssumeUnchanged,
                        &self.snapshot.extra.assume_unchanged,
                    );
                }
                "magit-insert-skip-worktree-files" => {
                    emit_file_list(
                        &mut rows,
                        Section::SkipWorktree,
                        &self.snapshot.extra.skip_worktree,
                    );
                }
                "magit-insert-stashes" => {
                    if !self.snapshot.extra.stashes.is_empty() {
                        let body: Vec<Row> = self
                            .snapshot
                            .extra
                            .stashes
                            .iter()
                            .map(|stash| Row {
                                text: format!(
                                    "{} {}",
                                    stash.selector,
                                    label(std::path::Path::new(&stash.subject))
                                ),
                                action: Some(RowAction::Stash(stash.clone())),
                            })
                            .collect();
                        let n = body.len();
                        let heading = if show_counts {
                            format!("Stashes ({n})")
                        } else {
                            "Stashes".into()
                        };
                        section(&mut rows, Section::Stashes, heading, body);
                    }
                }
                "magit-insert-unpushed-to-pushremote" => {
                    for (s, heading, commits) in &self.snapshot.extra.logs {
                        if *s == Section::UnpushedPush {
                            emit_log(&mut rows, *s, heading, commits);
                        }
                    }
                }
                "magit-insert-unpushed-to-upstream-or-recent"
                | "magit-insert-unpushed-to-upstream" => {
                    for (s, heading, commits) in &self.snapshot.extra.logs {
                        if *s == Section::UnpushedUpstream
                            && (hook_fn == "magit-insert-unpushed-to-upstream-or-recent"
                                || heading != "Recent commits")
                        {
                            emit_log(&mut rows, *s, heading, commits);
                        }
                    }
                }
                "magit-insert-recent-commits" => {
                    emit_log(
                        &mut rows,
                        Section::Recent,
                        "Recent commits",
                        &self.snapshot.extra.recent_only,
                    );
                }
                "magit-insert-unpulled-from-pushremote" => {
                    for (s, heading, commits) in &self.snapshot.extra.logs {
                        if *s == Section::UnpulledPush {
                            emit_log(&mut rows, *s, heading, commits);
                        }
                    }
                }
                "magit-insert-unpulled-from-upstream" => {
                    for (s, heading, commits) in &self.snapshot.extra.logs {
                        if *s == Section::UnpulledUpstream {
                            emit_log(&mut rows, *s, heading, commits);
                        }
                    }
                }
                _ => {}
            }
        }
        self.labelled = status_labelled;
        self.rows = rows;
    }
    pub fn selection(&self, action: &Option<RowAction>, fallback: usize) -> usize {
        // A commit can appear in several sections: keep the occurrence nearest
        // the previous position.
        action
            .as_ref()
            .and_then(|a| {
                (0..self.rows.len())
                    .filter(|&i| self.rows[i].action.as_ref() == Some(a))
                    .min_by_key(|&i| i.abs_diff(fallback))
            })
            .unwrap_or(fallback.min(self.rows.len().saturating_sub(1)))
    }
}
/// Buffers whose keys include Alt bindings (Magit, blame, todo, drafts, menus).
pub fn wants_alt(ed: &Editor) -> bool {
    ed.magit.is_some()
        || ed.magit_menu.is_some()
        || ed.blame.is_some()
        || ed.rebase_todo.is_some()
        || ed.commit_repo.is_some()
}
/// A menu key as entries spell it: "a", or "C-a" for a control key.
fn menu_key_name(k: &Key) -> String {
    match k.code {
        KeyCode::Char(c) if k.ctrl => format!("C-{c}"),
        KeyCode::Char(c) => c.to_string(),
        KeyCode::Tab => "C-i".into(),
        _ => String::new(),
    }
}
/// Intercept the extra prefix and component-local keys before Vim editing.
pub fn key(ed: &mut Editor, k: Key) -> bool {
    if let Mode::Pick(picker) = &ed.mode
        && picker.kind == crate::pick::Kind::MagitMenu
    {
        let menu = ed.magit_menu.unwrap_or('*');
        let entries = shown_entries(ed, menu);
        let all_entries = menu_entries(menu);
        // C-c cancels unless the menu binds it (git-commit-insert-trailer).
        let cancel_c = k == Key::ctrl('c') && !entries.iter().any(|e| e.0 == "C-c");
        if k.is(KeyCode::Esc) || k == Key::ctrl('g') || cancel_c {
            if ed.magit_menu_help {
                ed.magit_menu_help = false;
                ed.vim.pending.clear();
                ed.set_msg(menu_help(menu).unwrap_or(HELP));
                return true;
            }
            ed.mode = Mode::Normal;
            ed.magit_menu = None;
            ed.magit_history_pos = None;
            ed.magit_visual_commits = None;
            ed.magit_visual_lines = None;
            ed.magit_visual_branches = None;
            ed.magit_visual_tags = None;
            ed.magit_prefix = 0;
            ed.magit_branch_scope = None;
            ed.magit_branch_scope_ready = false;
            ed.magit_remote_scope = None;
            ed.magit_remote_scope_ready = false;
            ed.magit_net_desc.clear();
            ed.magit_net_hidden.clear();
            ed.magit_config_labels.clear();
            ed.magit_reopen_menu = None;
            ed.vim.pending.clear();
            ed.msg = None;
            // Cancelling a menu discards unsaved one-shot toggles so subsequent direct
            // `:Magit` calls or shortcuts never inherit aborted options.
            let am = arg_menu(menu);
            ed.magit_menus_init.remove(&am);
            let saved = saved_or_default_arguments(ed, am);
            set_menu_arguments(ed, am, &saved);
            return true;
        }
        // Universal prefix argument inside a Magit menu (C-u / C-u C-u).
        if ed.vim.pending.is_empty() && !ed.magit_menu_help && k == Key::ctrl('u') {
            ed.magit_prefix = ed.magit_prefix.saturating_add(1).min(2);
            ed.set_msg(if ed.magit_prefix >= 2 {
                "C-u C-u"
            } else {
                "C-u"
            });
            return true;
        }
        // transient-history-prev / -next: M-p / M-n (and C-x p / C-x n below).
        if k.alt && !k.ctrl && matches!(k.code, KeyCode::Char('p' | 'n')) {
            ed.vim.pending.clear();
            if ed.magit_menu_help {
                ed.magit_menu_help = false;
                let (key, cmd) = if k.code == KeyCode::Char('p') {
                    ("M-p", "transient-history-prev")
                } else {
                    ("M-n", "transient-history-next")
                };
                ed.set_msg(format!("{key}: step argument history ({cmd})"));
            } else {
                transient_history_step(ed, menu, k.code == KeyCode::Char('p'));
            }
            return true;
        }
        // transient-help: C-h then a suffix key describes that suffix without leaving.
        if ed.vim.pending.is_empty() && k == Key::ctrl('h') {
            if ed.magit_menu_help {
                ed.magit_menu_help = false;
                ed.set_msg(menu_help(menu).unwrap_or(HELP));
            } else {
                ed.magit_menu_help = true;
                ed.set_msg("Help for suffix (press key, C-h for menu, Esc to cancel): ");
            }
            return true;
        }
        let lookup = if ed.magit_menu_help {
            &all_entries
        } else {
            &entries
        };
        // Keys typed so far: "-f", "am", "C-a" (control keys spelled C-x; Tab == C-i).
        let typed =
            (matches!(k.code, KeyCode::Char(_) if !k.alt) || k.code == KeyCode::Tab).then(|| {
                let mut s: String = ed.vim.pending.iter().map(menu_key_name).collect();
                s.push_str(&menu_key_name(&k));
                s
            });
        if let Some(t) = &typed
            && !lookup.iter().any(|e| e.0 == t)
            && ((!ed.magit_menu_help && t == "C-x")
                || lookup.iter().any(|e| e.0.starts_with(t.as_str())))
        {
            ed.vim.pending.push(k);
            return true;
        }
        if ed.magit_menu_help {
            ed.magit_menu_help = false;
            ed.vim.pending.clear();
            if let Some(key) = typed
                && let Some(entry) = all_entries.iter().find(|e| e.0 == key)
            {
                let cmd = commands::suffix_name(menu, entry.0, &entry.3);
                let lvl = suffix_level(ed, menu, entry.0);
                ed.set_msg(format!("{}: {} ({cmd}, level {lvl})", entry.0, entry.2));
            } else {
                ed.set_msg("No suffix for that key");
            }
            return true;
        }
        let suffix = if k.is(KeyCode::Enter) {
            picker
                .rows
                .get(picker.sel)
                .and_then(|r| entries.get(r.line))
                .map(|entry| entry.0.to_owned())
        } else {
            typed
        };
        if let Some(suffix) = suffix {
            ed.vim.pending.clear();
            let found = entries.into_iter().find(|(key, ..)| *key == suffix);
            let transient = match suffix.as_str() {
                "C-xs" => Some(Action::TransientSet(false)),
                "C-xC-s" => Some(Action::TransientSet(true)),
                "C-xp" => {
                    transient_history_step(ed, menu, true);
                    return true;
                }
                "C-xn" => {
                    transient_history_step(ed, menu, false);
                    return true;
                }
                // transient-set-level: prefix level (1-7) or a suffix key.
                "C-xl" => {
                    ed.mode = Mode::Normal;
                    ed.magit_menu = None;
                    ed.magit_visual_tags = None;
                    prompt(ed, Prompt::MenuLevel(menu, None));
                    return true;
                }
                _ => None,
            };
            if let Some(action) = found.map(|e| e.3).or(transient) {
                coverage::record("action", &format!("{action:?}"));
                if matches!(action, Action::CycleOption("--")) && arg_menu(menu) == 'l' {
                    coverage::record("action", "CycleOption(\"--*-order\")");
                }
                if let Action::ToggleOption(opt) = action {
                    coverage::record(
                        "action",
                        &format!("ToggleOption({:?}, {:?})", opt.menu(), opt.argument()),
                    );
                }
                if let Action::TransientSet(save) = action {
                    ed.mode = Mode::Normal;
                    ed.magit_menu = None;
                    ed.magit_prefix = 0;
                    ed.magit_visual_tags = None;
                    let am = arg_menu(menu);
                    // Strip buffer-local `-- <files>` filters so setting/saving defaults
                    // from `'D'` or `'R'` never pollutes global diff/log defaults.
                    let args: Vec<String> = menu_arguments(ed, am)
                        .into_iter()
                        .filter(|a| !a.starts_with("-- "))
                        .collect();
                    ed.magit_set.insert(am, args.clone());
                    match save.then(|| save_values(am, &args)) {
                        Some(Err(e)) => {
                            return {
                                ed.set_err(e);
                                true
                            };
                        }
                        Some(Ok(())) => ed.set_msg("Saved"),
                        None => ed.set_msg("Set"),
                    }
                    // magit-diff-refresh and magit-log-refresh also refresh.
                    ed.pending_effect = match menu {
                        'D' => Some(ExEffect::Magit(Action::DiffRefresh(diff::Refresh::Buffer))),
                        'R' => Some(ExEffect::Magit(Action::LogRefresh)),
                        _ => None,
                    };
                    return true;
                }
                if let Action::CycleOption(prefix) = action {
                    cycle_choice(ed, arg_menu(menu), prefix);
                    // magit-pull :incompatible --ff-only with rebasing choices.
                    if ed.magit_options.iter().any(
                        |o| matches!(o, MenuOption::Choice(_, "--rebase=", v) if *v != "false"),
                    ) {
                        ed.magit_options.remove(&MenuOption::PullFfOnly);
                    }
                    crate::pick::magit_menu(ed, menu);
                    return true;
                }
                if let Action::ReadOption(prefix) = action {
                    // transient-infix-read: a set option is unset, else read.
                    if ed.magit_values.remove(&(arg_menu(menu), prefix)).is_none() {
                        ed.mode = Mode::Normal;
                        ed.magit_menu = None;
                        prompt(ed, Prompt::OptionValue(menu, prefix));
                    } else {
                        if ed.commit_repo.is_some() && arg_menu(menu) == 'C' {
                            ed.commit_args = commit_arguments(ed);
                        }
                        crate::pick::magit_menu(ed, menu);
                    }
                    return true;
                }
                if let Action::ToggleOption(option) = action {
                    if !ed.magit_options.remove(&option) {
                        ed.magit_options.insert(option);
                    }
                    for (a, b) in [
                        (MenuOption::CherryFf, MenuOption::CherryX),
                        (MenuOption::RevertEdit, MenuOption::RevertNoEdit),
                        (
                            MenuOption::Switch('l', "--merges"),
                            MenuOption::Switch('l', "--no-merges"),
                        ),
                        (
                            MenuOption::Switch('l', "--dense"),
                            MenuOption::Switch('l', "--sparse"),
                        ),
                        (
                            MenuOption::Switch('l', "--graph"),
                            MenuOption::Switch('l', "--reverse"),
                        ),
                        (
                            MenuOption::Switch('y', "--merged"),
                            MenuOption::Switch('y', "--no-merged"),
                        ),
                    ] {
                        if option == a {
                            ed.magit_options.remove(&b);
                        }
                        if option == b {
                            ed.magit_options.remove(&a);
                        }
                    }
                    // Menu 'y' mutual exclusions between --merged/--no-merged switches and values.
                    if matches!(
                        option,
                        MenuOption::Switch('y', "--merged")
                            | MenuOption::Switch('y', "--no-merged")
                    ) {
                        ed.magit_values.remove(&('y', "--merged="));
                        ed.magit_values.remove(&('y', "--no-merged="));
                    }
                    if option == MenuOption::MergeFfOnly {
                        ed.magit_options.remove(&MenuOption::MergeNoFf);
                    }
                    if option == MenuOption::MergeNoFf {
                        ed.magit_options.remove(&MenuOption::MergeFfOnly);
                    }
                    if option == MenuOption::PullFfOnly {
                        ed.magit_options.retain(
                            |o| !matches!(o, MenuOption::Choice(_, "--rebase=", v) if *v != "false"),
                        );
                    }
                    if option == MenuOption::StashAll {
                        ed.magit_options.remove(&MenuOption::StashUntracked);
                    }
                    if option == MenuOption::StashUntracked {
                        ed.magit_options.remove(&MenuOption::StashAll);
                    }
                    if option == MenuOption::Switch('Q', "--all") {
                        ed.magit_options
                            .remove(&MenuOption::Switch('Q', "--include-untracked"));
                    }
                    if option == MenuOption::Switch('Q', "--include-untracked") {
                        ed.magit_options.remove(&MenuOption::Switch('Q', "--all"));
                    }
                    if option == MenuOption::Switch('Q', "--keep-index") {
                        ed.magit_options
                            .remove(&MenuOption::Switch('Q', "--no-keep-index"));
                    }
                    if option == MenuOption::Switch('Q', "--no-keep-index") {
                        ed.magit_options
                            .remove(&MenuOption::Switch('Q', "--keep-index"));
                    }
                    if ed.commit_repo.is_some() && option.menu() == 'C' {
                        ed.commit_args = commit_arguments(ed);
                    }
                    crate::pick::magit_menu(ed, menu);
                    return true;
                }
                if !matches!(action, Action::Menu(_)) {
                    let am = arg_menu(menu);
                    let cur_args = menu_arguments(ed, am);
                    if !cur_args.is_empty() || !default_arguments(am).is_empty() {
                        record_transient_history(ed, am, cur_args);
                    }
                }
                ed.mode = Mode::Normal;
                ed.magit_menu = None;
                ed.magit_history_pos = None;
                ed.magit_menu_help = false;
                if action == Action::BlameQuit {
                    blame::quit(ed);
                } else if action == Action::BlameCycle {
                    blame::cycle(ed);
                } else if let Action::Menu('c') = action {
                    // magit-branch-configure: prompt for branch scope when invoked from
                    // magit-branch with magit-branch-direct-configure = true; otherwise
                    // route through Session so C-u and detached HEAD are always checked.
                    if menu == 'b' && options::flag("magit-branch-direct-configure", true) {
                        ed.magit_prefix = 0;
                        ed.pending_effect =
                            Some(ExEffect::Magit(Action::Branch(branch::Op::ConfigureScope)));
                    } else {
                        ed.pending_effect = Some(ExEffect::Magit(Action::Menu('c')));
                    }
                } else if let Action::Menu('e') = action {
                    // magit-remote-configure: prompt for remote scope when invoked from
                    // magit-remote with magit-remote-direct-configure = true; otherwise
                    // route through Session so C-u and missing current remote are checked.
                    if menu == 'O' && options::flag("magit-remote-direct-configure", true) {
                        ed.magit_prefix = 0;
                        ed.pending_effect =
                            Some(ExEffect::Magit(Action::Remote(remote::Op::ConfigureScope)));
                    } else {
                        ed.pending_effect = Some(ExEffect::Magit(Action::Menu('e')));
                    }
                } else if let Action::Menu(next_menu) = action {
                    ed.magit_prefix = 0;
                    ed.magit_visual_tags = None;
                    ed.magit_branch_scope = None;
                    ed.magit_branch_scope_ready = false;
                    ed.magit_remote_scope = None;
                    ed.magit_remote_scope_ready = false;
                    ed.magit_net_desc.clear();
                    ed.magit_net_hidden.clear();
                    ed.magit_config_labels.clear();
                    open_menu(ed, next_menu);
                } else {
                    if let Action::Configure(ref op) = action
                        && matches!(menu, 'b' | 'c' | 'O' | 'e' | 'P')
                        && configure::is_transient_var(op)
                    {
                        ed.magit_reopen_menu = Some(menu);
                    } else if menu == 'N'
                        && matches!(
                            action,
                            Action::Notes(
                                notes::Op::NotesRef(_)
                                    | notes::Op::DisplayRef(_)
                                    | notes::Op::NotesRefOrCommit
                            )
                        )
                        && !(action == Action::Notes(notes::Op::NotesRefOrCommit)
                            && ed.magit_net_desc.get(&('N', "c")).map(String::as_str)
                                == Some("Commit merge"))
                    {
                        ed.magit_reopen_menu = Some('N');
                    } else if !matches!(action, Action::Configure(_)) {
                        ed.magit_branch_scope = None;
                        ed.magit_branch_scope_ready = false;
                        ed.magit_remote_scope = None;
                        ed.magit_remote_scope_ready = false;
                    }
                    ed.pending_effect = Some(ExEffect::Magit(action));
                }
            } else {
                ed.set_err("unknown Git menu key");
            }
            return true;
        }
        return false;
    }
    // Visual-mode region operations in Magit buffers (stashes drop, stage,
    // unstage, discard, reverse, apply).
    if let Some((lo, hi)) = ed.visual_lines()
        && !k.ctrl
        && !k.alt
        && let Some(view) = ed.magit.as_ref().filter(|v| !v.text_mode)
    {
        let visual_only_tags = || -> Option<Vec<String>> {
            if !matches!(view.kind, Kind::Refs(..) | Kind::Tags) {
                return None;
            }
            let mut tags = Vec::new();
            for line in lo..=hi {
                let r = view.refnames.get(&line)?;
                let t = r.strip_prefix("refs/tags/")?;
                tags.push(t.to_owned());
            }
            (!tags.is_empty()).then_some(tags)
        };
        if k == Key::ch('x') {
            if let Some(tags) = visual_only_tags() {
                ed.mode = Mode::Normal;
                ed.pending_effect = Some(ExEffect::Magit(Action::Tag(tag::Op::DeleteMany(tags))));
                return true;
            }
            if matches!(view.kind, Kind::Refs(..)) {
                let branches: Vec<String> = (lo..=hi)
                    .filter_map(|line| view.refnames.get(&line))
                    .filter(|r| r.starts_with("refs/heads/") || r.starts_with("refs/remotes/"))
                    .cloned()
                    .collect();
                if !branches.is_empty() {
                    ed.mode = Mode::Normal;
                    ed.pending_effect = Some(ExEffect::Magit(Action::Branch(
                        branch::Op::DeleteMany(branches, false),
                    )));
                    return true;
                }
            }
            let stashes: Vec<workflows::Stash> = (lo..=hi)
                .filter_map(|line| match view.action_at(line) {
                    Some(RowAction::Stash(s)) => Some(s),
                    _ => None,
                })
                .collect();
            if !stashes.is_empty() {
                ed.mode = Mode::Normal;
                ed.pending_effect = Some(ExEffect::Magit(Action::StashOp(stash::Op::DropMany(
                    stashes,
                ))));
                return true;
            }
        }
        if k == Key::ch('t')
            && let Some(tags) = visual_only_tags()
        {
            ed.magit_visual_tags = Some(tags);
            ed.mode = Mode::Normal;
            open_menu(ed, 't');
            return true;
        }
        if k == Key::ch('b') {
            if matches!(view.kind, Kind::Refs(..)) {
                let branches: Vec<String> = (lo..=hi)
                    .filter_map(|line| view.refnames.get(&line))
                    .filter(|r| r.starts_with("refs/heads/") || r.starts_with("refs/remotes/"))
                    .cloned()
                    .collect();
                if !branches.is_empty() {
                    ed.magit_visual_branches = Some(branches);
                    ed.mode = Mode::Normal;
                    open_menu(ed, 'b');
                    return true;
                }
            }
            let commits: Vec<String> = (lo..=hi)
                .filter_map(|line| match view.action_at(line) {
                    Some(RowAction::Commit(id)) => Some(id),
                    _ => None,
                })
                .collect();
            if !commits.is_empty() {
                ed.magit_visual_commits = Some(commits);
                ed.mode = Mode::Normal;
                open_menu(ed, 'b');
                return true;
            }
        }
        if matches!(k.char(), Some('a' | 'A' | '_')) {
            let commits: Vec<String> = (lo..=hi)
                .filter_map(|line| match view.action_at(line) {
                    Some(RowAction::Commit(id)) => Some(id),
                    _ => None,
                })
                .collect();
            if !commits.is_empty() {
                ed.magit_visual_commits = Some(commits);
                ed.mode = Mode::Normal;
                match k.char() {
                    Some('a') => {
                        ed.pending_effect =
                            Some(ExEffect::Magit(Action::Sequence(sequence::Op::StrictApply)));
                    }
                    Some('A') => open_menu(ed, 'x'),
                    Some('_') => open_menu(ed, 'v'),
                    _ => unreachable!(),
                }
                return true;
            }
        }
        let region_kind = match k.char() {
            Some('s') => Some(apply::RegionKind::Stage),
            Some('u') => Some(apply::RegionKind::Unstage),
            Some('x') => Some(apply::RegionKind::Discard),
            Some('-') => Some(apply::RegionKind::Reverse),
            Some('a') => Some(apply::RegionKind::Apply),
            _ => None,
        };
        if let Some(kind) = region_kind {
            ed.mode = Mode::Normal;
            ed.pending_effect = Some(ExEffect::Magit(Action::Region(kind, lo, hi)));
            return true;
        }
    }
    // Visual-mode `Space m` in a source file buffer captures the selected line range
    // for `magit-log-buffer-file` (`Space m L` -> `git log -L start,end:file`).
    // Never intercept `Space` itself (Vim handles it in Visual & Select modes) and
    // never clear `ed.vim.pending` for non-`m` keys so `Space <other>` stays a safe no-op.
    if let Some((lo, hi)) = ed.visual_lines()
        && !ed.vim.select
        && ed.magit.is_none()
        && ed.zap.is_none()
        && ed.explain.is_none()
        && ed.vim.pending == [Key::ch(' ')]
        && k.char() == Some('m')
    {
        ed.vim.pending.clear();
        ed.magit_visual_lines = Some((lo, hi));
        ed.mode = Mode::Normal;
        open_menu(ed, '*');
        return true;
    }
    // git-commit-mode keys in a commit draft work in both Normal and Insert mode
    // (C-c chords and M-p/M-n/M-k/M-j; gk/gj remain Normal-only inside message::key).
    if ed.zap.is_none() && ed.explain.is_none() && message::key(ed, k) {
        return true;
    }
    // Overlays that keep Normal mode (word-jump, explain) own their keys.
    if ed.mode != Mode::Normal || ed.zap.is_some() || ed.explain.is_some() {
        return false;
    }
    if ed.vim.pending == [Key::ch(' ')] && k.char() == Some('m') {
        ed.vim.pending.clear();
        open_menu(ed, '*');
        return true;
    }
    // smerge's C-c ^ keys on a conflict in a file buffer (never steal C-c from git-rebase-mode).
    if ed.rebase_todo.is_none() && smerge::key(ed, k) {
        return true;
    }
    if ed.magit.is_none() {
        return false;
    }
    // magit-repolist-mode (and magit-submodule-list-mode, derived from it)
    // under evil-collection: RET m u f and g r; Vim has every other key.
    if ed
        .magit
        .as_ref()
        .is_some_and(|v| matches!(v.kind, Kind::Repos | Kind::Modules))
    {
        let action = match (ed.vim.pending.as_slice(), k.code, k.ctrl || k.alt) {
            ([g], KeyCode::Char('r'), false) if *g == Key::ch('g') => Some(Action::Refresh),
            ([], KeyCode::Enter, false) => Some(Action::Visit),
            ([], KeyCode::Char('m'), false) => Some(Action::RepolistMark(true)),
            ([], KeyCode::Char('u'), false) => Some(Action::RepolistMark(false)),
            ([], KeyCode::Char('f'), false) => Some(Action::RepolistFetch),
            ([], KeyCode::Char('q'), false) => Some(Action::Return),
            _ => None,
        };
        let Some(action) = action else {
            return false;
        };
        ed.vim.pending.clear();
        ed.pending_effect = Some(ExEffect::Magit(action));
        return true;
    }
    // evil-collection-magit-toggle-text-mode: C-t or \ in every Magit section mode.
    if ed.vim.pending.is_empty() && (k == Key::ctrl('t') || k == Key::ch('\\')) {
        ed.pending_effect = Some(ExEffect::Magit(Action::ToggleTextMode));
        return true;
    }
    if ed.magit.as_ref().is_some_and(|v| v.text_mode) {
        return false;
    }
    // evil-collection's status jumpers: gz gn gu gs, gfu gfp, gpu gpp.
    if ed.magit.as_ref().is_some_and(|v| v.kind == Kind::Status) && !k.ctrl && !k.alt {
        let target = match (ed.vim.pending.as_slice(), k.char()) {
            ([g], Some(c @ ('f' | 'p'))) if *g == Key::ch('g') => {
                ed.vim.pending.push(Key::ch(c));
                return true;
            }
            ([g], Some('t')) if *g == Key::ch('g') => {
                ed.vim.pending.clear();
                ed.pending_effect = Some(ExEffect::Magit(Action::Jump("Tracked files")));
                return true;
            }
            ([g], Some('z')) if *g == Key::ch('g') => Some(Section::Stashes),
            ([g], Some('n')) if *g == Key::ch('g') => Some(Section::Untracked),
            ([g], Some('u')) if *g == Key::ch('g') => Some(Section::Unstaged),
            ([g], Some('s')) if *g == Key::ch('g') => Some(Section::Staged),
            ([g, f], Some('u')) if *g == Key::ch('g') && *f == Key::ch('f') => {
                Some(Section::UnpulledUpstream)
            }
            ([g, f], Some('p')) if *g == Key::ch('g') && *f == Key::ch('f') => {
                Some(Section::UnpulledPush)
            }
            ([g, p], Some('u')) if *g == Key::ch('g') && *p == Key::ch('p') => {
                Some(Section::UnpushedUpstream)
            }
            ([g, p], Some('p')) if *g == Key::ch('g') && *p == Key::ch('p') => {
                Some(Section::UnpushedPush)
            }
            ([g, _], _) if *g == Key::ch('g') => {
                ed.vim.pending.clear();
                return true;
            }
            _ => None,
        };
        if let Some(section) = target {
            ed.vim.pending.clear();
            coverage::record("action", &format!("{:?}", Action::Jump(section.name())));
            let row = ed.magit.as_ref().and_then(|v| {
                v.rows
                    .iter()
                    .position(|r| r.action == Some(RowAction::Section(section)))
            });
            match row {
                Some(line) => ed.set_cursor(line, 0),
                None => ed.set_msg(format!("Section \"{}\" wasn't found", section.name())),
            }
            return true;
        }
    }
    // magit-section movement (evil-collection): C-j/C-k sections, gj gk ] [
    // M-j M-k siblings, gh parent; z folds.
    let code = match k.code {
        KeyCode::Char(c) => Some(c),
        _ => None,
    };
    if !k.ctrl || matches!(code, Some('j' | 'k')) {
        let pending = ed.vim.pending.clone();
        let mv = match (pending.as_slice(), code, k.ctrl, k.alt) {
            // evil-collection takes C-j back from the file and hunk maps.
            ([], Some('j'), true, false) => Some(Move::Next),
            ([], Some('k'), true, false) => Some(Move::Prev),
            ([], Some('[' | ']'), false, false) => {
                ed.vim.pending = vec![k];
                return true;
            }
            ([b], Some(']'), false, false) if *b == Key::ch(']') => Some(Move::NextSibling),
            ([b], Some('['), false, false) if *b == Key::ch('[') => Some(Move::PrevSibling),
            // Vim's other [ and ] keys mean nothing in a Magit buffer.
            ([b], _, _, _) if *b == Key::ch('[') || *b == Key::ch(']') => {
                ed.vim.pending.clear();
                return true;
            }
            ([], Some('j' | 'n'), false, true) => Some(Move::NextSibling),
            ([], Some('k' | 'p'), false, true) => Some(Move::PrevSibling),
            ([g], Some('j'), false, false) if *g == Key::ch('g') => Some(Move::NextSibling),
            ([g], Some('k'), false, false) if *g == Key::ch('g') => Some(Move::PrevSibling),
            ([g], Some('h'), false, false) if *g == Key::ch('g') => Some(Move::Up),
            ([], Some('^'), false, false) => Some(Move::Up),
            _ => None,
        };
        if let Some(mv) = mv {
            ed.vim.pending.clear();
            section_move(ed, mv);
            return true;
        }
        // magit-section-show-level-N (1-4, around point) and -all (M-1..M-4);
        // evil-collection's z fold keys are off by default (use-z-for-folds).
        let fold = match (pending.as_slice(), code, k.ctrl, k.alt) {
            // magit-mode-map binds 1-4 in every Magit buffer (no counts).
            ([], Some(c @ '1'..='4'), false, alt) => {
                let n = c as u8 - b'0';
                Some(Action::Fold(if alt {
                    Fold::Level(n)
                } else {
                    Fold::LevelHere(n)
                }))
            }
            _ => None,
        };
        if let Some(fold) = fold {
            ed.pending_effect = Some(ExEffect::Magit(fold));
            return true;
        }
    }
    // evil-collection (use-y-for-yank): ys copies the section value, yb the
    // buffer's revision, yr shows refs.
    let yank = match (ed.vim.pending.as_slice(), k.code) {
        ([y], KeyCode::Char(c @ ('s' | 'b' | 'r'))) if *y == Key::ch('y') && !k.ctrl && !k.alt => {
            Some(c)
        }
        ([], KeyCode::Char('w')) if k.alt && !k.ctrl => Some('b'),
        _ => None,
    };
    if yank.is_some() {
        ed.vim.pending.clear();
        // A commit also goes on magit-revision-stack (magit-pop-revision-stack).
        let value = match yank {
            Some('r') => {
                open_menu(ed, 'y');
                return true;
            }
            Some('s') => section_value(ed).map(|v| {
                let commit = matches!(
                    ed.magit
                        .as_ref()
                        .and_then(|view| view.action_at(ed.cur.line)),
                    Some(RowAction::Commit(_))
                );
                (v, commit)
            }),
            _ => buffer_revision(ed).map(|v| (v, true)),
        };
        // magit-copy-revision-abbreviated: the short hash.
        let value = match value {
            Some((v, true)) if options::flag("magit-copy-revision-abbreviated", false) => {
                let short = ed.magit.as_ref().and_then(|view| {
                    view.repo
                        .read(&[
                            "rev-parse",
                            "--short",
                            "--verify",
                            "-q",
                            "--end-of-options",
                            &v,
                        ])
                        .ok()
                        .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
                });
                Some((short.unwrap_or(v), true))
            }
            other => other,
        };
        if let Some((v, true)) = &value
            && let Some(view) = ed.magit.as_ref()
        {
            let root = view.repo.root.clone();
            ed.revision_stack.push((v.clone(), root));
        }
        copy_value(ed, value.map(|(v, _)| v));
        return true;
    }
    // magit-jump-to-diffstat-or-diff (gd in diff and commit buffers).
    if ed.vim.pending == [Key::ch('g')]
        && k.char() == Some('d')
        && ed.magit.as_ref().is_some_and(|v| {
            matches!(
                v.kind,
                Kind::Diff(..) | Kind::Patch(_) | Kind::StashPatch(..)
            )
        })
    {
        ed.vim.pending.clear();
        let view = ed.magit.as_ref().unwrap();
        let raw = view.raw_text();
        let lines: Vec<&str> = raw.lines().collect();
        let target = diff::stat_or_diff(&lines, view.raw_at(ed.cur.line).unwrap_or(0))
            .and_then(|r| view.row_of_raw(r));
        match target {
            Some(i) => ed.set_cursor(i, 0),
            None => ed.set_msg("No diffstat here"),
        }
        return true;
    }
    // magit-refresh-all (gR).
    if ed.vim.pending == [Key::ch('g')] && k.char() == Some('R') {
        ed.vim.pending.clear();
        ed.pending_effect = Some(ExEffect::Magit(Action::RefreshAll));
        return true;
    }
    if ed.vim.pending == [Key::ch('g')] && k.char() == Some('r') {
        ed.vim.pending.clear();
        ed.pending_effect = Some(ExEffect::Magit(Action::Refresh));
        return true;
    }
    // magit-log-move-to-parent (C-c C-n); in magit-log-select-mode C-c C-c
    // picks and C-c C-k aborts.
    if ed
        .magit
        .as_ref()
        .is_some_and(|v| matches!(v.kind, Kind::Log(..) | Kind::FileLog(..)))
    {
        let selecting = ed.magit.as_ref().is_some_and(|v| v.select.is_some());
        if ed.vim.pending.is_empty() && k == Key::ctrl('c') {
            ed.vim.pending = vec![k];
            return true;
        }
        if ed.vim.pending == [Key::ctrl('c'), Key::ch('^')] {
            ed.vim.pending.clear();
            let how = match (k.char(), k.is(KeyCode::Enter)) {
                (_, true) => Some(smerge::Keep::Current),
                (Some('u'), _) => Some(smerge::Keep::Upper),
                (Some('b'), _) => Some(smerge::Keep::Base),
                (Some('l'), _) => Some(smerge::Keep::Lower),
                (Some('a'), _) => Some(smerge::Keep::All),
                _ => None,
            };
            if let Some(how) = how {
                ed.pending_effect = Some(ExEffect::Magit(Action::Smerge(how)));
            }
            return true;
        }
        if ed.vim.pending == [Key::ctrl('c')] {
            if k == Key::ch('^') {
                ed.vim.pending.push(k);
                return true;
            }
            ed.vim.pending.clear();
            if k == Key::ctrl('n') {
                log_move_to_parent(ed);
            } else if k == Key::ctrl('r') {
                ed.pending_effect = Some(ExEffect::Magit(Action::NextReference(false)));
            } else if let KeyCode::Char(c @ ('e' | 'o' | 'w')) = k.code
                && k.ctrl
            {
                ed.pending_effect = Some(ExEffect::Magit(Action::Thing(c)));
            } else if !selecting && (k == Key::ctrl('b') || k == Key::ctrl('f')) {
                ed.pending_effect = Some(ExEffect::Magit(Action::Go(k == Key::ctrl('b'))));
            } else if selecting && k == Key::ctrl('c') {
                ed.pending_effect = Some(ExEffect::Magit(Action::SelectPick));
            } else if let Some(a) = c_c_key(ed, k) {
                ed.pending_effect = Some(ExEffect::Magit(a));
            } else if selecting && k == Key::ctrl('k') {
                ed.pending_effect = Some(ExEffect::Magit(Action::SelectQuit));
            }
            return true;
        }
        if selecting && ed.vim.pending.is_empty() && !k.ctrl && !k.alt {
            match k.char() {
                Some('.' | 'e') => {
                    ed.pending_effect = Some(ExEffect::Magit(Action::SelectPick));
                    return true;
                }
                Some('q') => {
                    ed.pending_effect = Some(ExEffect::Magit(Action::SelectQuit));
                    return true;
                }
                _ => {}
            }
        }
    }
    // magit-diff-mode-map and magit-mode-map: C-c C-b / C-c C-f go back
    // and forward, C-c C-r to the next reference; M-Tab cycles diffs.
    if ed
        .magit
        .as_ref()
        .is_some_and(|v| !matches!(v.kind, Kind::Log(..) | Kind::FileLog(..)))
    {
        if ed.vim.pending.is_empty() && k == Key::ctrl('c') {
            ed.vim.pending = vec![k];
            return true;
        }
        if ed.vim.pending == [Key::ctrl('c'), Key::ch('^')] {
            ed.vim.pending.clear();
            let how = match (k.char(), k.is(KeyCode::Enter)) {
                (_, true) => Some(smerge::Keep::Current),
                (Some('u'), _) => Some(smerge::Keep::Upper),
                (Some('b'), _) => Some(smerge::Keep::Base),
                (Some('l'), _) => Some(smerge::Keep::Lower),
                (Some('a'), _) => Some(smerge::Keep::All),
                _ => None,
            };
            if let Some(how) = how {
                ed.pending_effect = Some(ExEffect::Magit(Action::Smerge(how)));
            }
            return true;
        }
        if ed.vim.pending == [Key::ctrl('c')] {
            if k == Key::ch('^') {
                ed.vim.pending.push(k);
                return true;
            }
            ed.vim.pending.clear();
            let action = if k == Key::ctrl('r') {
                Some(Action::NextReference(false))
            } else if k == Key::ctrl('b') || k == Key::ctrl('f') {
                Some(Action::Go(k == Key::ctrl('b')))
            } else if k == Key::ctrl('t') {
                Some(Action::DiffTrace)
            } else if k == Key::ctrl('e') && diff_like(ed) {
                Some(Action::DiffEditHunk)
            } else if let KeyCode::Char(c @ ('e' | 'o' | 'w')) = k.code
                && k.ctrl
            {
                Some(Action::Thing(c))
            } else {
                c_c_key(ed, k)
            };
            if let Some(a) = action {
                ed.pending_effect = Some(ExEffect::Magit(a));
            }
            return true;
        }
    }
    // Emacs's C-x keys that Magit binds: g status, M-g dispatch, C-j dired,
    // C-w save the diff as a patch.
    if ed.vim.pending.is_empty() && k == Key::ctrl('x') {
        ed.vim.pending = vec![k];
        return true;
    }
    if ed.vim.pending == [Key::ctrl('x')] {
        ed.vim.pending.clear();
        let action = match (k.code, k.ctrl, k.alt) {
            (KeyCode::Char('g'), false, false) => Some(Action::Status),
            (KeyCode::Char('g'), false, true) => Some(Action::Menu('?')),
            (KeyCode::Char('j'), true, _) => Some(Action::DiredJump),
            (KeyCode::Char('w'), true, _) if diff_like(ed) => Some(Action::Patch(patch::Op::Save)),
            _ => None,
        };
        match action {
            Some(Action::Menu(m)) => open_menu(ed, m),
            Some(a) => ed.pending_effect = Some(ExEffect::Magit(a)),
            None => {}
        }
        return true;
    }
    // magit-section-cycle-global: three-state cycle (collapsed -> headings -> all).
    if ed.vim.pending.is_empty() && k.code == KeyCode::BackTab {
        ed.pending_effect = Some(ExEffect::Magit(Action::Fold(Fold::CycleGlobal)));
        return true;
    }
    // magit-section-cycle: three-state cycle for the section at point (C-Tab).
    if ed.vim.pending.is_empty() && k.ctrl && k.code == KeyCode::Tab {
        ed.pending_effect = Some(ExEffect::Magit(Action::Fold(Fold::Cycle)));
        return true;
    }
    if ed.magit.is_some() && k.alt && k.code == KeyCode::Tab {
        ed.pending_effect = Some(ExEffect::Magit(Action::CycleDiffs));
        return true;
    }
    if !ed.vim.pending.is_empty() {
        return false;
    }
    // magit-log-toggle-commit-limit (=) and -double-commit-limit (+);
    // works in Log, FileLog, Reflog, and Stashes buffers (evil-collection leaves - to revert).
    if let Some(view) = ed.magit.as_mut()
        && !k.ctrl
        && !k.alt
        && matches!(k.char(), Some('=' | '+'))
        && matches!(
            view.kind,
            Kind::Log(..) | Kind::FileLog(..) | Kind::Reflog(_) | Kind::Stashes
        )
    {
        let step_limit = |cur: Option<usize>, default_n: usize| -> Option<usize> {
            match (k.char(), cur) {
                (Some('='), Some(_)) => None,
                (Some('='), None) => Some(default_n),
                (_, Some(n)) => Some(n.saturating_mul(2)),
                (_, None) => Some(default_n),
            }
            .filter(|n| *n > 0)
        };
        match &mut view.kind {
            Kind::Log(_, args) => {
                let next = step_limit(log::limit(args), 256);
                *args = log::with_limit(args, next);
            }
            Kind::FileLog(_, follow) => {
                let cur_args = view.file_log_args.get_or_insert_with(|| {
                    if *follow {
                        vec!["-n256".into(), "--follow".into()]
                    } else {
                        vec!["-n256".into(), "--graph".into(), "--decorate".into()]
                    }
                });
                let next = step_limit(log::limit(cur_args), 256);
                *cur_args = log::with_limit(cur_args, next);
            }
            Kind::Reflog(_) => {
                let def = options::int("magit-reflog-limit", 256).max(1) as usize;
                let cur = view.reflog_limit.unwrap_or(Some(def));
                view.reflog_limit = Some(step_limit(cur, def));
            }
            Kind::Stashes => {
                let cur = view.stashes_limit;
                view.stashes_limit = step_limit(cur, 256);
            }
            _ => unreachable!(),
        }
        ed.pending_effect = Some(ExEffect::Magit(Action::Refresh));
        return true;
    }
    // magit-diff-less/more/default-context: = + ~ under evil-collection across
    // all magit-mode-map buffers (reflog/stashes reserve +/= for log commit limit).
    if let Some(view) = ed.magit.as_ref()
        && !k.ctrl
        && !k.alt
        && matches!(k.char(), Some('=' | '+' | '~'))
        && (k.char() == Some('~') || !matches!(view.kind, Kind::Reflog(_) | Kind::Stashes))
    {
        let count = 1;
        let delta = match k.char() {
            Some('=') => -1,
            Some('+') => 1,
            _ => 0,
        };
        ed.pending_effect = Some(ExEffect::Magit(Action::DiffContext(delta, count)));
        return true;
    }
    // magit-stashes-section-map: magit-delete-thing on Stashes heading is magit-stash-clear.
    if !k.ctrl
        && !k.alt
        && k.char() == Some('x')
        && ed
            .magit
            .as_ref()
            .is_some_and(|v| v.action_at(ed.cur.line) == Some(RowAction::Section(Section::Stashes)))
    {
        ed.pending_effect = Some(ExEffect::Magit(Action::StashOp(stash::Op::Clear)));
        return true;
    }
    // magit-stash-section-map: magit-cherry-apply, magit-cherry-pick and
    // magit-delete-thing become apply, pop and drop on stash items (and outside
    // file/hunk diffs in magit-stash-mode).
    if ed.magit.as_ref().is_some_and(|v| {
        let on_stashes_heading =
            v.action_at(ed.cur.line) == Some(RowAction::Section(Section::Stashes));
        !on_stashes_heading
            && (matches!(v.action_at(ed.cur.line), Some(RowAction::Stash(_)))
                || v.kind == Kind::Stashes
                || (matches!(v.kind, Kind::StashPatch(..)) && !v.in_diff(ed.cur.line)))
    }) {
        let action = match k.char() {
            Some('a') => Some(stash::Op::Apply),
            Some('A') => Some(stash::Op::Pop),
            Some('x') => Some(stash::Op::Drop),
            _ => None,
        };
        if let Some(action) = action {
            ed.pending_effect = Some(ExEffect::Magit(Action::StashOp(action)));
            return true;
        }
    }
    if k.alt && matches!(k.code, KeyCode::Char(_)) {
        return false;
    }
    let action = match k.code {
        KeyCode::Tab => Some(Action::Toggle),
        // evil-collection-magit-visit-worktree-file-on-return: in a file's
        // diff (or status hunk) RET visits the worktree file, S-RET the blob.
        KeyCode::Enter
            if !k.shift
                && (in_file_diff(ed)
                    || ed.magit.as_ref().is_some_and(|v| {
                        v.kind == Kind::Status
                            && matches!(v.action_at(ed.cur.line), Some(RowAction::Hunk(..)))
                    })) =>
        {
            Some(Action::VisitWorktree)
        }
        // magit-refs-set-show-commit-count.
        KeyCode::Char('y')
            if k.ctrl
                && ed
                    .magit
                    .as_ref()
                    .is_some_and(|v| matches!(v.kind, Kind::Refs(..))) =>
        {
            Some(Action::Refs(refs::Op::Count))
        }
        KeyCode::Enter => Some(Action::Visit),
        // magit-repolist-mode-map: m u f 5 (RET visits, as in every list).
        KeyCode::Char(c @ ('m' | 'u' | 'f' | '5'))
            if !k.ctrl && !k.alt && ed.magit.as_ref().is_some_and(|v| v.kind == Kind::Repos) =>
        {
            Some(match c {
                'm' => Action::RepolistMark(true),
                'u' => Action::RepolistMark(false),
                'f' => Action::RepolistFetch,
                _ => Action::RepolistFindFile,
            })
        }
        // magit-reflog-, refs- and cherry-mode-map: L is magit-margin-settings.
        KeyCode::Char('L')
            if !k.ctrl
                && !k.alt
                && ed.magit.as_ref().is_some_and(|v| {
                    matches!(
                        v.kind,
                        Kind::Reflog(_) | Kind::Refs(..) | Kind::Cherry(..) | Kind::Stashes
                    )
                }) =>
        {
            open_menu(ed, 'L');
            return true;
        }
        // magit-file- and hunk-section-map: & runs a shell command on the file
        // (elsewhere it is Vim's).
        KeyCode::Char('&')
            if !k.ctrl
                && !k.alt
                && ed.magit.as_ref().is_some_and(|v| {
                    matches!(
                        v.action_at(ed.cur.line),
                        Some(RowAction::File(..) | RowAction::Hunk(..))
                    )
                }) =>
        {
            Some(Action::AsyncShell)
        }
        // magit-diff-section-map: C on a file or hunk adds a changelog entry.
        KeyCode::Char('C')
            if !k.ctrl
                && !k.alt
                && (in_file_diff(ed)
                    || ed.magit.as_ref().is_some_and(|v| {
                        matches!(
                            v.action_at(ed.cur.line),
                            Some(RowAction::File(..) | RowAction::Hunk(..))
                        )
                    })) =>
        {
            Some(Action::CommitAddLog)
        }
        // magit-unstage on committed changes, with magit-unstage-committed t.
        KeyCode::Char('u')
            if !k.ctrl && ed.magit.as_ref().is_some_and(|v| committed_diff(&v.kind)) =>
        {
            Some(Action::ReverseInIndex)
        }
        // magit-stage / magit-unstage on a file, hunk, module or section, else
        // magit-stage-files / magit-unstage-files read the files.
        KeyCode::Char('s') if !k.ctrl => Some(
            if on_changes(ed, &[Section::Unstaged, Section::Untracked])
                || ed
                    .magit
                    .as_ref()
                    .is_some_and(|v| matches!(v.action_at(ed.cur.line), Some(RowAction::Module(_))))
            {
                Action::Stage
            } else {
                Action::Misc(misc::Op::StageFiles(false))
            },
        ),
        KeyCode::Char('u') if !k.ctrl => Some(
            if on_changes(ed, &[Section::Staged])
                || ed
                    .magit
                    .as_ref()
                    .is_some_and(|v| matches!(v.action_at(ed.cur.line), Some(RowAction::Module(_))))
            {
                Action::Unstage
            } else {
                Action::Misc(misc::Op::UnstageFiles)
            },
        ),
        // evil-collection: I stages an untracked file with intent to add.
        KeyCode::Char('I')
            if !k.ctrl
                && ed.magit.as_ref().is_some_and(|v| {
                    matches!(v.action_at(ed.cur.line), Some(RowAction::File(..)))
                }) =>
        {
            Some(Action::StageIntent)
        }
        // evil-collection: o reset quickly, ! run, | git command.
        KeyCode::Char('o') if !k.ctrl && !k.alt => Some(Action::Misc(misc::Op::ResetQuickly)),
        KeyCode::Char('!') if !k.ctrl && !k.alt => {
            open_menu(ed, '!');
            return true;
        }
        // evil-collection (use-$-for-end-of-line): ` shows the process buffer.
        KeyCode::Char('`') if !k.ctrl && !k.alt => Some(Action::ProcessBuffer),
        KeyCode::Char('|') if !k.ctrl && !k.alt => {
            Some(Action::Misc(misc::Op::GitCommand { topdir: false }))
        }
        // evil-collection: x discard (magit-delete-thing), - reverse,
        // S stage all modified, U unstage all.
        // magit-remote-section-map: R renames and x removes the remote on `Remote <name> (...)`.
        KeyCode::Char('R')
            if !k.ctrl
                && ed
                    .magit
                    .as_ref()
                    .is_some_and(|v| v.remote_headings.contains_key(&ed.cur.line)) =>
        {
            Some(Action::Remote(remote::Op::Rename))
        }
        KeyCode::Char('x')
            if !k.ctrl
                && ed
                    .magit
                    .as_ref()
                    .is_some_and(|v| v.remote_headings.contains_key(&ed.cur.line)) =>
        {
            Some(Action::Remote(remote::Op::Remove))
        }
        // magit-branch-section-map remaps magit-file-rename to magit-branch-rename.
        KeyCode::Char('R')
            if !k.ctrl
                && ed
                    .magit
                    .as_ref()
                    .and_then(|v| v.refnames.get(&ed.cur.line))
                    .is_some_and(|r| r.starts_with("refs/heads/")) =>
        {
            Some(Action::Branch(branch::Op::Rename))
        }
        // magit-process-kill.
        KeyCode::Char('x')
            if !k.ctrl && ed.magit.as_ref().is_some_and(|v| v.kind == Kind::Process) =>
        {
            Some(Action::ProcessKill)
        }
        // magit-delete-thing on a branch or tag (magit-branch-section-map,
        // magit-tag-section-map).
        KeyCode::Char('x')
            if !k.ctrl
                && ed
                    .magit
                    .as_ref()
                    .is_some_and(|v| v.refnames.contains_key(&ed.cur.line)) =>
        {
            let tag = ed
                .magit
                .as_ref()
                .and_then(|v| v.refnames.get(&ed.cur.line))
                .is_some_and(|r| r.starts_with("refs/tags/"));
            Some(if tag {
                Action::Tag(tag::Op::Delete)
            } else {
                Action::Branch(branch::Op::Delete)
            })
        }
        KeyCode::Char(c @ ('x' | 'S' | 'U')) if !k.ctrl => Some(Action::ApplyOp(match c {
            'x' => apply::Kind::Discard,
            'S' => apply::Kind::StageModified,
            _ => apply::Kind::UnstageAll,
        })),
        // magit-reverse on staged changes in status.
        KeyCode::Char('-')
            if !k.ctrl
                && ed.magit.as_ref().is_some_and(|v| v.kind == Kind::Status)
                && on_changes(ed, &[Section::Staged]) =>
        {
            Some(Action::ApplyOp(apply::Kind::Reverse))
        }
        // Off changes, - is magit-revert-no-commit and a magit-cherry-apply
        // (the commit at point is the default).
        KeyCode::Char(c @ ('-' | 'a'))
            if !k.ctrl
                && !k.alt
                && !on_changes(ed, if c == '-' { &[Section::Staged] } else { &[] }) =>
        {
            Some(Action::Sequence(if c == '-' {
                sequence::Op::RevertNoCommit
            } else {
                sequence::Op::StrictApply
            }))
        }
        // magit-apply on status changes (a on untracked opens magit-am; on
        // unstaged/staged reports "Change is already in the working tree").
        KeyCode::Char('a')
            if !k.ctrl
                && !k.alt
                && ed.magit.as_ref().is_some_and(|v| {
                    v.kind == Kind::Status
                        && matches!(
                            v.action_at(ed.cur.line),
                            Some(RowAction::File(..) | RowAction::Hunk(..))
                        )
                }) =>
        {
            if ed.magit.as_ref().is_some_and(|v| {
                matches!(
                    v.action_at(ed.cur.line),
                    Some(RowAction::File(_, Section::Untracked))
                )
            }) {
                open_menu(ed, 'w');
                return true;
            }
            Some(Action::ApplyDiff(false))
        }
        // In diff, commit and stash buffers: a applies, - reverses the hunk.
        KeyCode::Char(c @ ('-' | 'a'))
            if !k.ctrl
                && !k.alt
                && ed.magit.as_ref().is_some_and(|v| {
                    matches!(
                        v.kind,
                        Kind::Diff(..) | Kind::Patch(_) | Kind::StashPatch(..)
                    )
                }) =>
        {
            Some(Action::ApplyDiff(c == '-'))
        }
        KeyCode::Char('q') if !k.ctrl => Some(Action::Return),
        // magit-mode-map's menu keys, as evil-collection leaves or moves them.
        KeyCode::Char(c) if !k.ctrl && !k.alt => match direct_key(c) {
            Some(Action::Menu(m)) => {
                open_menu(ed, m);
                return true;
            }
            other => other,
        },
        _ => None,
    };
    if let Some(a) = action {
        ed.pending_effect = Some(ExEffect::Magit(a));
        return true;
    }
    false
}
/// magit-mode-map's C-c keys: C-c C-c dispatch, C-c M-g file dispatch,
/// C-c TAB cycles the section, C-c C-d diffs what a commit would.
fn c_c_key(ed: &Editor, k: Key) -> Option<Action> {
    match (k.code, k.ctrl, k.alt) {
        (KeyCode::Char('c'), true, false) => Some(Action::Menu('?')),
        (KeyCode::Char('g'), false, true) => Some(Action::Menu('F')),
        (KeyCode::Tab, ..) | (KeyCode::Char('i'), true, false) => Some(Action::Toggle),
        (KeyCode::Char('d'), true, false) if diff_like(ed) => Some(Action::DiffWhileCommitting),
        _ => None,
    }
}
/// magit-mode-map under evil-collection's defaults: upstream's single keys,
/// with p push, O reset, ' submodule, " subtree, _ revert and X untrack where
/// evil keeps v V P x k K n N g G : for itself.
fn direct_key(c: char) -> Option<Action> {
    use Action::Menu;
    Some(match c {
        'A' => Menu('x'),
        'e' => Action::EdiffDwim,
        'E' => Menu('U'),
        'b' => Menu('b'),
        'B' => Menu('G'),
        'c' => Menu('C'),
        'C' => clone_entry(),
        'd' => Menu('d'),
        'D' => Menu('D'),
        'f' => Menu('f'),
        'F' => Menu('P'),
        // magit-dispatch (upstream's layout with evil-collection's keys);
        // Space m keeps the user's layout.
        'h' | '?' => Menu('?'),
        'i' => Menu('g'),
        'I' => Action::Init,
        'J' => Action::Status,
        'l' => Menu('l'),
        'L' => Menu('R'),
        'm' => Menu('M'),
        'M' => Menu('O'),
        'p' | 'P' => Menu('p'),
        'H' => Action::DescribeSection(true),
        'K' => Action::File(blob::FileOp::Untrack),
        'Q' => Action::Misc(misc::Op::GitCommand { topdir: false }),
        'r' => Menu('r'),
        'R' => Action::File(blob::FileOp::Rename),
        't' => Menu('t'),
        'T' => Menu('N'),
        'w' => Menu('w'),
        'W' => Menu('W'),
        'O' => Menu('X'),
        'X' => Action::File(blob::FileOp::Untrack),
        '\'' => Menu('o'),
        '"' => Menu('u'),
        '_' => Menu('v'),
        'Y' => Action::LogOp(log::Op::Cherry),
        'z' => Menu('z'),
        '%' => Menu('Y'),
        _ => return None,
    })
}
fn log_move_to_parent(ed: &mut Editor) {
    let Some(view) = ed.magit.as_ref() else {
        return;
    };
    let line = ed.cur.line;
    let Some(RowAction::Commit(id)) = view.action_at(line) else {
        return;
    };
    // ponytail: synchronous rev-parse; local and fast, move to the worker if not.
    let parent = view
        .repo
        .read(&["rev-parse", "--verify", "-q", &format!("{id}^1")])
        .map(|o| String::from_utf8_lossy(&o).trim().to_owned());
    let Ok(parent) = parent else {
        return ed.set_err(format!(
            "Parent {}^1 does not exist",
            &id[..id.len().min(8)]
        ));
    };
    let target = (line + 1..view.rows.len())
        .find(|&i| view.rows[i].action.as_ref() == Some(&RowAction::Commit(parent.clone())));
    match target {
        Some(i) => ed.set_cursor(i, 0),
        None => ed.set_err(format!(
            "Parent {} not found.  Try typing + first",
            &parent[..parent.len().min(8)]
        )),
    }
}
fn copy_value(ed: &mut Editor, value: Option<String>) {
    match value {
        Some(v) => {
            ed.set_msg(format!("Copied {}", label(std::path::Path::new(&v))));
            crate::vim::ops::set_reg(
                ed,
                crate::editor::Register {
                    text: v,
                    linewise: false,
                    block: false,
                },
            );
        }
        None => ed.set_err("Nothing to copy here"),
    }
}
/// magit-copy-section-value: the commit, file, stash or module at point.
fn section_value(ed: &Editor) -> Option<String> {
    let view = ed.magit.as_ref()?;
    match view.action_at(ed.cur.line)? {
        RowAction::Commit(id) => Some(id),
        RowAction::File(p, _) | RowAction::Hunk(p, ..) => Some(p.to_string_lossy().into_owned()),
        RowAction::Stash(s) => Some(s.selector),
        RowAction::Module(m) => Some(m),
        RowAction::Repo(p) => Some(p.to_string_lossy().into_owned()),
        RowAction::BisectItem(idx) => view
            .snapshot
            .extra
            .bisect_log
            .get(idx)
            .map(|(cmd, _)| cmd.clone()),
        RowAction::Section(_) => None,
    }
}
/// magit-copy-buffer-revision: the revision the buffer shows.
/// magit-revision-use-hash-sections: whether WORD may be a commit hash
/// (quicker by default; quick, quickest, slow; false never).
pub fn looks_like_hash(word: &str) -> bool {
    let hex = !word.is_empty() && word.bytes().all(|b| b.is_ascii_hexdigit());
    let digit = word.bytes().any(|b| b.is_ascii_digit());
    let letter = word.bytes().any(|b| b.is_ascii_alphabetic());
    match options::value("magit-revision-use-hash-sections") {
        Some(toml::Value::Boolean(false)) => false,
        Some(toml::Value::String(s)) if s == "slow" => hex && word.len() >= 4,
        Some(toml::Value::String(s)) if s == "quick" => hex && word.len() >= 7,
        Some(toml::Value::String(s)) if s == "quickest" => {
            hex && word.len() >= 7 && digit && letter
        }
        _ => hex && word.len() >= 7 && digit,
    }
}
/// magit-diff-type is `committed': revision and stash buffers, and diffs of
/// a range other than HEAD against the worktree or index.
/// magit-diff-section-map applies: a diff, commit or stash buffer, or a
/// file or hunk in status.
/// Point on changes magit-stage and friends act on: a file, hunk, a line of
/// a diff, or one of SECTIONS.
fn on_changes(ed: &Editor, sections: &[Section]) -> bool {
    in_file_diff(ed)
        || ed
            .magit
            .as_ref()
            .is_some_and(|v| match v.action_at(ed.cur.line) {
                Some(RowAction::File(
                    _,
                    Section::Untracked | Section::Unstaged | Section::Staged | Section::Conflicts,
                ))
                | Some(RowAction::Hunk(..)) => true,
                Some(RowAction::Section(s)) => sections.contains(&s),
                _ => false,
            })
}
/// Point on a file or hunk section: a status file row, or a line below a
/// "diff" header in a diff, commit or stash buffer.
fn in_file_diff(ed: &Editor) -> bool {
    ed.magit.as_ref().is_some_and(|v| {
        matches!(
            v.action_at(ed.cur.line),
            Some(RowAction::File(..) | RowAction::Hunk(..))
        ) && v.kind != Kind::Status
            || v.in_diff(ed.cur.line)
    })
}
fn diff_like(ed: &Editor) -> bool {
    ed.magit.as_ref().is_some_and(|v| {
        matches!(
            v.kind,
            Kind::Diff(..) | Kind::Patch(_) | Kind::StashPatch(..)
        ) || matches!(
            v.action_at(ed.cur.line),
            Some(RowAction::File(..) | RowAction::Hunk(..))
        )
    })
}
pub fn committed_diff(kind: &Kind) -> bool {
    match kind {
        Kind::Patch(_) | Kind::StashPatch(..) | Kind::Diff(diff::Target::Commit(_), _) => true,
        Kind::Diff(diff::Target::Range(r), _) => {
            r.contains('.') || !matches!(r.as_str(), "HEAD" | "@")
        }
        _ => false,
    }
}
pub fn buffer_revision(ed: &Editor) -> Option<String> {
    let view = ed.magit.as_ref()?;
    // ponytail: synchronous rev-parse; local and fast.
    let resolve = |r: &str| {
        view.repo
            .read(&["rev-parse", "--verify", "-q", "--end-of-options", r])
            .ok()
            .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
    };
    match &view.kind {
        Kind::Patch(id) | Kind::Diff(diff::Target::Commit(id), _) => Some(id.clone()),
        Kind::StashPatch(s, _) => Some(s.id.clone()),
        Kind::Log(revs, _) => revs
            .iter()
            .find(|r| !r.starts_with('-'))
            .and_then(|r| resolve(r)),
        Kind::FileLog(..) => view
            .file_log_rev
            .as_deref()
            .and_then(resolve)
            .or_else(|| resolve("HEAD")),
        Kind::Diff(diff::Target::Range(r), _) => {
            let right = r
                .rsplit("..")
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("HEAD");
            resolve(right.trim_start_matches('.'))
        }
        _ => resolve("HEAD"),
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Move {
    Next,
    Prev,
    NextSibling,
    PrevSibling,
    Up,
}
/// A section's depth: headings, then files/commits/stashes/modules, then hunks.
fn level(a: &RowAction) -> u8 {
    match a {
        RowAction::Section(_) => 1,
        RowAction::Hunk(..) => 3,
        _ => 2,
    }
}
/// magit-section-forward/backward/-sibling/up over the rows' sections: a
/// section starts where a row's action differs from the row above.
fn section_move(ed: &mut Editor, mv: Move) {
    let Some(view) = ed.magit.as_ref() else {
        return;
    };
    let rows = &view.rows;
    if rows.is_empty() {
        return;
    }
    // A hunk's rows differ only in their source line: one section per hunk.
    let unit = |a: &Option<RowAction>| match a {
        Some(RowAction::Hunk(p, staged, i, _)) => Some(RowAction::Hunk(p.clone(), *staged, *i, 0)),
        other => other.clone(),
    };
    let start = |i: usize| {
        rows[i].action.is_some() && (i == 0 || unit(&rows[i - 1].action) != unit(&rows[i].action))
    };
    let cur = ed.cur.line.min(rows.len().saturating_sub(1));
    // The section the cursor is in: the nearest start at or above it.
    let here = (0..=cur).rev().find(|&i| start(i));
    let lvl = here.and_then(|i| rows[i].action.as_ref()).map_or(1, level);
    let target = match mv {
        Move::Next => (cur + 1..rows.len()).find(|&i| start(i)),
        // magit-section-backward: this section's start, else the previous one.
        Move::Prev => match here {
            Some(h) if h < cur => Some(h),
            _ => (0..cur).rev().find(|&i| start(i)),
        },
        Move::NextSibling => (cur + 1..rows.len())
            .filter(|&i| start(i))
            .take_while(|&i| rows[i].action.as_ref().map_or(0, level) >= lvl)
            .find(|&i| rows[i].action.as_ref().map(level) == Some(lvl)),
        Move::PrevSibling => (0..here.unwrap_or(cur))
            .rev()
            .filter(|&i| start(i))
            .take_while(|&i| rows[i].action.as_ref().map_or(0, level) >= lvl)
            .find(|&i| rows[i].action.as_ref().map(level) == Some(lvl)),
        Move::Up => (0..here.unwrap_or(cur))
            .rev()
            .find(|&i| start(i) && rows[i].action.as_ref().map_or(0, level) < lvl),
    };
    // magit-log-auto-more: moving past the last commit doubles the limit when truncated.
    if target.is_none()
        && mv == Move::Next
        && options::flag("magit-log-auto-more", false)
        && let Some(view) = ed.magit.as_mut()
        && view
            .rows
            .last()
            .is_some_and(|r| r.text == "Type + to show more history")
    {
        let doubled = match &mut view.kind {
            Kind::Log(_, args) => {
                if let Some(n) = log::limit(args) {
                    *args = log::with_limit(args, Some(n.saturating_mul(2)));
                    true
                } else {
                    false
                }
            }
            Kind::FileLog(..) => {
                if let Some(cur_args) = view.file_log_args.as_mut()
                    && let Some(n) = log::limit(cur_args)
                {
                    *cur_args = log::with_limit(cur_args, Some(n.saturating_mul(2)));
                    true
                } else {
                    false
                }
            }
            Kind::Reflog(_) => {
                if let Some(Some(n)) = view.reflog_limit {
                    view.reflog_limit = Some(Some(n.saturating_mul(2)));
                    true
                } else {
                    false
                }
            }
            Kind::Stashes => {
                if let Some(n) = view.stashes_limit {
                    view.stashes_limit = Some(n.saturating_mul(2));
                    true
                } else {
                    false
                }
            }
            _ => false,
        };
        if doubled {
            ed.pending_effect = Some(ExEffect::Magit(Action::Refresh));
            return;
        }
    }
    match target {
        Some(i) => ed.set_cursor(i, 0),
        None => ed.set_msg("No more sections"),
    }
}
#[cfg(test)]
mod tests;

fn menu_help(menu: char) -> Option<&'static str> {
    Some(match menu {
        'O' => {
            "Remote: a add  r rename  x remove  p prune branches  P prune refspecs  C configure  du default branch  z unshallow; -f fetch after add"
        }
        'X' => "Reset: b branch  f file  m mixed  s soft  h hard  k keep  i index  w worktree",
        'z' => {
            "Stash: z both  i index  w worktree  x keep index; Snapshot: Z both  I index  W worktree"
        }
        'F' => {
            "File: d diff  l log  b blame  r removal  f reverse  p/n prev/next blob  v goto blob  V goto file  g status"
        }
        'B' => {
            "Blame: b addition  m echo  q quit  c cycle style; in blame n/p chunks  N/P same commit  RET commit"
        }
        'b' => {
            "Branch: b checkout  l local  c new  s spin-off  n create  S spin-out  m rename  X reset  x delete"
        }
        'd' => {
            "Diff: d dwim  r range  p paths  u unstaged  s staged  w worktree  c commit  t stash"
        }
        'p' => {
            "Push: p pushRemote  u upstream  e elsewhere  o other  r refspecs  m matching  T tag  t tags"
        }
        'f' => {
            "Fetch: p pushRemote  u current remote  e elsewhere  a all  o branch  r refspec  m submodules"
        }
        'P' => "Pull: p pushRemote  u upstream  e elsewhere; -r cycles --rebase choices",
        'l' => {
            "Log: l current  o other  h HEAD  u related  L/b/a/R branches, all, reflog objects  B/T matching  m merged; = limit, + more in a log"
        }
        'u' => "Subtree: i import  e export",
        'g' => {
            "Ignore: t toplevel  s subdirectory  p private  g global; w/W skip worktree  u/U assume unchanged"
        }
        '>' => "Sparse checkout: e enable  d disable  r reapply  s set  a add; -i sparse index",
        'y' => {
            "Refs: y HEAD  c current  o other  r commit counts; -c contains  -M/-m merged  -N/-n not merged  -s sort"
        }
        'k' => "Clone: C regular  s shallow  d since  e excluding  > sparse  b bare  m mirror",
        'J' => "Bundle: c create  v verify  l list-heads",
        'j' => "Bundle create: c regular  t tracked  u update tracked",
        'W' => {
            "Patch: c create  w apply patches (am)  a apply plain patch  s save diff  r request pull"
        }
        'K' => "Create patches: c create; =x for upstream's C-m x arguments",
        'a' => "Apply patch: a apply; -i index  -c cached  -3 3way",
        'w' => "Am: m maildir  w patches  a plain patch; applying: w continue  s skip  a abort",
        'I' => {
            "Subtree import: a add  c add commit  m merge  f pull; -P prefix  -m message  -s squash"
        }
        'E' => {
            "Subtree export: p push  s split; -P prefix  -a annotate  -b branch  -o onto  -i ignore joins  -j rejoin"
        }
        'o' => {
            "Submodule: a add  r register  p populate  u update  s sync  d unpopulate  k remove  l list  f fetch"
        }
        'S' => {
            "Shortlog: s since  r range; -n numbered  -s summary  -e email  -g group  -f format  -w wrap"
        }
        't' => {
            "Tag: t tag  r release  x delete  p prune  l list; -f force -e edit -a annotate -s sign -u sign as"
        }
        'N' => {
            "Notes: c/d local core.notesRef/displayRef  C/D global; T edit  r remove  m merge  p prune; merging: c commit  a abort; -n dry-run -r ref -s strategy"
        }
        'C' => "Commit: a amend  e extend  w reword  f fixup",
        'M' => {
            "Merge: m merge  e edit msg  n no commit  a absorb  p preview  s squash  d dissolve; merging: m commit  a abort"
        }
        'r' => {
            "Rebase onto: p pushRemote  u upstream  e elsewhere; i interactive  s subset  m modify  w reword  k remove  f autosquash; rebasing: r continue  s skip  e edit  a abort"
        }
        'x' => {
            "Cherry-pick: A pick  a apply  h harvest  m squash  d donate  n spinout  s spinoff; picking: A continue  s skip  a abort"
        }
        'v' => "Revert: _ revert commits  v revert changes; reverting: _ continue  s skip  a abort",
        _ => return None,
    })
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CommitMode {
    #[default]
    New,
    Amend(String),
    Reword(String),
}
impl CommitMode {
    pub fn target(&self) -> Option<&str> {
        match self {
            Self::New => None,
            Self::Amend(id) | Self::Reword(id) => Some(id),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prompt {
    Workflow(Repo, workflows::Operation, Vec<String>),
    /// magit-init: base directory for a relative answer.
    InitDir(PathBuf),
    /// Confirm initializing inside (or re-initializing) a repository.
    InitConfirm(PathBuf, String),
    /// A chain of prompts: repo, question, arguments, prompts, answers so far.
    Ask(Repo, Question, Vec<String>, Vec<String>, Vec<String>),
    /// A todo line to add or edit in-place: verb, prompt, in_place.
    RebaseLine(&'static str, &'static str, bool),
    /// A trailer by someone: its key.
    Trailer(&'static str),
    /// A transient-option value for (menu, argument prefix); returns to the menu.
    OptionValue(char, &'static str),
    /// git-commit-check-style-conventions: the remaining "Commit anyway?"
    /// questions.
    CommitStyle(Vec<String>),
    /// git-commit-search-message-backward (true) / -forward (false).
    CommitSearch(bool),
    /// git-rebase-cancel-confirm: abandon an edited todo list?
    TodoCancel,
    /// transient-set-level: prefix level (None) or a specific suffix key (Some).
    MenuLevel(char, Option<String>),
    /// magit-save-repository-buffers t: save this buffer (path), then the
    /// rest, then run the action.
    SaveBuffer(PathBuf, Vec<PathBuf>, Box<Action>),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    Branch(branch::Op),
    Tag(tag::Op, Vec<String>),
    Merge(merge::Op),
    Reset(reset::Op),
    Remote(remote::Op),
    Sequence(sequence::Op),
    Rebase(rebase::Op),
    Commit(commit::Op),
    Stash(stash::Op),
    Worktree(worktree::Op),
    Reflog,
    Notes(notes::Op, Vec<String>, u8),
    Bisect(bisect::Op),
    Log(log::Op),
    Submodule(submodule::Op),
    Subtree(subtree::Op),
    Patch(patch::Op),
    Bundle(bundle::Op),
    Clone(clone::Op),
    Refs(refs::Op),
    Ignore(ignore::Op),
    Configure(configure::Op),
    Apply(apply::Op),
    Misc(misc::Op),
    Wip(wip::Op),
    Ediff(ediff::Op),
    /// Prompt for a tracked file to pass to `magit-ediff-stage`.
    EdiffStageFile,
    /// Prompt `[o]urs/[t]heirs/[m]erge` for `magit-checkout-stage`.
    CheckoutStage(PathBuf),
    CheckoutStageFile,
    /// magit-reverse in a diff buffer: confirm, with the line at point.
    /// Reverse the hunk at this line: in the worktree, or (true) the index.
    ReverseDiff(usize, bool),
    /// Reverse a Visual region `lo..=hi` in a diff/patch/stash buffer (in worktree or index).
    ReverseRegion(usize, usize, bool),
    /// Discard a hunk/file (None) or Visual region (Some(hi)) in a diff unstaged/staged buffer.
    DiscardDiff(usize, Option<usize>),
    /// Keep side of a UU conflict hunk when discarding a conflict hunk (`[o]urs/[b]ase/[t]heirs`).
    SmergeSide(PathBuf, usize),
    /// Network prompt: op, menu arguments, prefix count.
    Net(network::Op, Vec<String>, u8),
    /// Second step of `PushOther`: source ref, menu arguments.
    NetPushOther(String, Vec<String>),
    /// `magit-confirm 'set-and-push`: op, answers, menu arguments.
    NetConfirm(network::Op, Vec<String>, Vec<String>),
    Diff(diff::Op),
    FindFile,
    File(blob::FileOp),
}
/// Whether the prompt being answered reads a new branch name (where
/// magit-whitespace-disallowed turns a space into a dash).
pub fn reads_branch_name(p: &Prompt) -> bool {
    use branch::Op as B;
    let Prompt::Ask(_, question, _, prompts, answers) = p else {
        return false;
    };
    let i = answers.len();
    match question {
        Question::Branch(
            B::Create
            | B::CreateCheckout
            | B::Spinoff
            | B::Spinout
            | B::SpinoffFrom(_)
            | B::SpinoutFrom(_),
        ) => i == 0,
        Question::Branch(B::Rename | B::StartFirst(_)) => i == 1,
        Question::Branch(B::RenameTo { .. } | B::StartFirstName(..)) => i == 0,
        Question::Sequence(sequence::Op::NewBranch(..)) => i == 0,
        Question::Sequence(sequence::Op::NewBranchStartFirst(..)) => i == 1,
        Question::Stash(stash::Op::Branch | stash::Op::BranchHere) => i == 1,
        Question::Configure(configure::Op::Orphan | configure::Op::OrphanName(_)) => i == 0,
        _ => prompts.get(i).is_some_and(|p| p.contains("branch named")),
    }
}
/// The magit-confirm action a yes-or-no question stands for.
fn confirm_action(p: &Prompt) -> Option<&'static str> {
    Some(match p {
        Prompt::TodoCancel => "abort-rebase",
        Prompt::Ask(_, q, _, prompts, answers) => {
            let text = prompts.get(answers.len())?;
            if !(text.contains("(y or n)") || text.contains("(yes or no)")) {
                return None;
            }
            match q {
                Question::Apply(op) => match op.kind {
                    apply::Kind::Discard if text.starts_with("Delete ") => "delete",
                    // A staged section can include added files which discard deletes.
                    // Keep its confirmation until per-file actions are available.
                    apply::Kind::Discard
                        if matches!(op.thing, Some(apply::Thing::Section(Section::Staged, _))) =>
                    {
                        return None;
                    }
                    apply::Kind::Discard => "discard",
                    apply::Kind::Reverse => "reverse",
                    apply::Kind::UnstageAll => "unstage-all-changes",
                    apply::Kind::StageModified => "stage-all-changes",
                },
                Question::ReverseDiff(..) | Question::ReverseRegion(..) => "reverse",
                Question::DiscardDiff(..) => "discard",
                Question::Branch(
                    branch::Op::DeleteUnmerged(_)
                    | branch::Op::DeleteCurrentUnmerged(..)
                    | branch::Op::DeleteRemoteUnmerged(_),
                ) => "delete-unmerged-branch",
                Question::Branch(
                    branch::Op::DeleteRemote(_) | branch::Op::DeleteRemoteForce(_),
                ) => "delete-branch-on-remote",
                Question::Branch(branch::Op::DeleteManyConfirm(_, _, kind)) => match kind {
                    branch::DeleteManyKind::LocalUnmerged
                    | branch::DeleteManyKind::RemoteUnmerged => "delete-unmerged-branch",
                    branch::DeleteManyKind::Remote => "delete-branch-on-remote",
                    branch::DeleteManyKind::Local => return None,
                },
                Question::Branch(branch::Op::DeletePrRemote(..)) => "delete-pr-remote",
                Question::Branch(branch::Op::EditPublished(_)) => "edit-published",
                Question::Merge(merge::Op::Abort) => "abort-merge",
                Question::Merge(merge::Op::Dirty(..)) => "merge-dirty",
                Question::Rebase(rebase::Op::Abort) => "abort-rebase",
                Question::Rebase(rebase::Op::Published(..)) => "rebase-published",
                Question::Commit(commit::Op::Published(inner, ..)) => {
                    if matches!(
                        **inner,
                        commit::Op::InstantFixup | commit::Op::InstantSquash
                    ) {
                        "amend-published"
                    } else {
                        "rebase-published"
                    }
                }
                Question::Commit(
                    commit::Op::ExtendPublished
                    | commit::Op::AmendPublished
                    | commit::Op::RewordPublished,
                ) => "amend-published",
                Question::Commit(
                    commit::Op::AbsorbModulesPublished(_)
                    | commit::Op::AbsorbPublished(_)
                    | commit::Op::AutofixupPublished(_),
                ) => "rebase-published",
                Question::Sequence(sequence::Op::Abort) => {
                    if text.contains("revert") {
                        "abort-revert"
                    } else {
                        "abort-cherry-pick"
                    }
                }
                Question::Bisect(bisect::Op::Reset) => "reset-bisect",
                Question::Submodule(submodule::Op::RemoveDirty(..)) => "remove-dirty-modules",
                Question::Submodule(submodule::Op::TrashGitdirs(_)) => "trash-module-gitdirs",
                Question::Submodule(_) => "remove-modules",
                Question::Wip(wip::Op::PurgeConfirmed(_)) => "purge-dangling-wiprefs",
                Question::Remote(remote::Op::PruneStale(..)) => "prune-stale-refspecs",
                Question::NetConfirm(..) => "set-and-push",
                Question::File(blob::FileOp::DeleteDir | blob::FileOp::Delete) => "delete",
                Question::File(blob::FileOp::Rename) => "rename",
                Question::File(blob::FileOp::Untrack) => "untrack",
                Question::Stash(
                    stash::Op::Clear | stash::Op::ClearRef(_) | stash::Op::DropMany(_),
                ) => "drop-stashes",
                _ => return None,
            }
        }
        _ => return None,
    })
}
/// Default commit revision for `-C` (`--reuse-message=`) and `-c` (`--reedit-message=`):
/// commit at point, current patch/diff commit, else `ORIG_HEAD` if present.
fn commit_default_rev(ed: &Editor) -> Option<String> {
    if let Some(v) = ed.magit.as_ref() {
        if let Some(RowAction::Commit(id)) = v.action_at(ed.cur.line) {
            return Some(id);
        }
        if let Kind::Patch(id) | Kind::Diff(diff::Target::Commit(id), _) = &v.kind {
            return Some(id.clone());
        }
        if v.repo
            .read(&["rev-parse", "--verify", "-q", "ORIG_HEAD"])
            .is_ok()
        {
            return Some("ORIG_HEAD".into());
        }
    } else if let Some(repo) = ed.commit_repo.as_ref()
        && repo
            .read(&["rev-parse", "--verify", "-q", "ORIG_HEAD"])
            .is_ok()
    {
        return Some("ORIG_HEAD".into());
    }
    None
}

fn editor_repo(ed: &Editor) -> Option<Repo> {
    if let Some(v) = ed.magit.as_ref() {
        return Some(v.repo.clone());
    }
    if let Some(b) = ed.blob.as_ref() {
        return Some(b.repo.clone());
    }
    if let Some(r) = ed.commit_repo.as_ref() {
        return Some(r.clone());
    }
    if let Some(p) = ed.rebase_todo.as_ref() {
        return Some(p.repo.clone());
    }
    let from = ed
        .dired
        .as_ref()
        .map(|d| d.dir.as_path())
        .or(ed.path.as_deref())
        .unwrap_or(std::path::Path::new("."));
    Repo::discover(from).ok()
}

pub fn prompt(ed: &mut Editor, question: Prompt) {
    // magit-no-confirm: answer yes without asking.
    if let Some(action) = confirm_action(&question)
        && !options::confirm(action)
    {
        ed.magit_prompt = Some(question);
        return answer(ed, "yes");
    }
    // magit-slow-confirm: these need a typed "yes" (AbsorbMain and dirty branch reset always require "yes").
    let slow = confirm_action(&question).is_some_and(options::slow_confirm)
        || matches!(
            question,
            Prompt::Ask(
                _,
                Question::Merge(merge::Op::AbsorbMain(_))
                    | Question::Branch(
                        branch::Op::ResetConfirmed(..) | branch::Op::ResetConfirmedUpstream(..)
                    )
                    | Question::Configure(configure::Op::UnshallowRefspec(_)),
                ..
            )
        );
    let text = match &question {
        Prompt::Workflow(_, operation, _) => operation.prompt().unwrap_or("").to_owned(),
        Prompt::Ask(_, _, _, prompts, answers) => prompts[answers.len()].clone(),
        Prompt::InitDir(_) => "Create repository in: ".into(),
        Prompt::RebaseLine(_, prompt, _) => (*prompt).into(),
        Prompt::Trailer(key) => {
            let me = ed
                .commit_repo
                .as_ref()
                .map(message::ident)
                .unwrap_or_default();
            if me.is_empty() {
                format!("{key}: ")
            } else {
                format!("{key} (default {me}): ")
            }
        }
        // The reader's choices: magit-push-options, the default signing key.
        Prompt::MenuLevel(menu, None) => format!(
            "Set level (1-7 for menu [now {}], or suffix key): ",
            menu_level(ed, *menu)
        ),
        Prompt::MenuLevel(menu, Some(key)) => {
            let desc = menu_entries(*menu)
                .into_iter()
                .find(|e| e.0 == key)
                .map_or("", |e| e.2);
            format!(
                "Set level for {key} ({desc}, 0-7, now {}): ",
                suffix_level(ed, *menu, key)
            )
        }
        Prompt::OptionValue(_, "--push-option=") => format!(
            "--push-option= ({}) ",
            options::strings("magit-push-options", &["skip-ci", "ci.skip"]).join(", ")
        ),
        Prompt::OptionValue(_, prefix @ ("--gpg-sign=" | "--local-user=")) => {
            match options::string("magit-openpgp-default-signing-key", None) {
                Some(k) => format!("{prefix} (default {k}) "),
                None => (*prefix).into(),
            }
        }
        Prompt::OptionValue('N', "--ref=") => {
            let repo = editor_repo(ed);
            let default_ref = repo
                .as_ref()
                .and_then(|r| r.config("core.notesRef"))
                .map(|n| n.strip_prefix("refs/notes/").unwrap_or(&n).to_owned())
                .unwrap_or_else(|| "commits".into());
            let avail = repo
                .as_ref()
                .map(|r| r.list_notes_refs())
                .unwrap_or_default();
            if avail.is_empty() {
                format!("--ref= (default {default_ref}) ")
            } else {
                format!("--ref= (default {default_ref}; {}) ", avail.join(", "))
            }
        }
        Prompt::OptionValue(_, prefix @ ("--reuse-message=" | "--reedit-message=")) => {
            match commit_default_rev(ed) {
                Some(rev) => format!("{prefix} (default {rev}) "),
                None => (*prefix).into(),
            }
        }
        Prompt::OptionValue(_, "--strategy-option=") => {
            "--strategy-option= (ours, theirs, patience) ".into()
        }
        Prompt::OptionValue(_, prefix) => (*prefix).into(),
        Prompt::CommitStyle(qs) => qs.first().cloned().unwrap_or_default(),
        Prompt::CommitSearch(_) => match ed.commit_search_last.as_deref() {
            Some(last) if !last.is_empty() => format!("Comment substring (default {last}): "),
            _ => "Comment substring: ".into(),
        },
        Prompt::TodoCancel => "Abort this rebase? (y or n) ".into(),
        Prompt::SaveBuffer(p, ..) => format!("Save file {}? (y or n) ", p.display()),
        Prompt::InitConfirm(_, question) => question.clone(),
    };
    let text = if slow {
        text.replace("(y or n)", "(yes or no)")
    } else {
        text.replace("(yes or no)", "(y or n)")
    };
    ed.magit_prompt = Some(question);
    ed.open_cmdline('=', "");
    if let Mode::Command(cl) = &mut ed.mode {
        cl.prompt = text;
    }
}
pub fn answer(ed: &mut Editor, text: &str) {
    // magit-slow-confirm: only a typed "yes" confirms (AbsorbMain and dirty branch reset always require "yes").
    let slow = ed.magit_prompt.as_ref().is_some_and(|p| {
        confirm_action(p).is_some_and(options::slow_confirm)
            || matches!(
                p,
                Prompt::Ask(
                    _,
                    Question::Merge(merge::Op::AbsorbMain(_))
                        | Question::Branch(
                            branch::Op::ResetConfirmed(..) | branch::Op::ResetConfirmedUpstream(..)
                        )
                        | Question::Configure(configure::Op::UnshallowRefspec(_)),
                    ..
                )
            )
    });
    let text = if slow && text.trim() != "yes" {
        "no"
    } else {
        text
    };
    match ed.magit_prompt.take() {
        Some(Prompt::Workflow(repo, operation, args)) => {
            ed.pending_effect = Some(ExEffect::Magit(Action::Submit(
                repo,
                operation,
                text.into(),
                args,
            )))
        }
        Some(Prompt::InitDir(base)) => {
            let text = text.trim();
            let dir = match text.strip_prefix("~/").or((text == "~").then_some("")) {
                Some(rest) => std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_default()
                    .join(rest),
                None => base.join(text),
            };
            ed.pending_effect = Some(ExEffect::Magit(Action::InitDir(dir, false)));
        }
        Some(Prompt::InitConfirm(dir, _)) if matches!(text.trim(), "y" | "yes") => {
            ed.pending_effect = Some(ExEffect::Magit(Action::InitDir(dir, true)))
        }
        Some(Prompt::InitConfirm(..)) => ed.set_msg("Abort"),
        Some(Prompt::SaveBuffer(path, rest, action)) => {
            let save = matches!(text.trim(), "y" | "yes");
            ed.pending_effect = Some(ExEffect::Magit(Action::SaveAnswered(
                path, save, rest, action,
            )));
        }
        Some(Prompt::TodoCancel) => {
            if matches!(text.trim(), "y" | "yes") {
                ed.pending_effect = Some(ExEffect::Magit(Action::RebaseCancelConfirmed));
            } else {
                ed.set_msg("Rebase continues");
            }
        }
        Some(Prompt::CommitStyle(mut qs)) => {
            if !matches!(text.trim(), "y" | "yes") {
                return ed.set_msg("Commit canceled");
            }
            qs.remove(0);
            if qs.is_empty() {
                ed.pending_effect = Some(ExEffect::Magit(Action::CommitAnyway));
            } else {
                prompt(ed, Prompt::CommitStyle(qs));
            }
        }
        Some(Prompt::CommitSearch(older)) => message::search_message(ed, older, text),
        Some(Prompt::RebaseLine(verb, _, in_place)) => {
            rebase::insert_line(ed, verb, text, in_place)
        }
        Some(Prompt::Trailer(key)) => message::insert_trailer_ident(ed, key, text),
        Some(Prompt::MenuLevel(menu, None)) => {
            let trimmed = text.trim();
            if let Ok(n @ 1..=7) = trimmed.parse::<u8>() {
                ed.magit_levels.insert(menu, n);
                if let Err(e) = save_level(menu, None, n) {
                    ed.set_err(e);
                }
                ed.magit_menu = Some(menu);
                crate::pick::magit_menu(ed, menu);
            } else if let Some((k, lvl)) = trimmed.split_once(' ')
                && menu_entries(menu).iter().any(|e| e.0 == k)
                && let Ok(n @ 0..=7) = lvl.trim().parse::<u8>()
            {
                ed.magit_suffix_levels.insert((menu, k.to_owned()), n);
                if let Err(e) = save_level(menu, Some(k), n) {
                    ed.set_err(e);
                }
                ed.magit_menu = Some(menu);
                crate::pick::magit_menu(ed, menu);
            } else if menu_entries(menu).iter().any(|e| e.0 == trimmed) {
                prompt(ed, Prompt::MenuLevel(menu, Some(trimmed.to_owned())));
            } else {
                ed.set_err("Enter 1-7 for the menu, or a suffix key");
            }
        }
        Some(Prompt::MenuLevel(menu, Some(key))) => match text.trim().parse::<u8>() {
            Ok(n @ 0..=7) => {
                ed.magit_suffix_levels.insert((menu, key.clone()), n);
                if let Err(e) = save_level(menu, Some(&key), n) {
                    ed.set_err(e);
                }
                ed.magit_menu = Some(menu);
                crate::pick::magit_menu(ed, menu);
            }
            _ => ed.set_err("Suffix level must be between 0 and 7"),
        },
        Some(Prompt::OptionValue(menu, prefix)) => {
            // magit-openpgp-default-signing-key and commit-at-point/ORIG_HEAD defaults.
            let default_val = match prefix {
                "--gpg-sign=" | "--local-user=" => {
                    options::string("magit-openpgp-default-signing-key", None)
                }
                "--reuse-message=" | "--reedit-message=" => commit_default_rev(ed),
                "--ref=" if menu == 'N' => Some(
                    editor_repo(ed)
                        .as_ref()
                        .and_then(|r| r.config("core.notesRef"))
                        .unwrap_or_else(|| "refs/notes/commits".into()),
                ),
                _ => None,
            };
            let text = match (text.is_empty(), &default_val) {
                (true, Some(k)) => k.as_str(),
                _ => text,
            };
            let trimmed = text.trim();
            // transient-read-number-N0 for -U, --context=, --strict=; N+ for --mainline= and -p.
            if matches!(prefix, "-U" | "--context=" | "--strict=")
                && !trimmed.is_empty()
                && trimmed.parse::<usize>().is_err()
            {
                ed.set_err("Value must be a non-negative integer");
                ed.magit_menu = Some(menu);
                crate::pick::magit_menu(ed, menu);
                return;
            }
            if matches!(
                prefix,
                "--mainline=" | "-p" | "--graph-lane-limit=" | "--jobs="
            ) && !trimmed.is_empty()
                && !trimmed.parse::<usize>().is_ok_and(|n| n >= 1)
            {
                ed.set_err("Value must be a positive integer");
                ed.magit_menu = Some(menu);
                crate::pick::magit_menu(ed, menu);
                return;
            }
            if matches!(prefix, "-M" | "-C") {
                let valid = trimmed.is_empty() || {
                    let digits = trimmed.strip_suffix('%').unwrap_or(trimmed);
                    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
                };
                if !valid {
                    ed.set_err("Please enter a percentage ending in %, or a fraction");
                    ed.magit_menu = Some(menu);
                    crate::pick::magit_menu(ed, menu);
                    return;
                }
                ed.magit_values
                    .insert((arg_menu(menu), prefix), trimmed.to_owned());
            } else if matches!(prefix, "--gpg-sign=" | "-p" | "-w") {
                // :allow-empty t: empty input enables `--gpg-sign=`, bare `-p`, or bare `-w`.
                ed.magit_values
                    .insert((arg_menu(menu), prefix), trimmed.to_owned());
            } else if !text.is_empty() {
                if arg_menu(menu) == 'y' && matches!(prefix, "--merged=" | "--no-merged=") {
                    ed.magit_options
                        .remove(&MenuOption::Switch('y', "--merged"));
                    ed.magit_options
                        .remove(&MenuOption::Switch('y', "--no-merged"));
                    let other = if prefix == "--merged=" {
                        "--no-merged="
                    } else {
                        "--merged="
                    };
                    ed.magit_values.remove(&('y', other));
                }
                let stored = if prefix == "--graph-lane-limit=" {
                    trimmed.to_owned()
                } else if prefix == "--local-user=" {
                    if trimmed.chars().any(char::is_control) {
                        ed.set_err(format!("invalid signing key {trimmed:?}"));
                        ed.magit_menu = Some(menu);
                        crate::pick::magit_menu(ed, menu);
                        return;
                    }
                    trimmed.to_owned()
                } else if prefix == "--ref=" && menu == 'N' {
                    match notes::normalize_notes_ref(trimmed) {
                        Ok(full) => full,
                        Err(e) => {
                            ed.set_err(e);
                            ed.magit_menu = Some(menu);
                            crate::pick::magit_menu(ed, menu);
                            return;
                        }
                    }
                } else if prefix == "--push-option=" {
                    let cleaned: Vec<&str> = text
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .collect();
                    if cleaned.is_empty() {
                        String::new()
                    } else {
                        cleaned.join(",")
                    }
                } else {
                    text.to_owned()
                };
                if !stored.is_empty() {
                    ed.magit_values.insert((arg_menu(menu), prefix), stored);
                }
            }
            if ed.commit_repo.is_some() && arg_menu(menu) == 'C' {
                ed.commit_args = commit_arguments(ed);
            }
            // Return to the open transient, not a fresh one seeded from the buffer.
            ed.magit_menu = Some(menu);
            crate::pick::magit_menu(ed, menu);
        }
        Some(Prompt::Ask(repo, question, args, prompts, mut answers)) => {
            answers.push(text.trim().to_owned());
            if answers.len() < prompts.len() {
                prompt(ed, Prompt::Ask(repo, question, args, prompts, answers));
            } else {
                ed.pending_effect = Some(ExEffect::Magit(Action::Answered(
                    repo, question, answers, args,
                )));
            }
        }
        None => (),
    }
}

/// Session-set (`C-x s`), else saved (`C-x C-s`), else default arguments for `menu`.
pub fn saved_or_default_arguments(ed: &Editor, menu: char) -> Vec<String> {
    let am = arg_menu(menu);
    ed.magit_set
        .get(&am)
        .cloned()
        .or_else(|| saved_values(am))
        .unwrap_or_else(|| default_arguments(am))
}

pub(crate) fn open_menu(ed: &mut Editor, menu: char) {
    coverage::record("action", &format!("{:?}", Action::Menu(menu)));
    ed.magit_menu_fresh = true;
    // magit-revision-jump replaces magit-status-jump in commit buffers.
    let menu = match ed.magit.as_ref() {
        Some(v)
            if menu == 'h'
                && matches!(
                    v.kind,
                    Kind::Patch(_) | Kind::Diff(diff::Target::Commit(_), _)
                ) =>
        {
            '^'
        }
        _ => menu,
    };
    // transient--init-value: each invocation starts from the value set this
    // session (C-x s), else the saved one (C-x C-s), else the prefix's
    // :value; what an earlier invocation changed without setting is gone.
    let am = arg_menu(menu);
    ed.magit_menus_init.insert(am);
    let start = ed
        .magit_set
        .get(&am)
        .cloned()
        .or_else(|| saved_values(am))
        .unwrap_or_else(|| default_arguments(am));
    set_menu_arguments(ed, am, &start);
    if menu == 'C' && ed.commit_repo.is_some() {
        sync_commit_options(ed);
    }
    // magit-prefix-use-buffer-arguments: a log, diff or refs buffer's own
    // arguments seed its menu (unless configured to "never"; `D` / `R` refresh
    // prefixes always inherit the current buffer's arguments and file filters).
    if menu == 'D'
        || menu == 'R'
        || options::string("magit-prefix-use-buffer-arguments", Some("selected")).as_deref()
            != Some("never")
    {
        match ed.magit.as_ref().map(|v| &v.kind) {
            Some(Kind::FileLog(_, follow)) if menu == 'l' || menu == 'R' => {
                let follow = *follow;
                let args = ed
                    .magit
                    .as_ref()
                    .and_then(|v| v.file_log_args.clone())
                    .unwrap_or_default();
                if !args.is_empty() {
                    let keep_files = menu == 'R';
                    let args: Vec<String> = args
                        .into_iter()
                        .filter(|a| keep_files || !a.starts_with("-- "))
                        .collect();
                    set_menu_arguments(ed, 'l', &args);
                }
                if follow {
                    ed.magit_options.insert(MenuOption::LogFollow);
                } else {
                    ed.magit_options.remove(&MenuOption::LogFollow);
                }
            }
            Some(Kind::Log(_, args)) if menu == 'l' || menu == 'R' => {
                let keep_files = menu == 'R';
                let args: Vec<String> = args
                    .iter()
                    .filter(|a| keep_files || !a.starts_with("-- "))
                    .cloned()
                    .collect();
                set_menu_arguments(ed, 'l', &args);
            }
            Some(Kind::Refs(_, args, _)) if menu == 'y' => {
                let args = args.clone();
                set_menu_arguments(ed, 'y', &args);
            }
            // A buffer's file limit stays with that buffer (`D` keeps it, `d` strips it).
            Some(Kind::Diff(_, args) | Kind::StashPatch(_, args)) if menu == 'd' || menu == 'D' => {
                let keep_files = menu == 'D';
                let args: Vec<String> = args
                    .iter()
                    .filter(|a| (keep_files || !a.starts_with("-- ")) && *a != "--cached")
                    .cloned()
                    .collect();
                set_menu_arguments(ed, 'd', &args);
            }
            Some(Kind::Patch(_)) if menu == 'd' || menu == 'D' => {
                if let Some(v) = ed.magit.as_ref()
                    && !v.patch_args.is_empty()
                {
                    let keep_files = menu == 'D';
                    let args: Vec<String> = v
                        .patch_args
                        .iter()
                        .filter(|a| (keep_files || !a.starts_with("-- ")) && *a != "--cached")
                        .cloned()
                        .collect();
                    set_menu_arguments(ed, 'd', &args);
                }
            }
            Some(Kind::Status) if menu == 'D' => {
                if let Some(v) = ed.magit.as_ref() {
                    let args: Vec<String> = v
                        .status_diff_args
                        .iter()
                        .filter(|a| *a != "--cached")
                        .cloned()
                        .collect();
                    set_menu_arguments(ed, 'd', &args);
                }
            }
            Some(Kind::Status) if menu == 'R' => {
                if let Some(v) = ed.magit.as_ref() {
                    let args = v.status_log_args.clone();
                    set_menu_arguments(ed, 'l', &args);
                }
            }
            _ => {}
        }
    }
    ed.magit_menu = Some(menu);
    ed.magit_history_pos = None;
    ed.magit_menu_help = false;
    crate::pick::magit_menu(ed, menu);
    if let Some(help) = menu_help(menu) {
        ed.set_msg(help);
    } else {
        ed.set_msg(HELP);
    }
}
/// magit-clone: its transient only with magit-clone-always-transient
/// (Fred has no prefix argument; :Magit magit-clone-regular etc. remain).
fn clone_entry() -> Action {
    if options::flag("magit-clone-always-transient", false) {
        Action::Menu('k')
    } else {
        Action::Clone(clone::Op::Regular)
    }
}
fn margin_entries() -> Vec<(&'static str, &'static str, &'static str, Action)> {
    vec![
        ("L", "Margin", "Toggle visibility", Action::Margin('L')),
        ("l", "Margin", "Cycle style", Action::Margin('l')),
        ("d", "Margin", "Toggle details", Action::Margin('d')),
    ]
}
/// magit-diff-wash-diff's status word for a porcelain status letter.
fn status_word(c: u8) -> &'static str {
    match c {
        b'A' => "new file",
        b'D' => "deleted",
        b'R' => "renamed",
        b'C' => "copied",
        b'T' => "typechange",
        _ => "modified",
    }
}
/// An expanded file's body in status: magit-diff-wash-diff keeps the mode
/// and rename lines and the hunks, not the diff, index, --- and +++ lines.
/// Collapsed-section indicator from `magit-section-visibility-indicators`.
pub fn visibility_indicator() -> String {
    match options::value("magit-section-visibility-indicators") {
        Some(toml::Value::Boolean(false)) => String::new(),
        Some(toml::Value::String(s)) => s,
        Some(toml::Value::Array(arr)) => arr
            .iter()
            .rev()
            .find_map(|v| match v {
                toml::Value::String(s) => Some(s.clone()),
                toml::Value::Array(pair) => pair.first()?.as_str().map(str::to_owned),
                _ => None,
            })
            .unwrap_or_else(|| "…".into()),
        _ => "…".into(),
    }
}
fn file_body(
    d: &Diff,
    path: &std::path::Path,
    staged: bool,
    closed_hunks: &HashSet<(PathBuf, bool, usize)>,
    indicator: &str,
) -> Vec<Row> {
    let mut rows = vec![];
    let mut off = 0;
    let mut hunk = None;
    let mut source_line = 0;
    for bytes in d.bytes.split_inclusive(|b| *b == b'\n') {
        if off >= 1024 * 1024 {
            rows.push(Row {
                text: "[diff display truncated]".into(),
                action: None,
            });
            break;
        }
        let mut is_header = false;
        if let Some((i, h)) = d.hunks.iter().enumerate().find(|(_, h)| h.start == off) {
            hunk = Some(i);
            source_line = h.line;
            is_header = true;
        }
        off += bytes.len();
        let header_kept = [
            "old mode",
            "new mode",
            "rename from",
            "rename to",
            "Binary files",
        ]
        .iter()
        .any(|p| bytes.starts_with(p.as_bytes()));
        if hunk.is_none() && !header_kept {
            continue;
        }
        let folded = hunk.is_some_and(|i| closed_hunks.contains(&(path.to_path_buf(), staged, i)));
        let is_removed = if bytes.starts_with(b"@@") || bytes.starts_with(b"\\") {
            true
        } else {
            // Combined diffs (diff --cc) have 2 prefix columns; only a '-' in all/any col without '+' removes from result.
            let combined =
                d.bytes.starts_with(b"diff --cc ") || d.bytes.starts_with(b"diff --combined ");
            if combined {
                bytes.get(..2).is_some_and(|p| p.contains(&b'-'))
            } else {
                bytes.starts_with(b"-")
            }
        };
        if folded && !is_header {
            if !is_removed {
                source_line += 1;
            }
            continue;
        }
        let mut text = String::from_utf8_lossy(&bytes[..bytes.len().min(20_000)])
            .trim_end_matches('\n')
            .to_string();
        if options::flag("magit-diff-hide-trailing-cr-characters", cfg!(windows))
            && text.ends_with('\r')
        {
            text.pop();
        }
        if folded && is_header {
            text.push_str(indicator);
        }
        // Keep control sequences from repository text out of the terminal.
        rows.push(Row {
            text: label(std::path::Path::new(&text)),
            action: hunk.map(|i| RowAction::Hunk(path.to_path_buf(), staged, i, source_line)),
        });
        if hunk.is_some() && !is_removed {
            source_line += 1;
        }
    }
    rows
}
pub fn menu_entries(menu: char) -> Vec<(&'static str, &'static str, &'static str, Action)> {
    let mut v = base_entries(menu);
    // magit-branch-direct-configure / magit-remote-direct-configure: the
    // variables right in the branch and remote menus.
    let direct = |name, from: char, groups: &[&str]| {
        if options::flag(name, true) {
            base_entries(from)
                .into_iter()
                .filter(|e| groups.contains(&e.1))
                .collect::<Vec<_>>()
        } else {
            vec![]
        }
    };
    match menu {
        'b' => v.extend(direct(
            "magit-branch-direct-configure",
            'c',
            &["Configure branch", "Configure repository defaults"],
        )),
        'O' => v.extend(direct(
            "magit-remote-direct-configure",
            'e',
            &["Configure remote"],
        )),
        // magit-pull-or-fetch: the pull menu also fetches.
        'P' if options::flag("magit-pull-or-fetch", false) => v.extend([
            (
                "f",
                "Fetch from",
                "remotes",
                Action::GitRun(&["remote", "update"]),
            ),
            (
                "F",
                "Fetch from",
                "remotes and prune",
                Action::GitRun(&["remote", "update", "--prune"]),
            ),
            (
                "o",
                "Fetch",
                "another branch",
                Action::Net(network::Op::FetchBranch),
            ),
            (
                "s",
                "Fetch",
                "explicit refspec",
                Action::Net(network::Op::FetchRefspec),
            ),
            (
                "m",
                "Fetch",
                "submodules",
                Action::Net(network::Op::FetchModules),
            ),
        ]),
        _ => {}
    }
    // An entry already in the menu keeps its key.
    let mut seen = std::collections::HashSet::new();
    v.retain(|e| seen.insert(e.0));
    v
}
fn base_entries(menu: char) -> Vec<(&'static str, &'static str, &'static str, Action)> {
    use Action::*;
    use workflows::Operation::*;
    match menu {
        // magit-revision-jump.
        '^' => vec![
            ("h", "Jump to", "Headers", RevisionJump("headers")),
            ("m", "Jump to", "Message", RevisionJump("message")),
            ("n", "Jump to", "Notes", RevisionJump("notes")),
            ("s", "Jump to", "Diffstat", RevisionJump("diffstat")),
            ("d", "Jump to", "Diff", RevisionJump("diff")),
        ],
        // git-commit-insert-trailer (C-c C-i in a commit draft).
        '&' => vec![
            (
                "a",
                "Insert trailer ... by yourself",
                "Ack",
                TrailerSelf("Acked-by"),
            ),
            (
                "m",
                "Insert trailer ... by yourself",
                "Modified",
                TrailerSelf("Modified-by"),
            ),
            (
                "r",
                "Insert trailer ... by yourself",
                "Reviewed",
                TrailerSelf("Reviewed-by"),
            ),
            (
                "s",
                "Insert trailer ... by yourself",
                "Signed-off",
                TrailerSelf("Signed-off-by"),
            ),
            (
                "t",
                "Insert trailer ... by yourself",
                "Tested",
                TrailerSelf("Tested-by"),
            ),
            ("C-c", "Insert trailer ... by someone", "Cc", Trailer("Cc")),
            (
                "C-r",
                "Insert trailer ... by someone",
                "Reported",
                Trailer("Reported-by"),
            ),
            (
                "C-i",
                "Insert trailer ... by someone",
                "Suggested",
                Trailer("Suggested-by"),
            ),
            (
                "C-a",
                "Insert trailer ... by someone",
                "Co-authored",
                Trailer("Co-authored-by"),
            ),
            (
                "C-d",
                "Insert trailer ... by someone",
                "Co-developed",
                Trailer("Co-developed-by"),
            ),
            ("lg", "Insert changelog", "GNU-style", Changelog(true)),
            ("lp", "Insert changelog", "plain", Changelog(false)),
        ],
        // magit-fetch-modules.
        'Z' => vec![
            (
                "-v",
                "Arguments",
                "Verbose",
                ToggleOption(MenuOption::Switch('Z', "--verbose")),
            ),
            ("-j", "Arguments", "Number of jobs", ReadOption("--jobs=")),
            (
                "m",
                "Action",
                "Fetch modules",
                Net(network::Op::FetchModules),
            ),
        ],
        // magit-commit-absorb.
        'A' => vec![
            (
                "-f",
                "Arguments",
                "Skip safety checks",
                ToggleOption(MenuOption::Switch('A', "--force")),
            ),
            (
                "-v",
                "Arguments",
                "Increase verbosity",
                ToggleOption(MenuOption::Switch('A', "--verbose")),
            ),
            ("x", "Actions", "Absorb", CommitEdit(commit::Op::Absorb)),
        ],
        // magit-commit-autofixup.
        'H' => vec![
            (
                "-c",
                "Arguments",
                "Diff context lines",
                ReadOption("--context="),
            ),
            ("-s", "Arguments", "Strictness", ReadOption("--strict=")),
            (
                "-v",
                "Arguments",
                "Increase verbosity",
                ToggleOption(MenuOption::Switch('H', "-vv")),
            ),
            ("x", "Actions", "Absorb", CommitEdit(commit::Op::Autofixup)),
        ],
        // magit-dispatch with evil-collection-magit-popup-changes
        // (o ', O \", V _, X O, v -, k x).
        '?' => vec![
            ("A", "Transient commands", "Apply", Menu('x')),
            ("b", "Transient commands", "Branch", Menu('b')),
            ("B", "Transient commands", "Bisect", Menu('G')),
            ("c", "Transient commands", "Commit", Menu('C')),
            ("C", "Transient commands", "Clone", clone_entry()),
            ("d", "Transient commands", "Diff", Menu('d')),
            ("D", "Transient commands", "Diff (change)", Menu('D')),
            ("e", "Transient commands", "Ediff (dwim)", EdiffDwim),
            ("E", "Transient commands", "Ediff", Menu('U')),
            ("f", "Transient commands", "Fetch", Menu('f')),
            ("F", "Transient commands", "Pull", Menu('P')),
            ("h", "Transient commands", "Help", Info),
            ("C-xi", "Transient commands", "Info", Info),
            (
                "H",
                "Transient commands",
                "Section info",
                DescribeSection(true),
            ),
            ("i", "Transient commands", "Ignore", Menu('g')),
            ("I", "Transient commands", "Init", Init),
            ("j", "Transient commands", "Jump to section", Menu('h')),
            ("J", "Transient commands", "Display buffer", StatusQuick),
            ("l", "Transient commands", "Log", Menu('l')),
            ("L", "Transient commands", "Log (change)", Menu('R')),
            ("m", "Transient commands", "Merge", Menu('M')),
            ("M", "Transient commands", "Remote", Menu('O')),
            ("'", "Transient commands", "Submodule", Menu('o')),
            ("\"", "Transient commands", "Subtree", Menu('u')),
            ("P", "Transient commands", "Push", Menu('p')),
            (
                "Q",
                "Transient commands",
                "Command",
                Misc(misc::Op::GitCommand { topdir: false }),
            ),
            ("r", "Transient commands", "Rebase", Menu('r')),
            ("t", "Transient commands", "Tag", Menu('t')),
            ("T", "Transient commands", "Note", Menu('N')),
            ("_", "Transient commands", "Revert", Menu('v')),
            ("w", "Transient commands", "Apply patches", Menu('w')),
            ("W", "Transient commands", "Format patches", Menu('W')),
            ("O", "Transient commands", "Reset", Menu('X')),
            ("y", "Transient commands", "Show Refs", Menu('y')),
            (
                "Y",
                "Transient commands",
                "Cherries",
                LogOp(log::Op::Cherry),
            ),
            ("z", "Transient commands", "Stash", Menu('z')),
            ("Z", "Transient commands", "Worktree", Menu('Y')),
            ("!", "Transient commands", "Run", Menu('!')),
            ("a", "Applying changes", "Apply", ApplyDiff(false)),
            ("s", "Applying changes", "Stage", Stage),
            ("u", "Applying changes", "Unstage", Unstage),
            (
                "-",
                "Applying changes",
                "Reverse",
                ApplyOp(apply::Kind::Reverse),
            ),
            (
                "x",
                "Applying changes",
                "Discard",
                ApplyOp(apply::Kind::Discard),
            ),
            (
                "S",
                "Applying changes",
                "Stage all",
                ApplyOp(apply::Kind::StageModified),
            ),
            (
                "U",
                "Applying changes",
                "Unstage all",
                ApplyOp(apply::Kind::UnstageAll),
            ),
            ("g", "Essential commands", "Refresh current buffer", Refresh),
            ("q", "Essential commands", "Bury current buffer", Return),
        ],
        '*' => vec![
            ("s", "Inspect", "Status", Status),
            ("l", "Inspect", "Log menu", Menu('l')),
            ("L", "Inspect", "Current file log", FileLog),
            ("d", "Inspect", "Diff", Menu('d')),
            ("i", "Repository", "Init", Init),
            ("F", "Inspect", "File dispatch", Menu('F')),
            ("X", "History", "Reset", Menu('X')),
            ("Z", "Repository", "Worktree", Menu('Y')),
            ("T", "Inspect", "Notes", Menu('N')),
            ("Y", "Inspect", "Cherries", LogOp(log::Op::Cherry)),
            ("y", "Inspect", "Show Refs", Menu('y')),
            ("D", "Inspect", "Diff (change)", Menu('D')),
            ("e", "Inspect", "Ediff (dwim)", EdiffDwim),
            ("E", "Inspect", "Ediff", Menu('U')),
            ("j", "Inspect", "Jump to section", Menu('h')),
            ("!", "Repository", "Run", Menu('!')),
            ("$", "Repository", "Show process buffer", ProcessBuffer),
            (
                "Q",
                "Repository",
                "Command",
                Misc(misc::Op::GitCommand { topdir: false }),
            ),
            // Upstream's i is the user's init key: gitignore takes upstream's I.
            ("I", "Repository", "Ignore", Menu('g')),
            (">", "Repository", "Sparse checkout", Menu('>')),
            ("o", "Repository", "Submodules", Menu('o')),
            ("O", "Repository", "Subtrees", Menu('u')),
            ("W", "Repository", "Patches", Menu('W')),
            // Upstream's B is the user's blame key, so bisect lives on G.
            ("G", "History", "Bisect", Menu('G')),
            ("b", "Branch", "Branch operations", Menu('b')),
            ("B", "Inspect", "Blame", Menu('B')),
            ("c", "Commit", "Commit menu", Menu('C')),
            ("C", "Repository", "Clone", clone_entry()),
            ("&", "Repository", "Bundle (M-x upstream)", Menu('J')),
            ("w", "Repository", "Apply patches", Menu('w')),
            ("p", "Network", "Push", Menu('p')),
            ("P", "Network", "Pull", Menu('P')),
            ("f", "Network", "Fetch", Menu('f')),
            ("z", "Change", "Stash", Menu('z')),
            ("t", "Tag", "Tags", Menu('t')),
            // magit-dispatch keys: m merge, M remote.
            ("m", "History", "Merge", Menu('M')),
            ("M", "Network", "Remote", Menu('O')),
            ("R", "History", "Rebase", Menu('r')),
            ("r", "History", "Revert", Menu('v')),
            ("x", "History", "Cherry-pick", Menu('x')),
            ("v", "History", "Revert", Menu('v')),
            // magit-dispatch keys.
            ("A", "History", "Cherry-pick", Menu('x')),
            ("V", "History", "Revert", Menu('v')),
        ],
        'p' => {
            use network::Op::*;
            vec![
                (
                    "-f",
                    "Arguments",
                    "Force with lease",
                    ToggleOption(MenuOption::PushForceWithLease),
                ),
                (
                    "-F",
                    "Arguments",
                    "Force",
                    ToggleOption(MenuOption::PushForce),
                ),
                (
                    "-h",
                    "Arguments",
                    "Disable hooks",
                    ToggleOption(MenuOption::PushNoVerify),
                ),
                (
                    "-n",
                    "Arguments",
                    "Dry run",
                    ToggleOption(MenuOption::PushDryRun),
                ),
                (
                    "-u",
                    "Arguments",
                    "Set upstream",
                    ToggleOption(MenuOption::PushSetUpstream),
                ),
                (
                    "-T",
                    "Arguments",
                    "Include all tags",
                    ToggleOption(MenuOption::PushTags),
                ),
                (
                    "-t",
                    "Arguments",
                    "Include related annotated tags",
                    ToggleOption(MenuOption::PushFollowTags),
                ),
                ("p", "Push current to", "pushRemote", Net(PushRemote)),
                ("u", "Push current to", "@{upstream}", Net(PushUpstream)),
                ("e", "Push current to", "elsewhere", Net(PushElsewhere)),
                ("o", "Push", "another branch", Net(PushOther)),
                ("r", "Push", "explicit refspecs", Net(PushRefspecs)),
                ("m", "Push", "matching branches", Net(PushMatching)),
                ("T", "Push", "a tag", Net(PushTag)),
                ("t", "Push", "all tags", Net(PushTags)),
                (
                    "-o",
                    "Arguments",
                    "Set push option",
                    ReadOption("--push-option="),
                ),
                ("n", "Push", "a note ref", Net(PushNotesRef)),
                ("C", "Configure", "Set variables...", Menu('c')),
            ]
        }
        'f' => {
            use network::Op::*;
            vec![
                (
                    "-p",
                    "Arguments",
                    "Prune deleted branches",
                    ToggleOption(MenuOption::FetchPrune),
                ),
                (
                    "-t",
                    "Arguments",
                    "Fetch all tags",
                    ToggleOption(MenuOption::FetchTags),
                ),
                (
                    "-F",
                    "Arguments",
                    "Force",
                    ToggleOption(MenuOption::FetchForce),
                ),
                ("p", "Fetch from", "pushRemote", Net(FetchRemote)),
                ("u", "Fetch from", "current remote", Net(FetchUpstream)),
                ("e", "Fetch from", "elsewhere", Net(FetchElsewhere)),
                ("a", "Fetch from", "all remotes", Net(FetchAll)),
                ("o", "Fetch", "another branch", Net(FetchBranch)),
                ("r", "Fetch", "explicit refspec", Net(FetchRefspec)),
                ("m", "Fetch", "submodules", Net(FetchModules)),
                (
                    "-u",
                    "Arguments",
                    "Fetch full history",
                    ToggleOption(MenuOption::Switch('f', "--unshallow")),
                ),
                ("C", "Configure", "variables...", Menu('c')),
            ]
        }
        'P' => {
            use network::Op::*;
            vec![
                (
                    "-f",
                    "Arguments",
                    "Fast-forward only",
                    ToggleOption(MenuOption::PullFfOnly),
                ),
                (
                    "-r",
                    "Arguments",
                    "Rebase local commits",
                    CycleOption("--rebase="),
                ),
                (
                    "-F",
                    "Arguments",
                    "Force",
                    ToggleOption(MenuOption::PullForce),
                ),
                ("p", "Pull into current from", "pushRemote", Net(PullRemote)),
                (
                    "u",
                    "Pull into current from",
                    "@{upstream}",
                    Net(PullUpstream),
                ),
                (
                    "e",
                    "Pull into current from",
                    "elsewhere",
                    Net(PullElsewhere),
                ),
                (
                    "U",
                    "Pull into @{upstream} from",
                    "its upstream",
                    Net(PullIntoUpstream),
                ),
                (
                    "r",
                    "Configure",
                    "branch.<branch>.rebase",
                    Configure(configure::Op::BranchRebase),
                ),
                (
                    "-A",
                    "Arguments",
                    "Autostash",
                    ToggleOption(MenuOption::Switch('P', "--autostash")),
                ),
                ("C", "Configure", "variables...", Menu('c')),
            ]
        }
        'd' => {
            use diff::Op::*;
            vec![
                (
                    "-b",
                    "Limit arguments",
                    "Ignore whitespace changes",
                    ToggleOption(MenuOption::DiffIgnoreSpace),
                ),
                (
                    "-w",
                    "Limit arguments",
                    "Ignore all whitespace",
                    ToggleOption(MenuOption::DiffIgnoreAllSpace),
                ),
                (
                    "-i",
                    "Limit arguments",
                    "Ignore submodules",
                    CycleOption("--ignore-submodules="),
                ),
                (
                    "-W",
                    "Context arguments",
                    "Show surrounding functions",
                    ToggleOption(MenuOption::DiffFunctionContext),
                ),
                (
                    "-A",
                    "Tune arguments",
                    "Diff algorithm",
                    CycleOption("--diff-algorithm="),
                ),
                (
                    "-X",
                    "Tune arguments",
                    "Diff merges",
                    CycleOption("--diff-merges="),
                ),
                ("-M", "Tune arguments", "Detect renames", ReadOption("-M")),
                (
                    "-x",
                    "Tune arguments",
                    "Disallow external diff drivers",
                    ToggleOption(MenuOption::DiffNoExt),
                ),
                (
                    "-s",
                    "Tune arguments",
                    "Show stats",
                    ToggleOption(MenuOption::DiffStat),
                ),
                (
                    "=g",
                    "Tune arguments",
                    "Show signature",
                    ToggleOption(MenuOption::DiffSignature),
                ),
                (
                    "-D",
                    "Limit arguments",
                    "Omit preimage for deletes",
                    ToggleOption(MenuOption::Switch('d', "--irreversible-delete")),
                ),
                ("-U", "Context arguments", "Context lines", ReadOption("-U")),
                ("-C", "Tune arguments", "Detect copies", ReadOption("-C")),
                (
                    "-H",
                    "Tune arguments",
                    "Detect copies if source unmodified",
                    ToggleOption(MenuOption::Switch('d', "--find-copies-harder")),
                ),
                (
                    "-R",
                    "Tune arguments",
                    "Reverse sides",
                    ToggleOption(MenuOption::Switch('d', "-R")),
                ),
                (
                    "-m",
                    "Tune arguments",
                    "Color moved lines",
                    CycleOption("--color-moved="),
                ),
                (
                    "=w",
                    "Tune arguments",
                    "Whitespace for moved lines",
                    CycleOption("--color-moved-ws="),
                ),
                ("--", "Limit arguments", "Limit to files", ReadOption("-- ")),
                ("d", "Actions", "Dwim", Diff(Dwim)),
                ("r", "Actions", "Diff range", Diff(Range)),
                ("p", "Actions", "Diff paths", Diff(Paths)),
                ("u", "Actions", "Diff unstaged", Diff(Unstaged)),
                ("s", "Actions", "Diff staged", Diff(Staged)),
                ("w", "Actions", "Diff worktree", Diff(Worktree)),
                ("c", "Actions", "Show commit", Diff(ShowCommit)),
                ("t", "Actions", "Show stash", Diff(ShowStash)),
            ]
        }
        // magit-diff-refresh: the same arguments (stored as menu d's), then
        // refresh this buffer with them.
        'D' => {
            let mut v: Vec<_> = menu_entries('d')
                .into_iter()
                .filter(|e| e.1 != "Actions")
                .collect();
            v.extend([
                ("g", "Refresh", "buffer", DiffRefresh(diff::Refresh::Buffer)),
                (
                    "s",
                    "Refresh",
                    "buffer and set defaults",
                    TransientSet(false),
                ),
                (
                    "w",
                    "Refresh",
                    "buffer and save defaults",
                    TransientSet(true),
                ),
                (
                    "r",
                    "Do",
                    "switch range type",
                    DiffRefresh(diff::Refresh::SwitchRange),
                ),
                (
                    "f",
                    "Do",
                    "flip revisions",
                    DiffRefresh(diff::Refresh::Flip),
                ),
                ("t", "Toggle", "hunk refinement", DiffToggle('t')),
                ("T", "Toggle", "hunk fontification", DiffToggle('T')),
                (
                    "F",
                    "Toggle",
                    "file filter",
                    DiffRefresh(diff::Refresh::FileFilter),
                ),
                ("b", "Toggle", "buffer lock", BufferLock),
            ]);
            v
        }
        'l' => {
            use log::Op as L;
            let sw = |a| ToggleOption(MenuOption::Switch('l', a));
            vec![
                (
                    "-n",
                    "Commit limiting",
                    "Limit number of commits",
                    ReadOption("-n"),
                ),
                (
                    "-A",
                    "Commit limiting",
                    "Limit to author",
                    ReadOption("--author="),
                ),
                (
                    "=s",
                    "Commit limiting",
                    "Limit to commits since",
                    ReadOption("--since="),
                ),
                (
                    "=u",
                    "Commit limiting",
                    "Limit to commits until",
                    ReadOption("--until="),
                ),
                (
                    "-F",
                    "Commit limiting",
                    "Search messages",
                    ReadOption("--grep="),
                ),
                (
                    "-i",
                    "Commit limiting",
                    "Search case-insensitive",
                    sw("--regexp-ignore-case"),
                ),
                (
                    "-I",
                    "Commit limiting",
                    "Invert search pattern",
                    sw("--invert-grep"),
                ),
                ("-G", "Commit limiting", "Search changes", ReadOption("-G")),
                (
                    "-S",
                    "Commit limiting",
                    "Search occurrences",
                    ReadOption("-S"),
                ),
                (
                    "-L",
                    "Commit limiting",
                    "Trace line evolution",
                    ReadOption("-L"),
                ),
                ("--", "Commit limiting", "Limit to files", ReadOption("-- ")),
                ("=M", "Commit limiting", "Only merges", sw("--merges")),
                ("=m", "Commit limiting", "Omit merges", sw("--no-merges")),
                (
                    "=p",
                    "Commit limiting",
                    "First parent",
                    sw("--first-parent"),
                ),
                (
                    "-D",
                    "History simplification",
                    "Simplify by decoration",
                    sw("--simplify-by-decoration"),
                ),
                (
                    "-f",
                    "History simplification",
                    "Follow renames when showing single-file log",
                    ToggleOption(MenuOption::LogFollow),
                ),
                (
                    "/s",
                    "History simplification",
                    "Only commits changing given paths",
                    sw("--sparse"),
                ),
                (
                    "/d",
                    "History simplification",
                    "Only selected commits plus meaningful history",
                    sw("--dense"),
                ),
                (
                    "/a",
                    "History simplification",
                    "Only commits existing directly on ancestry path",
                    sw("--ancestry-path"),
                ),
                (
                    "/f",
                    "History simplification",
                    "Do not prune history",
                    sw("--full-history"),
                ),
                (
                    "/m",
                    "History simplification",
                    "Prune some history",
                    sw("--simplify-merges"),
                ),
                (
                    "-o",
                    "Commit ordering",
                    "Order commits by",
                    CycleOption("--"),
                ),
                ("-r", "Commit ordering", "Reverse order", sw("--reverse")),
                ("-g", "Formatting", "Show graph", sw("--graph")),
                ("-c", "Formatting", "Show graph in color", sw("--color")),
                (
                    "=g",
                    "Formatting",
                    "Show graph lanes",
                    ReadOption("--graph-lane-limit="),
                ),
                ("-d", "Formatting", "Show refnames", sw("--decorate")),
                (
                    "=S",
                    "Formatting",
                    "Show signatures",
                    sw("--show-signature"),
                ),
                ("-h", "Formatting", "Show header", sw("++header")),
                ("-p", "Formatting", "Show diffs", sw("--patch")),
                ("-s", "Formatting", "Show diffstats", sw("--stat")),
                ("l", "Log", "current", Log),
                ("o", "Log", "other", LogOp(L::Other)),
                ("h", "Log", "HEAD", LogHead),
                ("u", "Log", "related", LogOp(L::Related)),
                ("L", "Log", "local branches", LogOp(L::LocalBranches)),
                ("b", "Log", "all branches", LogOp(L::AllBranches)),
                ("a", "Log", "all references", LogOp(L::All)),
                ("R", "Log", "reflog objects", LogOp(L::Reflog)),
                ("B", "Log", "matching branches", LogOp(L::MatchingBranches)),
                ("T", "Log", "matching tags", LogOp(L::MatchingTags)),
                ("m", "Log", "merged", LogOp(L::Merged)),
                ("r", "Reflog", "current", Reflog(Some(String::new()))),
                ("O", "Reflog", "other", Reflog(None)),
                ("H", "Reflog", "HEAD", Reflog(Some("HEAD".into()))),
                ("s", "Other", "shortlog", Menu('S')),
                ("i", "Wiplog", "index", Wip(wip::Op::LogIndex)),
                ("w", "Wiplog", "worktree", Wip(wip::Op::LogWorktree)),
            ]
        }
        'o' => {
            use submodule::Op as O;
            let sw = |a| ToggleOption(MenuOption::Switch('o', a));
            vec![
                ("-f", "Arguments", "Force", sw("--force")),
                ("-r", "Arguments", "Recursive", sw("--recursive")),
                ("-N", "Arguments", "Do not fetch", sw("--no-fetch")),
                ("-C", "Arguments", "Checkout tip", sw("--checkout")),
                ("-R", "Arguments", "Rebase onto tip", sw("--rebase")),
                ("-M", "Arguments", "Merge tip", sw("--merge")),
                ("-U", "Arguments", "Use upstream tip", sw("--remote")),
                (
                    "a",
                    "One module actions",
                    "Add            git submodule add [--force]",
                    Submodule(O::Add),
                ),
                (
                    "r",
                    "One module actions",
                    "Register       git submodule init",
                    Submodule(O::Register),
                ),
                (
                    "p",
                    "One module actions",
                    "Populate       git submodule update --init [--recursive]",
                    Submodule(O::Populate),
                ),
                (
                    "u",
                    "One module actions",
                    "Update         git submodule update [--force] [--no-fetch] [--remote] [--recursive] [--checkout|--rebase|--merge]",
                    Submodule(O::Update),
                ),
                (
                    "s",
                    "One module actions",
                    "Synchronize    git submodule sync [--recursive]",
                    Submodule(O::Synchronize),
                ),
                (
                    "d",
                    "One module actions",
                    "Unpopulate     git submodule deinit [--force]",
                    Submodule(O::Unpopulate),
                ),
                ("k", "One module actions", "Remove", Submodule(O::Remove)),
                (
                    "l",
                    "Populated modules actions",
                    "List modules",
                    Submodule(O::List),
                ),
                (
                    "f",
                    "Populated modules actions",
                    "Fetch modules",
                    Net(network::Op::FetchModules),
                ),
            ]
        }
        'k' => {
            use clone::Op as K;
            let sw = |a| ToggleOption(MenuOption::Switch('k', a));
            vec![
                (
                    "-B",
                    "Fetch arguments",
                    "Clone a single branch",
                    sw("--single-branch"),
                ),
                (
                    "-n",
                    "Fetch arguments",
                    "Do not clone tags",
                    sw("--no-tags"),
                ),
                (
                    "-S",
                    "Fetch arguments",
                    "Clones submodules",
                    sw("--recurse-submodules"),
                ),
                ("-l", "Fetch arguments", "Do not optimize", sw("--no-local")),
                (
                    "-o",
                    "Setup arguments",
                    "Set name of remote",
                    ReadOption("--origin="),
                ),
                (
                    "-b",
                    "Setup arguments",
                    "Set HEAD branch",
                    ReadOption("--branch="),
                ),
                (
                    "-f",
                    "Setup arguments",
                    "Filter some objects",
                    ReadOption("--filter="),
                ),
                (
                    "-g",
                    "Setup arguments",
                    "Separate git directory",
                    ReadOption("--separate-git-dir="),
                ),
                (
                    "-t",
                    "Setup arguments",
                    "Use template directory",
                    ReadOption("--template="),
                ),
                (
                    "-s",
                    "Local sharing arguments",
                    "Share objects",
                    sw("--shared"),
                ),
                (
                    "-h",
                    "Local sharing arguments",
                    "Do not use hardlinks",
                    sw("--no-hardlinks"),
                ),
                ("C", "Clone", "regular", Clone(K::Regular)),
                ("s", "Clone", "shallow", Clone(K::Shallow)),
                ("d", "Clone", "shallow since date", Clone(K::ShallowSince)),
                ("e", "Clone", "shallow excluding", Clone(K::ShallowExclude)),
                (">", "Clone", "sparse checkout", Clone(K::Sparse)),
                ("b", "Clone", "bare", Clone(K::Bare)),
                ("m", "Clone", "mirror", Clone(K::Mirror)),
            ]
        }
        'y' => vec![
            ("-c", "Arguments", "Contains", ReadOption("--contains=")),
            ("-M", "Arguments", "Merged", ReadOption("--merged=")),
            (
                "-m",
                "Arguments",
                "Merged to HEAD",
                ToggleOption(MenuOption::Switch('y', "--merged")),
            ),
            ("-N", "Arguments", "Not merged", ReadOption("--no-merged=")),
            (
                "-n",
                "Arguments",
                "Not merged to HEAD",
                ToggleOption(MenuOption::Switch('y', "--no-merged")),
            ),
            ("-s", "Arguments", "Sort", CycleOption("--sort=")),
            (
                "y",
                "Actions",
                "Show refs, comparing them with HEAD",
                Refs(refs::Op::Head),
            ),
            (
                "c",
                "Actions",
                "Show refs, comparing them with current branch",
                Refs(refs::Op::Current),
            ),
            (
                "o",
                "Actions",
                "Show refs, comparing them with other branch",
                Refs(refs::Op::Other),
            ),
            (
                "r",
                "Actions",
                "Show refs, changing commit count display",
                Refs(refs::Op::Count),
            ),
        ],
        'g' => {
            use ignore::Op as G;
            vec![
                (
                    "t",
                    "Gitignore",
                    "shared at toplevel (.gitignore)",
                    Ignore(G::Topdir),
                ),
                (
                    "s",
                    "Gitignore",
                    "shared in subdirectory (path/to/.gitignore)",
                    Ignore(G::Subdir),
                ),
                (
                    "p",
                    "Gitignore",
                    "privately (.git/info/exclude)",
                    Ignore(G::Gitdir),
                ),
                (
                    "g",
                    "Gitignore",
                    "privately for all repositories (core.excludesFile)",
                    Ignore(G::System),
                ),
                (
                    "w",
                    "Skip worktree",
                    "do skip worktree",
                    Ignore(G::SkipWorktree),
                ),
                (
                    "W",
                    "Skip worktree",
                    "do not skip worktree",
                    Ignore(G::NoSkipWorktree),
                ),
                (
                    "u",
                    "Assume unchanged",
                    "do assume unchanged",
                    Ignore(G::AssumeUnchanged),
                ),
                (
                    "U",
                    "Assume unchanged",
                    "do not assume unchanged",
                    Ignore(G::NoAssumeUnchanged),
                ),
            ]
        }
        '>' => {
            use ignore::Op as G;
            vec![
                (
                    "-i",
                    "Arguments for enabling",
                    "Use sparse index",
                    ToggleOption(MenuOption::Switch('>', "--sparse-index")),
                ),
                (
                    "e",
                    "Actions",
                    "Enable sparse checkout",
                    Ignore(G::SparseEnable),
                ),
                (
                    "d",
                    "Actions",
                    "Disable sparse checkout",
                    Ignore(G::SparseDisable),
                ),
                ("r", "Actions", "Reapply rules", Ignore(G::SparseReapply)),
                ("s", "Actions", "Set directories", Ignore(G::SparseSet)),
                ("a", "Actions", "Add directories", Ignore(G::SparseAdd)),
            ]
        }
        // magit-stash-push: git stash push with its own arguments.
        'Q' => vec![
            ("--", "Arguments", "Limit to file", ReadOption("-- ")),
            (
                "-u",
                "Arguments",
                "Also save untracked files",
                ToggleOption(MenuOption::Switch('Q', "--include-untracked")),
            ),
            (
                "-a",
                "Arguments",
                "Also save untracked and ignored files",
                ToggleOption(MenuOption::Switch('Q', "--all")),
            ),
            (
                "-k",
                "Arguments",
                "Keep index",
                ToggleOption(MenuOption::Switch('Q', "--keep-index")),
            ),
            (
                "-K",
                "Arguments",
                "Don't keep index",
                ToggleOption(MenuOption::Switch('Q', "--no-keep-index")),
            ),
            ("P", "Actions", "push", StashPush),
        ],
        // magit-status-jump (no Imenu in Fred).
        'h' => vec![
            ("z", "Jump to", "Stashes", Jump("Stashes")),
            ("t", "Jump to", "Tracked files", Jump("Tracked files")),
            ("n", "Jump to", "Untracked files", Jump("Untracked files")),
            ("i", "Jump to", "Ignored files", Jump("Ignored files")),
            ("u", "Jump to", "Unstaged changes", Jump("Unstaged changes")),
            ("s", "Jump to", "Staged changes", Jump("Staged changes")),
            (
                "fu",
                "Jump to",
                "Unpulled from @{upstream}",
                Jump("Unpulled from @{upstream}"),
            ),
            (
                "fp",
                "Jump to",
                "Unpulled from <push-remote>",
                Jump("Unpulled from <push-remote>"),
            ),
            (
                "pu",
                "Jump to",
                "Unpushed to @{upstream}",
                Jump("Unpushed to @{upstream}"),
            ),
            (
                "pp",
                "Jump to",
                "Unpushed to <push-remote>",
                Jump("Unpushed to <push-remote>"),
            ),
            (
                "a",
                "Jump to",
                "Assume-unchanged files",
                Jump("Assume-unchanged files"),
            ),
            (
                "w",
                "Jump to",
                "Skip-worktree files",
                Jump("Skip-worktree files"),
            ),
        ],
        // magit-ediff: Git's difftool and mergetool in the terminal (no Ediff).
        'U' => {
            use ediff::Op as E;
            vec![
                ("E", "Ediff", "Dwim", EdiffDwim),
                ("m", "Resolve", "Resolve rest", Ediff(E::ResolveRest)),
                (
                    "M",
                    "Resolve",
                    "Resolve all conflicts",
                    Ediff(E::ResolveAll),
                ),
                ("t", "Resolve", "Resolve using mergetool", Menu('V')),
                ("u", "Show", "Show unstaged", Ediff(E::ShowUnstaged)),
                ("i", "Show", "Show staged", Ediff(E::ShowStaged)),
                ("w", "Show", "Show worktree", Ediff(E::ShowWorktree)),
                ("c", "Show", "Show commit", Ediff(E::ShowCommit)),
                ("r", "Show", "Show range", Ediff(E::Compare)),
                ("z", "Show", "Show stash", Ediff(E::ShowStash)),
                ("s", "Ediff", "Stage", EdiffStage),
            ]
        }
        // magit-git-mergetool.
        'V' => vec![
            (
                "-t",
                "Settings",
                "Override mergetool",
                ReadOption("--tool="),
            ),
            (
                "=t",
                "Settings",
                "merge.guitool",
                Configure(configure::Op::GlobalTool("merge.guitool")),
            ),
            (
                "=T",
                "Settings",
                "merge.tool",
                Configure(configure::Op::GlobalTool("merge.tool")),
            ),
            (
                "-r",
                "Settings",
                "mergetool.hideResolved",
                Configure(configure::Op::GlobalBool("mergetool.hideResolved", "false")),
            ),
            (
                "-b",
                "Settings",
                "mergetool.keepBackup",
                Configure(configure::Op::GlobalBool("mergetool.keepBackup", "true")),
            ),
            (
                "-k",
                "Settings",
                "mergetool.keepTemporaries",
                Configure(configure::Op::GlobalBool(
                    "mergetool.keepTemporaries",
                    "false",
                )),
            ),
            (
                "-w",
                "Settings",
                "mergetool.writeToTemp",
                Configure(configure::Op::GlobalBool("mergetool.writeToTemp", "false")),
            ),
            (
                "m",
                "Actions",
                "Invoke mergetool",
                Ediff(ediff::Op::ResolveRest),
            ),
        ],
        // magit-run: git subcommands and shell commands in the terminal, and
        // graphical tools started in the background.
        '!' => vec![
            (
                "!",
                "Run git subcommand",
                "in repository root",
                Misc(misc::Op::GitCommand { topdir: true }),
            ),
            (
                "p",
                "Run git subcommand",
                "in working directory",
                Misc(misc::Op::GitCommand { topdir: false }),
            ),
            (
                "s",
                "Run shell command",
                "in repository root",
                Misc(misc::Op::ShellCommand { topdir: true }),
            ),
            (
                "S",
                "Run shell command",
                "in working directory",
                Misc(misc::Op::ShellCommand { topdir: false }),
            ),
            ("k", "Launch", "gitk", Misc(misc::Op::Gitk(""))),
            ("a", "Launch", "gitk --all", Misc(misc::Op::Gitk("--all"))),
            (
                "b",
                "Launch",
                "gitk --branches",
                Misc(misc::Op::Gitk("--branches")),
            ),
            ("g", "Launch", "git gui", Misc(misc::Op::GitGui)),
            (
                "m",
                "Launch",
                "git mergetool --gui",
                GitRun(&["mergetool", "--gui"]),
            ),
        ],
        // magit-log-refresh: the log arguments, then g applies them here.
        'R' => {
            let mut v: Vec<_> = base_entries('l')
                .into_iter()
                .filter(|e| !matches!(e.1, "Log" | "Reflog" | "Other" | "Wiplog"))
                .collect();
            v.push(("g", "Refresh", "buffer", LogRefresh));
            v.push((
                "s",
                "Refresh",
                "buffer and set defaults",
                TransientSet(false),
            ));
            v.push((
                "w",
                "Refresh",
                "buffer and save defaults",
                TransientSet(true),
            ));
            v.extend(margin_entries());
            v.push(("x", "Margin", "Toggle shortstat", Margin('x')));
            v.push(("b", "Toggle", "buffer lock", BufferLock));
            v
        }
        // magit-margin-settings.
        'L' => {
            let mut v = margin_entries();
            v.push(("v", "Margin", "Change verbosity", Refs(refs::Op::Count)));
            v
        }
        'J' => vec![
            ("c", "Actions", "create", Menu('j')),
            ("v", "Actions", "verify", Bundle(bundle::Op::Verify)),
            ("l", "Actions", "list-heads", Bundle(bundle::Op::ListHeads)),
        ],
        'j' => vec![
            (
                "-a",
                "Arguments",
                "Include all refs",
                ToggleOption(MenuOption::Switch('j', "--all")),
            ),
            (
                "-b",
                "Arguments",
                "Include branches",
                ReadOption("--branches="),
            ),
            ("-t", "Arguments", "Include tags", ReadOption("--tags=")),
            (
                "-r",
                "Arguments",
                "Include remotes",
                ReadOption("--remotes="),
            ),
            ("-g", "Arguments", "Include refs", ReadOption("--glob=")),
            ("-e", "Arguments", "Exclude refs", ReadOption("--exclude=")),
            (
                "-n",
                "Arguments",
                "Limit number of commits",
                ReadOption("-n"),
            ),
            (
                "=s",
                "Arguments",
                "Limit to commits since",
                ReadOption("--since="),
            ),
            (
                "=u",
                "Arguments",
                "Limit to commits until",
                ReadOption("--until="),
            ),
            (
                "c",
                "Actions",
                "create regular bundle",
                Bundle(bundle::Op::Create),
            ),
            (
                "t",
                "Actions",
                "create tracked bundle",
                Bundle(bundle::Op::CreateTracked),
            ),
            (
                "u",
                "Actions",
                "update tracked bundle",
                Bundle(bundle::Op::UpdateTracked),
            ),
        ],
        'W' => vec![
            ("c", "Actions", "Create patches", Menu('K')),
            ("w", "Actions", "Apply patches", Menu('w')),
            ("a", "Actions", "Apply plain patch", Menu('a')),
            ("s", "Actions", "Save diff as patch", Patch(patch::Op::Save)),
            (
                "r",
                "Actions",
                "Request pull",
                Patch(patch::Op::RequestPull),
            ),
        ],
        // magit-patch-create: upstream's "C-m x" keys are "=x" here.
        'K' => {
            let sw = |a| ToggleOption(MenuOption::Switch('K', a));
            vec![
                (
                    "=R",
                    "Mail arguments",
                    "In reply to",
                    ReadOption("--in-reply-to="),
                ),
                (
                    "=s",
                    "Mail arguments",
                    "Thread style",
                    CycleOption("--thread="),
                ),
                ("=f", "Mail arguments", "From", ReadOption("--from=")),
                ("=t", "Mail arguments", "To", ReadOption("--to=")),
                ("=c", "Mail arguments", "CC", ReadOption("--cc=")),
                (
                    "=b",
                    "Patch arguments",
                    "Insert base commit",
                    ReadOption("--base="),
                ),
                (
                    "=v",
                    "Patch arguments",
                    "Reroll count",
                    ReadOption("--reroll-count="),
                ),
                (
                    "=i",
                    "Patch arguments",
                    "Insert interdiff",
                    ReadOption("--interdiff="),
                ),
                (
                    "=d",
                    "Patch arguments",
                    "Insert range-diff",
                    ReadOption("--range-diff="),
                ),
                (
                    "=p",
                    "Patch arguments",
                    "Subject Prefix",
                    ReadOption("--subject-prefix="),
                ),
                ("=r", "Patch arguments", "RFC subject prefix", sw("--rfc")),
                (
                    "=l",
                    "Patch arguments",
                    "Add cover letter",
                    sw("--cover-letter"),
                ),
                (
                    "=D",
                    "Patch arguments",
                    "Use branch description",
                    CycleOption("--cover-from-description="),
                ),
                (
                    "=n",
                    "Patch arguments",
                    "Insert commentary from notes",
                    ReadOption("--notes="),
                ),
                (
                    "=o",
                    "Patch arguments",
                    "Output directory",
                    ReadOption("--output-directory="),
                ),
                ("-U", "Diff arguments", "Context lines", ReadOption("-U")),
                ("-M", "Diff arguments", "Detect renames", sw("-M")),
                ("-C", "Diff arguments", "Detect copies", sw("-C")),
                (
                    "-A",
                    "Diff arguments",
                    "Diff algorithm",
                    CycleOption("--diff-algorithm="),
                ),
                (
                    "-b",
                    "Diff arguments",
                    "Ignore whitespace changes",
                    sw("--ignore-space-change"),
                ),
                (
                    "-w",
                    "Diff arguments",
                    "Ignore all whitespace",
                    sw("--ignore-all-space"),
                ),
                ("c", "Actions", "Create patches", Patch(patch::Op::Create)),
            ]
        }
        'a' => {
            let sw = |a| ToggleOption(MenuOption::Switch('a', a));
            vec![
                ("-i", "Arguments", "Also apply to index", sw("--index")),
                ("-c", "Arguments", "Only apply to index", sw("--cached")),
                ("-3", "Arguments", "Fall back on 3way merge", sw("--3way")),
                ("a", "Actions", "Apply patch", Patch(patch::Op::Apply)),
            ]
        }
        // magit-am: w/a are continue/abort and s skips while applying.
        'w' => {
            let sw = |a| ToggleOption(MenuOption::Switch('w', a));
            vec![
                ("-3", "Arguments", "Fall back on 3way merge", sw("--3way")),
                (
                    "-R",
                    "Arguments",
                    "Reject only failed hunks",
                    sw("--reject"),
                ),
                (
                    "-p",
                    "Arguments",
                    "Remove leading slashes from paths",
                    ReadOption("-p"),
                ),
                (
                    "-c",
                    "Arguments",
                    "Remove text before scissors line",
                    sw("--scissors"),
                ),
                (
                    "-k",
                    "Arguments",
                    "Inhibit removal of email cruft",
                    sw("--keep"),
                ),
                (
                    "-b",
                    "Arguments",
                    "Limit removal of email cruft",
                    sw("--keep-non-patch"),
                ),
                (
                    "-d",
                    "Arguments",
                    "Use author date as committer date",
                    sw("--committer-date-is-author-date"),
                ),
                (
                    "-t",
                    "Arguments",
                    "Use current time as author date",
                    sw("--ignore-date"),
                ),
                (
                    "-S",
                    "Arguments",
                    "Sign using gpg",
                    ReadOption("--gpg-sign="),
                ),
                (
                    "+s",
                    "Arguments",
                    "Add Signed-off-by lines",
                    sw("--signoff"),
                ),
                ("m", "Apply", "maildir", Patch(patch::Op::AmMaildir)),
                (
                    "w",
                    "Apply",
                    "patches / continue",
                    Patch(patch::Op::AmPatches),
                ),
                (
                    "a",
                    "Apply",
                    "plain patch / abort",
                    Patch(patch::Op::AmApply),
                ),
                ("s", "Actions", "Skip", Patch(patch::Op::AmSkip)),
            ]
        }
        'u' => vec![
            ("i", "Subtree actions", "Import", Menu('I')),
            ("e", "Subtree actions", "Export", Menu('E')),
        ],
        'I' => {
            use subtree::Op as U;
            vec![
                ("-P", "Arguments", "Prefix", ReadOption("--prefix=")),
                ("-m", "Arguments", "Message", ReadOption("--message=")),
                (
                    "-s",
                    "Arguments",
                    "Squash",
                    ToggleOption(MenuOption::Switch('I', "--squash")),
                ),
                ("a", "Subtree import actions", "Add", Subtree(U::Add)),
                (
                    "c",
                    "Subtree import actions",
                    "Add commit",
                    Subtree(U::AddCommit),
                ),
                ("m", "Subtree import actions", "Merge", Subtree(U::Merge)),
                ("f", "Subtree import actions", "Pull", Subtree(U::Pull)),
            ]
        }
        'E' => {
            use subtree::Op as U;
            vec![
                ("-P", "Arguments", "Prefix", ReadOption("--prefix=")),
                ("-a", "Arguments", "Annotate", ReadOption("--annotate=")),
                ("-b", "Arguments", "Branch", ReadOption("--branch=")),
                ("-o", "Arguments", "Onto", ReadOption("--onto=")),
                (
                    "-i",
                    "Arguments",
                    "Ignore joins",
                    ToggleOption(MenuOption::Switch('E', "--ignore-joins")),
                ),
                (
                    "-j",
                    "Arguments",
                    "Rejoin",
                    ToggleOption(MenuOption::Switch('E', "--rejoin")),
                ),
                ("p", "Subtree export actions", "Push", Subtree(U::Push)),
                ("s", "Subtree export actions", "Split", Subtree(U::Split)),
            ]
        }
        'S' => {
            let sw = |a| ToggleOption(MenuOption::Switch('S', a));
            vec![
                (
                    "-n",
                    "Arguments",
                    "Sort by number of commits",
                    sw("--numbered"),
                ),
                (
                    "-s",
                    "Arguments",
                    "Show commit count summary only",
                    sw("--summary"),
                ),
                ("-e", "Arguments", "Show email addresses", sw("--email")),
                (
                    "-g",
                    "Arguments",
                    "Group commits by",
                    ReadOption("--group="),
                ),
                ("-f", "Arguments", "Format string", ReadOption("--format=")),
                ("-w", "Arguments", "Linewrap", ReadOption("-w")),
                ("s", "Shortlog", "since", LogOp(log::Op::ShortlogSince)),
                ("r", "Shortlog", "range", LogOp(log::Op::ShortlogRange)),
            ]
        }
        'z' => vec![
            (
                "-u",
                "Arguments",
                "Also save untracked files",
                ToggleOption(MenuOption::StashUntracked),
            ),
            (
                "-a",
                "Arguments",
                "Also save untracked and ignored files",
                ToggleOption(MenuOption::StashAll),
            ),
            ("z", "Stash", "Both", Workflow(workflows::Operation::Stash)),
            ("i", "Stash", "Index", Workflow(StashStaged)),
            ("w", "Stash", "Worktree", Workflow(StashWorktree)),
            ("x", "Stash", "Keeping index", Workflow(StashKeepIndex)),
            ("Z", "Snapshot", "Both", Workflow(SnapshotBoth)),
            ("I", "Snapshot", "Index", Workflow(SnapshotIndex)),
            ("W", "Snapshot", "Worktree", Workflow(SnapshotWorktree)),
            (
                "u",
                "Stash",
                "Both including untracked",
                Workflow(StashUntracked),
            ),
            ("a", "Use", "Apply", StashOp(stash::Op::Apply)),
            ("p", "Use", "Pop", StashOp(stash::Op::Pop)),
            ("k", "Use", "Drop", StashOp(stash::Op::Drop)),
            ("d", "Use", "Drop (Fred alias)", StashOp(stash::Op::Drop)),
            ("l", "Inspect", "List", Stashes),
            ("v", "Inspect", "Show", Diff(diff::Op::ShowStash)),
            ("b", "Transform", "Branch", StashOp(stash::Op::Branch)),
            (
                "B",
                "Transform",
                "Branch here",
                StashOp(stash::Op::BranchHere),
            ),
            (
                "f",
                "Transform",
                "Format patch",
                StashOp(stash::Op::FormatPatch),
            ),
            (
                "C",
                "Transform",
                "Clear all (Fred)",
                StashOp(stash::Op::Clear),
            ),
            ("P", "Stash", "push...", Menu('Q')),
            ("r", "Snapshot", "to wip ref", Wip(wip::Op::Commit)),
        ],
        // magit-file-dispatch: the visited file or blob.
        'F' => {
            use blame::Kind as K;
            use blob::FileOp as O;
            vec![
                ("s", "File actions", "Stage", File(O::Stage)),
                ("u", "File actions", "Unstage", File(O::Unstage)),
                (",x", "File actions", "Untrack", File(O::Untrack)),
                (",r", "File actions", "Rename", File(O::Rename)),
                (",k", "File actions", "Delete", File(O::Delete)),
                (",c", "File actions", "Checkout", File(O::Checkout)),
                ("D", "Inspect", "Diff...", Menu('d')),
                ("d", "Inspect", "Diff", DiffBufferFile),
                ("L", "Log", "Log...", Menu('l')),
                ("l", "Log", "Log", FileLog),
                ("t", "Log", "Trace", TraceDefinition),
                ("M", "Log", "Merged", LogOp(log::Op::Merged)),
                ("B", "Blame", "Blame...", Menu('B')),
                ("b", "Blame", "Blame", Blame(K::Addition)),
                ("r", "Blame", "...removal", Blame(K::Removal)),
                ("f", "Blame", "...reverse", Blame(K::Reverse)),
                ("m", "Blame", "Blame echo", Blame(K::Echo)),
                ("q", "Blame", "Quit blame", BlameQuit),
                ("p", "Navigate", "Prev blob", BlobPrevious),
                ("n", "Navigate", "Next blob", BlobNext),
                ("v", "Navigate", "Goto blob", FindFile),
                ("V", "Navigate", "Goto file", BlobVisitFile),
                ("g", "Navigate", "Goto status", Status),
                // magit-display-repository-buffer: Fred reuses the status buffer.
                ("G", "Navigate", "Goto magit", Status),
                ("c", "More actions", "Commit", Menu('C')),
                ("e", "More actions", "Edit line", EditLineCommit),
            ]
        }
        'B' => vec![
            (
                "-w",
                "Arguments",
                "Ignore whitespace",
                ToggleOption(MenuOption::BlameWhitespace),
            ),
            (
                "-r",
                "Arguments",
                "Do not treat root commits as boundaries",
                ToggleOption(MenuOption::BlameRoot),
            ),
            (
                "-P",
                "Arguments",
                "Follow only first parent",
                ToggleOption(MenuOption::BlameFirstParent),
            ),
            (
                "-M",
                "Arguments",
                "Detect lines moved or copied within a file",
                ToggleOption(MenuOption::BlameMoved),
            ),
            (
                "-C",
                "Arguments",
                "Detect lines moved or copied between files",
                ToggleOption(MenuOption::BlameCopied),
            ),
            (
                "b",
                "Actions",
                "Show commits adding lines",
                Blame(blame::Kind::Addition),
            ),
            (
                "r",
                "Actions",
                "Show commits removing lines",
                Blame(blame::Kind::Removal),
            ),
            (
                "f",
                "Actions",
                "Show last commits that still have lines",
                Blame(blame::Kind::Reverse),
            ),
            ("m", "Actions", "Blame echo", Blame(blame::Kind::Echo)),
            ("q", "Actions", "Quit blaming", BlameQuit),
            ("c", "Refresh", "Cycle style", BlameCycle),
        ],
        'b' => vec![
            ("b", "Checkout", "branch/revision", Branches),
            (
                "l",
                "Checkout",
                "local branch",
                Branch(branch::Op::CheckoutLocal),
            ),
            (
                "c",
                "Checkout",
                "new branch",
                Branch(branch::Op::CreateCheckout),
            ),
            ("s", "Checkout", "new spin-off", Branch(branch::Op::Spinoff)),
            ("n", "Create", "new branch", Branch(branch::Op::Create)),
            ("S", "Create", "new spin-out", Branch(branch::Op::Spinout)),
            ("m", "Do", "rename", Branch(branch::Op::Rename)),
            // evil-collection-magit-popup-changes: X reset, x delete.
            ("X", "Do", "reset", Branch(branch::Op::Reset)),
            ("x", "Do", "delete", Branch(branch::Op::Delete)),
            (
                "o",
                "Checkout",
                "new orphan",
                Configure(configure::Op::Orphan),
            ),
            (
                "w",
                "Checkout",
                "new worktree",
                Action::Worktree(worktree::Op::Checkout),
            ),
            (
                "W",
                "Create",
                "new worktree",
                Action::Worktree(worktree::Op::Branch),
            ),
            ("C", "Do", "configure...", Menu('c')),
            (
                "-m",
                "Arguments",
                "Automatically merge conflicting local modifications",
                ToggleOption(MenuOption::Switch('b', "--merge")),
            ),
            (
                "-r",
                "Arguments",
                "Recurse submodules when checking out an existing branch",
                ToggleOption(MenuOption::Switch('b', "--recurse-submodules")),
            ),
            ("h", "Do", "shelve", Configure(configure::Op::Shelve)),
            ("H", "Do", "unshelve", Configure(configure::Op::Unshelve)),
        ],
        // magit-branch-configure for the current branch; choices cycle.
        'c' => {
            use configure::Op as C;
            vec![
                (
                    "d",
                    "Configure branch",
                    "branch.<branch>.description",
                    Configure(C::Description),
                ),
                (
                    "u",
                    "Configure branch",
                    "branch.<branch>.merge/remote",
                    Configure(C::Upstream),
                ),
                (
                    "r",
                    "Configure branch",
                    "branch.<branch>.rebase",
                    Configure(C::BranchRebase),
                ),
                (
                    "p",
                    "Configure branch",
                    "branch.<branch>.pushRemote",
                    Configure(C::BranchPushRemote),
                ),
                (
                    "R",
                    "Configure repository defaults",
                    "pull.rebase",
                    Configure(C::PullRebase),
                ),
                (
                    "P",
                    "Configure repository defaults",
                    "remote.pushDefault",
                    Configure(C::PushDefault),
                ),
                (
                    "B",
                    "Configure repository defaults",
                    "Update default branch",
                    Branch(branch::Op::UpdateDefault),
                ),
                (
                    "am",
                    "Configure branch creation",
                    "branch.autoSetupMerge",
                    Configure(C::AutoSetupMerge),
                ),
                (
                    "ar",
                    "Configure branch creation",
                    "branch.autoSetupRebase",
                    Configure(C::AutoSetupRebase),
                ),
            ]
        }
        // magit-remote-configure for the current remote.
        'e' => {
            use configure::Op as C;
            vec![
                (
                    "u",
                    "Configure remote",
                    "remote.<remote>.url",
                    Configure(C::RemoteUrl),
                ),
                (
                    "U",
                    "Configure remote",
                    "remote.<remote>.fetch",
                    Configure(C::RemoteFetch),
                ),
                (
                    "s",
                    "Configure remote",
                    "remote.<remote>.pushurl",
                    Configure(C::RemotePushurl),
                ),
                (
                    "S",
                    "Configure remote",
                    "remote.<remote>.push",
                    Configure(C::RemotePush),
                ),
                (
                    "O",
                    "Configure remote",
                    "remote.<remote>.tagOpt",
                    Configure(C::RemoteTagopt),
                ),
                (
                    "h",
                    "Configure remote",
                    "remote.<remote>.followRemoteHEAD",
                    Configure(C::RemoteFollowHead),
                ),
            ]
        }
        't' => vec![
            (
                "-f",
                "Arguments",
                "Force",
                ToggleOption(MenuOption::TagForce),
            ),
            (
                "-e",
                "Arguments",
                "Edit message",
                ToggleOption(MenuOption::TagEdit),
            ),
            (
                "-a",
                "Arguments",
                "Annotate",
                ToggleOption(MenuOption::TagAnnotate),
            ),
            ("-s", "Arguments", "Sign", ToggleOption(MenuOption::TagSign)),
            ("-u", "Arguments", "Sign as", ReadOption("--local-user=")),
            ("t", "Create", "tag", Action::Tag(tag::Op::Create)),
            ("r", "Create", "release", Action::Tag(tag::Op::Release)),
            // evil-collection: x deletes.
            ("x", "Do", "delete", Action::Tag(tag::Op::Delete)),
            ("p", "Do", "prune", Action::Tag(tag::Op::Prune)),
            ("l", "Inspect", "List (Fred)", Tags),
        ],
        'C' => vec![
            (
                "-a",
                "Arguments",
                "Stage all modified and deleted files",
                ToggleOption(MenuOption::CommitAll),
            ),
            (
                "-e",
                "Arguments",
                "Allow empty commit",
                ToggleOption(MenuOption::CommitEmpty),
            ),
            (
                "-n",
                "Arguments",
                "Disable hooks",
                ToggleOption(MenuOption::CommitNoVerify),
            ),
            (
                "-R",
                "Arguments",
                "Claim authorship and reset author date",
                ToggleOption(MenuOption::CommitResetAuthor),
            ),
            (
                "+s",
                "Arguments",
                "Add Signed-off-by trailer",
                ToggleOption(MenuOption::CommitSignoff),
            ),
            (
                "-v",
                "Arguments",
                "Show diff of changes to be committed",
                ToggleOption(MenuOption::Switch('C', "--verbose")),
            ),
            (
                "-A",
                "Arguments",
                "Override the author",
                ReadOption("--author="),
            ),
            (
                "-D",
                "Arguments",
                "Override the author date",
                ReadOption("--date="),
            ),
            (
                "-S",
                "Arguments",
                "Sign using gpg",
                ReadOption("--gpg-sign="),
            ),
            (
                "-C",
                "Arguments",
                "Reuse commit message",
                ReadOption("--reuse-message="),
            ),
            (
                "-c",
                "Arguments",
                "Reedit commit message",
                ReadOption("--reedit-message="),
            ),
            ("a", "Edit HEAD", "Amend", AmendDraft),
            (
                "d",
                "Edit HEAD",
                "Reshelve",
                CommitEdit(commit::Op::Reshelve),
            ),
            (
                "R",
                "Edit and rebase",
                "Reword past",
                Action::Rebase(rebase::Op::RewordCommit),
            ),
            // Fred has no prefix argument: x opens magit-commit-autofixup's
            // transient, as C-u x does upstream.
            ("x", "Spread across commits", "Modified files", Menu('H')),
            (
                "X",
                "Spread across commits",
                "Updated modules",
                CommitEdit(commit::Op::AbsorbModules),
            ),
            ("f", "Edit", "Fixup", CommitEdit(commit::Op::Fixup)),
            ("s", "Edit", "Squash", CommitEdit(commit::Op::Squash)),
            ("A", "Edit", "Alter", CommitEdit(commit::Op::Alter)),
            ("n", "Edit", "Augment", CommitEdit(commit::Op::Augment)),
            ("W", "Edit", "Revise", CommitEdit(commit::Op::Revise)),
            (
                "F",
                "Edit and rebase",
                "Instant fixup",
                CommitEdit(commit::Op::InstantFixup),
            ),
            (
                "S",
                "Edit and rebase",
                "Instant squash",
                CommitEdit(commit::Op::InstantSquash),
            ),
            ("e", "Edit HEAD", "Extend (keep message)", Workflow(Amend)),
            ("w", "Edit HEAD", "Reword (keep tree)", RewordDraft),
            ("c", "Create", "Commit", Commit),
        ],
        'O' => {
            use remote::Op as O;
            vec![
                (
                    "-f",
                    "Arguments for add",
                    "Fetch after add",
                    ToggleOption(MenuOption::RemoteFetch),
                ),
                ("a", "Actions", "Add", Action::Remote(O::Add)),
                ("r", "Actions", "Rename", Action::Remote(O::Rename)),
                // evil-collection: x removes.
                ("x", "Actions", "Remove", Action::Remote(O::Remove)),
                (
                    "p",
                    "Actions",
                    "Prune stale branches",
                    Action::Remote(O::Prune),
                ),
                (
                    "P",
                    "Actions",
                    "Prune stale refspecs",
                    Action::Remote(O::PruneRefspecs),
                ),
                ("C", "Actions", "Configure...", Menu('e')),
                (
                    "du",
                    "Actions",
                    "Update default branch",
                    Branch(branch::Op::UpdateDefault),
                ),
                (
                    "z",
                    "Actions",
                    "Unshallow remote",
                    Configure(configure::Op::Unshallow),
                ),
            ]
        }
        // magit-bisect; while bisecting, B marks bad (resolved when run).
        'G' => {
            use bisect::Op as O;
            vec![
                (
                    "-n",
                    "Arguments",
                    "Don't checkout commits",
                    ToggleOption(MenuOption::BisectNoCheckout),
                ),
                (
                    "-p",
                    "Arguments",
                    "Follow only first parent of a merge",
                    ToggleOption(MenuOption::BisectFirstParent),
                ),
                ("B", "Actions", "Start / bad", Action::Bisect(O::Start)),
                (
                    "s",
                    "Actions",
                    "Start script / run script",
                    Action::Bisect(O::Run),
                ),
                ("g", "Actions (bisecting)", "Good", Action::Bisect(O::Good)),
                ("m", "Actions (bisecting)", "Mark", Action::Bisect(O::Mark)),
                ("k", "Actions (bisecting)", "Skip", Action::Bisect(O::Skip)),
                (
                    "r",
                    "Actions (bisecting)",
                    "Reset",
                    Action::Bisect(O::Reset),
                ),
                (
                    "=o",
                    "Arguments",
                    "Old/good term",
                    ReadOption("--term-old="),
                ),
                ("=n", "Arguments", "New/bad term", ReadOption("--term-new=")),
            ]
        }
        // magit-notes (internal id N; leader key T). While merging notes,
        // c commits and a aborts the merge (resolved when run).
        'N' => {
            use notes::Op as O;
            vec![
                (
                    "c",
                    "Configure local settings",
                    "core.notesRef / commit merge",
                    Action::Notes(O::NotesRefOrCommit),
                ),
                (
                    "d",
                    "Configure local settings",
                    "notes.displayRef",
                    Action::Notes(O::DisplayRef(false)),
                ),
                (
                    "C",
                    "Configure global settings",
                    "core.notesRef",
                    Action::Notes(O::NotesRef(true)),
                ),
                (
                    "D",
                    "Configure global settings",
                    "notes.displayRef",
                    Action::Notes(O::DisplayRef(true)),
                ),
                (
                    "-n",
                    "Arguments for prune",
                    "Dry run",
                    ToggleOption(MenuOption::NotesDryRun),
                ),
                (
                    "-r",
                    "Arguments for edit and remove",
                    "Manipulate ref",
                    ReadOption("--ref="),
                ),
                (
                    "-s",
                    "Arguments for merge",
                    "Merge strategy",
                    CycleOption("--strategy="),
                ),
                ("T", "Actions", "Edit", Action::Notes(O::Edit)),
                ("r", "Actions", "Remove", Action::Notes(O::Remove)),
                ("m", "Actions", "Merge", Action::Notes(O::Merge)),
                ("p", "Actions", "Prune", Action::Notes(O::Prune)),
                (
                    "a",
                    "Actions (merging)",
                    "Abort merge",
                    Action::Notes(O::MergeAbort),
                ),
            ]
        }
        // magit-worktree (internal id Y; leader key Z as in magit-dispatch).
        'Y' => {
            use worktree::Op as O;
            vec![
                ("b", "Create new", "worktree", Action::Worktree(O::Checkout)),
                (
                    "c",
                    "Create new",
                    "branch and worktree",
                    Action::Worktree(O::Branch),
                ),
                ("m", "Commands", "Move worktree", Action::Worktree(O::Move)),
                (
                    "k",
                    "Commands",
                    "Delete worktree",
                    Action::Worktree(O::Delete),
                ),
                (
                    "g",
                    "Commands",
                    "Visit worktree",
                    Action::Worktree(O::Visit),
                ),
            ]
        }
        'X' => {
            use reset::Op as O;
            vec![
                ("b", "Reset", "branch", Branch(branch::Op::Reset)),
                ("f", "Reset", "file", File(blob::FileOp::Checkout)),
                (
                    "m",
                    "Reset this",
                    "mixed    (HEAD and index)",
                    Action::Reset(O::Mixed),
                ),
                (
                    "s",
                    "Reset this",
                    "soft     (HEAD only)",
                    Action::Reset(O::Soft),
                ),
                (
                    "h",
                    "Reset this",
                    "hard     (HEAD, index and worktree)",
                    Action::Reset(O::Hard),
                ),
                (
                    "k",
                    "Reset this",
                    "keep     (HEAD and index, keeping uncommitted)",
                    Action::Reset(O::Keep),
                ),
                (
                    "i",
                    "Reset this",
                    "index    (only)",
                    Action::Reset(O::Index),
                ),
                (
                    "w",
                    "Reset this",
                    "worktree (only)",
                    Action::Reset(O::Worktree),
                ),
            ]
        }
        // magit-merge; while merging, m commits and a aborts (as upstream's
        // in-progress group), resolved when run.
        'M' => {
            use merge::Op as O;
            vec![
                (
                    "-f",
                    "Arguments",
                    "Fast-forward only",
                    ToggleOption(MenuOption::MergeFfOnly),
                ),
                (
                    "-n",
                    "Arguments",
                    "No fast-forward",
                    ToggleOption(MenuOption::MergeNoFf),
                ),
                ("-s", "Arguments", "Strategy", CycleOption("--strategy=")),
                (
                    "m",
                    "Actions",
                    "Merge / commit merge",
                    Action::Merge(O::Plain),
                ),
                (
                    "e",
                    "Actions",
                    "Merge and edit message",
                    Action::Merge(O::EditMsg),
                ),
                (
                    "n",
                    "Actions",
                    "Merge but don't commit",
                    Action::Merge(O::NoCommit),
                ),
                (
                    "a",
                    "Actions",
                    "Absorb / abort merge",
                    Action::Merge(O::Absorb),
                ),
                ("p", "Actions", "Preview merge", Action::Merge(O::Preview)),
                ("s", "Actions", "Squash merge", Action::Merge(O::Squash)),
                ("d", "Actions", "Dissolve", Action::Merge(O::Dissolve)),
                (
                    "-X",
                    "Arguments",
                    "Strategy Option",
                    ReadOption("--strategy-option="),
                ),
                (
                    "-b",
                    "Arguments",
                    "Ignore changes in amount of whitespace",
                    ToggleOption(MenuOption::Switch('M', "-Xignore-space-change")),
                ),
                (
                    "-w",
                    "Arguments",
                    "Ignore whitespace when comparing lines",
                    ToggleOption(MenuOption::Switch('M', "-Xignore-all-space")),
                ),
                (
                    "-A",
                    "Arguments",
                    "Diff algorithm",
                    CycleOption("-Xdiff-algorithm="),
                ),
                (
                    "-S",
                    "Arguments",
                    "Sign using gpg",
                    ReadOption("--gpg-sign="),
                ),
                (
                    "+s",
                    "Arguments",
                    "Add Signed-off-by lines",
                    ToggleOption(MenuOption::Switch('M', "--signoff")),
                ),
            ]
        }
        // magit-rebase; while rebasing, r continues, s skips, e edits the
        // todo list and a aborts (resolved when run).
        'r' => {
            use rebase::Op as O;
            vec![
                (
                    "-k",
                    "Arguments",
                    "Keep empty commits",
                    ToggleOption(MenuOption::RebaseKeepEmpty),
                ),
                (
                    "-r",
                    "Arguments",
                    "Rebase merges",
                    CycleOption("--rebase-merges="),
                ),
                (
                    "-u",
                    "Arguments",
                    "Update branches",
                    ToggleOption(MenuOption::RebaseUpdateRefs),
                ),
                (
                    "-d",
                    "Arguments",
                    "Use author date as committer date",
                    ToggleOption(MenuOption::RebaseAuthorDate),
                ),
                (
                    "-t",
                    "Arguments",
                    "Use current time as author date",
                    ToggleOption(MenuOption::RebaseIgnoreDate),
                ),
                (
                    "-a",
                    "Arguments",
                    "Autosquash",
                    ToggleOption(MenuOption::RebaseAutosquash),
                ),
                (
                    "-A",
                    "Arguments",
                    "Autostash",
                    ToggleOption(MenuOption::RebaseAutostash),
                ),
                (
                    "-i",
                    "Arguments",
                    "Interactive",
                    ToggleOption(MenuOption::RebaseInteractive),
                ),
                (
                    "-h",
                    "Arguments",
                    "Disable hooks",
                    ToggleOption(MenuOption::RebaseNoVerify),
                ),
                (
                    "p",
                    "Rebase onto",
                    "pushRemote",
                    Action::Rebase(O::OntoPushRemote),
                ),
                (
                    "u",
                    "Rebase onto",
                    "@{upstream}",
                    Action::Rebase(O::OntoUpstream),
                ),
                (
                    "e",
                    "Rebase onto",
                    "elsewhere / edit todo",
                    Action::Rebase(O::Elsewhere),
                ),
                (
                    "i",
                    "Rebase",
                    "interactively",
                    Action::Rebase(O::Interactive),
                ),
                ("s", "Rebase", "a subset / skip", Action::Rebase(O::Subset)),
                (
                    "t",
                    "Rebase",
                    "to change dates",
                    Action::CommitEdit(commit::Op::ReshelveSince),
                ),
                (
                    "m",
                    "Rebase",
                    "to modify a commit",
                    Action::Rebase(O::EditCommit),
                ),
                (
                    "w",
                    "Rebase",
                    "to reword a commit",
                    Action::Rebase(O::RewordCommit),
                ),
                (
                    "k",
                    "Rebase",
                    "to remove a commit",
                    Action::Rebase(O::RemoveCommit),
                ),
                (
                    "f",
                    "Rebase",
                    "to autosquash",
                    Action::Rebase(O::Autosquash),
                ),
                (
                    "r",
                    "Actions (rebasing)",
                    "Continue",
                    Action::Rebase(O::Continue),
                ),
                ("a", "Actions (rebasing)", "Abort", Action::Rebase(O::Abort)),
                (
                    "=X",
                    "Arguments",
                    "Diff algorithm",
                    CycleOption("-Xdiff-algorithm="),
                ),
                (
                    "-f",
                    "Arguments",
                    "Force rebase",
                    ToggleOption(MenuOption::Switch('r', "--force-rebase")),
                ),
                (
                    "-x",
                    "Arguments",
                    "Run command after commits",
                    ReadOption("--exec="),
                ),
                (
                    "-S",
                    "Arguments",
                    "Sign using gpg",
                    ReadOption("--gpg-sign="),
                ),
                (
                    "+s",
                    "Arguments",
                    "Add Signed-off-by lines",
                    ToggleOption(MenuOption::Switch('r', "--signoff")),
                ),
            ]
        }
        // magit-cherry-pick; while a sequence runs, A continues, s skips, a aborts.
        'x' => {
            use sequence::Op as O;
            vec![
                ("=s", "Arguments", "Strategy", CycleOption("--strategy=")),
                (
                    "-F",
                    "Arguments",
                    "Attempt fast-forward",
                    ToggleOption(MenuOption::CherryFf),
                ),
                (
                    "-x",
                    "Arguments",
                    "Reference cherry in commit message",
                    ToggleOption(MenuOption::CherryX),
                ),
                (
                    "-e",
                    "Arguments",
                    "Edit commit messages",
                    ToggleOption(MenuOption::CherryEdit),
                ),
                (
                    "A",
                    "Apply here",
                    "Pick / continue",
                    Action::Sequence(O::Pick),
                ),
                (
                    "a",
                    "Apply here",
                    "Apply / abort",
                    Action::Sequence(O::Apply),
                ),
                ("h", "Apply here", "Harvest", Action::Sequence(O::Harvest)),
                (
                    "m",
                    "Apply here",
                    "Squash",
                    Action::Merge(merge::Op::Squash),
                ),
                (
                    "d",
                    "Apply elsewhere",
                    "Donate",
                    Action::Sequence(O::Donate),
                ),
                (
                    "n",
                    "Apply elsewhere",
                    "Spinout",
                    Action::Sequence(O::Spinout),
                ),
                (
                    "s",
                    "Apply elsewhere",
                    "Spinoff / skip",
                    Action::Sequence(O::Spinoff),
                ),
                (
                    "-m",
                    "Arguments",
                    "Replay merge relative to parent",
                    ReadOption("--mainline="),
                ),
                (
                    "-S",
                    "Arguments",
                    "Sign using gpg",
                    ReadOption("--gpg-sign="),
                ),
                (
                    "+s",
                    "Arguments",
                    "Add Signed-off-by lines",
                    ToggleOption(MenuOption::Switch('x', "--signoff")),
                ),
            ]
        }
        // magit-revert; while a sequence runs, V continues, s skips, a aborts.
        'v' => {
            use sequence::Op as O;
            vec![
                (
                    "-e",
                    "Arguments",
                    "Edit commit message",
                    ToggleOption(MenuOption::RevertEdit),
                ),
                (
                    "-E",
                    "Arguments",
                    "Don't edit commit message",
                    ToggleOption(MenuOption::RevertNoEdit),
                ),
                ("=s", "Arguments", "Strategy", CycleOption("--strategy=")),
                // evil-collection: _ (V) reverts and commits, or continues.
                (
                    "_",
                    "Actions",
                    "Revert commit(s) / continue",
                    Action::Sequence(O::Revert),
                ),
                (
                    "v",
                    "Actions",
                    "Revert changes",
                    Action::Sequence(O::RevertNoCommit),
                ),
                ("s", "Sequence", "Skip", Action::Sequence(O::Skip)),
                ("a", "Sequence", "Abort", Action::Sequence(O::Abort)),
                (
                    "-m",
                    "Arguments",
                    "Replay merge relative to parent",
                    ReadOption("--mainline="),
                ),
                (
                    "-S",
                    "Arguments",
                    "Sign using gpg",
                    ReadOption("--gpg-sign="),
                ),
                (
                    "+s",
                    "Arguments",
                    "Add Signed-off-by lines",
                    ToggleOption(MenuOption::Switch('v', "--signoff")),
                ),
            ]
        }
        _ => vec![],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuOption {
    LogFollow,
    StashUntracked,
    StashAll,
    CommitAll,
    CommitEmpty,
    CommitNoVerify,
    CommitResetAuthor,
    CommitSignoff,
    PushForceWithLease,
    PushForce,
    PushNoVerify,
    PushDryRun,
    PushSetUpstream,
    PushTags,
    PushFollowTags,
    FetchPrune,
    FetchTags,
    FetchForce,
    PullFfOnly,
    PullForce,
    DiffIgnoreSpace,
    DiffIgnoreAllSpace,
    DiffFunctionContext,
    DiffRenames,
    DiffNoExt,
    DiffStat,
    DiffSignature,
    RemoteFetch,
    NotesDryRun,
    BisectNoCheckout,
    BisectFirstParent,
    RebaseKeepEmpty,
    RebaseUpdateRefs,
    RebaseAuthorDate,
    RebaseIgnoreDate,
    RebaseAutosquash,
    RebaseAutostash,
    RebaseInteractive,
    RebaseNoVerify,
    CherryFf,
    CherryX,
    CherryEdit,
    RevertEdit,
    RevertNoEdit,
    MergeFfOnly,
    MergeNoFf,
    TagForce,
    TagEdit,
    TagAnnotate,
    TagSign,
    BlameWhitespace,
    BlameRoot,
    BlameFirstParent,
    BlameMoved,
    BlameCopied,
    /// A transient-switch of this menu by its argument.
    Switch(char, &'static str),
    /// A transient-option with fixed choices: argument prefix and selected value.
    Choice(char, &'static str, &'static str),
}
/// Fred cycles a transient-option's choices instead of reading one, then turns it off.
pub fn choices(menu: char, prefix: &str) -> &'static [&'static str] {
    match prefix {
        "--strategy=" if menu == 'N' => &["manual", "ours", "theirs", "union", "cat_sort_uniq"],
        "--rebase=" => &["true", "merges", "interactive", "false"],
        "--diff-algorithm=" => &["default", "minimal", "patience", "histogram"],
        "--diff-merges=" => &["off", "first-parent", "combined", "dense-combined"],
        "--ignore-submodules=" => &["none", "untracked", "dirty", "all"],
        "--strategy=" => &["resolve", "recursive", "octopus", "ours", "subtree"],
        "--rebase-merges=" => &["no-rebase-cousins", "rebase-cousins"],
        "--thread=" => &["deep", "shallow"],
        "-Xdiff-algorithm=" => &["default", "minimal", "patience", "histogram"],
        "--color-moved=" => &["default", "plain", "blocks", "zebra", "dimmed-zebra"],
        "--color-moved-ws=" => &[
            "no",
            "ignore-space-at-eol",
            "ignore-space-change",
            "ignore-all-space",
            "allow-indentation-change",
        ],
        "--sort=" => &[
            "-committerdate",
            "-authordate",
            "committerdate",
            "authordate",
        ],
        "--cover-from-description=" => &["message", "subject", "auto", "none"],
        // magit-log:--*-order.
        "--" if menu == 'l' => &["topo-order", "author-date-order", "date-order"],
        _ => &[],
    }
}
impl MenuOption {
    pub fn menu(self) -> char {
        use MenuOption::*;
        match self {
            PushForceWithLease | PushForce | PushNoVerify | PushDryRun | PushSetUpstream
            | PushTags | PushFollowTags => 'p',
            FetchPrune | FetchTags | FetchForce => 'f',
            MergeFfOnly | MergeNoFf => 'M',
            RemoteFetch => 'O',
            NotesDryRun => 'N',
            BisectNoCheckout | BisectFirstParent => 'G',
            CherryFf | CherryX | CherryEdit => 'x',
            RebaseKeepEmpty | RebaseUpdateRefs | RebaseAuthorDate | RebaseIgnoreDate
            | RebaseAutosquash | RebaseAutostash | RebaseInteractive | RebaseNoVerify => 'r',
            RevertEdit | RevertNoEdit => 'v',
            PullFfOnly | PullForce => 'P',
            Choice(menu, ..) | Switch(menu, _) => menu,
            DiffIgnoreSpace | DiffIgnoreAllSpace | DiffFunctionContext | DiffRenames
            | DiffNoExt | DiffStat | DiffSignature => 'd',
            BlameWhitespace | BlameRoot | BlameFirstParent | BlameMoved | BlameCopied => 'B',
            TagForce | TagEdit | TagAnnotate | TagSign => 't',
            Self::LogFollow => 'l',
            Self::StashUntracked | Self::StashAll => 'z',
            _ => 'C',
        }
    }
    pub fn argument(self) -> String {
        if let Self::Choice(_, prefix, value) = self {
            return format!("{prefix}{value}");
        }
        if let Self::Switch(_, argument) = self {
            return argument.into();
        }
        match self {
            Self::LogFollow => "--follow",
            Self::StashUntracked => "--include-untracked",
            Self::StashAll => "--all",
            Self::CommitAll => "--all",
            Self::CommitEmpty => "--allow-empty",
            Self::CommitNoVerify => "--no-verify",
            Self::CommitResetAuthor => "--reset-author",
            Self::CommitSignoff => "--signoff",
            Self::PushForceWithLease => "--force-with-lease",
            Self::PushForce | Self::FetchForce | Self::PullForce => "--force",
            Self::PushNoVerify => "--no-verify",
            Self::PushDryRun => "--dry-run",
            Self::PushSetUpstream => "--set-upstream",
            Self::PushTags | Self::FetchTags => "--tags",
            Self::PushFollowTags => "--follow-tags",
            Self::FetchPrune => "--prune",
            Self::PullFfOnly => "--ff-only",
            Self::DiffIgnoreSpace => "--ignore-space-change",
            Self::DiffIgnoreAllSpace => "--ignore-all-space",
            Self::DiffFunctionContext => "--function-context",
            Self::DiffRenames => "-M",
            Self::DiffNoExt => "--no-ext-diff",
            Self::DiffStat => "--stat",
            Self::DiffSignature => "--show-signature",
            Self::RemoteFetch => "-f",
            Self::NotesDryRun => "--dry-run",
            Self::BisectNoCheckout => "--no-checkout",
            Self::BisectFirstParent => "--first-parent",
            Self::RebaseKeepEmpty => "--keep-empty",
            Self::RebaseUpdateRefs => "--update-refs",
            Self::RebaseAuthorDate => "--committer-date-is-author-date",
            Self::RebaseIgnoreDate => "--ignore-date",
            Self::RebaseAutosquash => "--autosquash",
            Self::RebaseAutostash => "--autostash",
            Self::RebaseInteractive => "--interactive",
            Self::RebaseNoVerify => "--no-verify",
            Self::CherryFf => "--ff",
            Self::CherryX => "-x",
            Self::CherryEdit | Self::RevertEdit => "--edit",
            Self::RevertNoEdit => "--no-edit",
            Self::MergeFfOnly => "--ff-only",
            Self::MergeNoFf => "--no-ff",
            Self::TagForce => "--force",
            Self::TagEdit => "--edit",
            Self::TagAnnotate => "--annotate",
            Self::TagSign => "--sign",
            Self::BlameWhitespace => "-w",
            Self::BlameRoot => "--root",
            Self::BlameFirstParent => "--first-parent",
            Self::BlameMoved => "-M",
            Self::BlameCopied => "-C",
            Self::Choice(..) | Self::Switch(..) => unreachable!(),
        }
        .into()
    }
}
/// Menus that share another menu's arguments (magit-diff-refresh uses magit-diff's).
/// Effective transient level of a specific suffix (per-suffix override, else upstream default).
pub fn suffix_level(ed: &Editor, menu: char, key: &str) -> u8 {
    ed.magit_suffix_levels
        .get(&(menu, key.to_owned()))
        .copied()
        .or_else(|| saved_suffix_level(menu, key))
        .unwrap_or_else(|| {
            levels::LEVELS
                .iter()
                .find(|(m, k, _)| *m == menu && *k == key)
                .map_or(4, |x| x.2)
        })
}
/// transient--use-level-p: the entries a menu shows and binds at its level
/// (upstream's suffix levels; level 0 is never available).
pub fn shown_entries(
    ed: &Editor,
    menu: char,
) -> Vec<(&'static str, &'static str, &'static str, Action)> {
    let level = menu_level(ed, menu);
    let in_refs = ed.magit.as_ref().is_some_and(|v| v.kind_is_refs());
    let in_log = ed
        .magit
        .as_ref()
        .is_some_and(|v| matches!(v.kind, Kind::Log(..) | Kind::FileLog(..)));
    menu_entries(menu)
        .into_iter()
        .filter(|e| {
            if menu == 'L' && e.0 == "v" && !in_refs {
                return false;
            }
            if menu == 'R' && e.0 == "x" && !in_log {
                return false;
            }
            if ed.magit_net_hidden.contains(&(menu, e.0)) {
                return false;
            }
            if menu == 'b'
                && e.1 == "Configure branch"
                && ed.magit_branch_scope_ready
                && ed.magit_branch_scope.is_none()
            {
                return false;
            }
            if menu == 'O'
                && e.1 == "Configure remote"
                && ed.magit_remote_scope_ready
                && ed.magit_remote_scope.is_none()
            {
                return false;
            }
            let l = suffix_level(ed, menu, e.0);
            l >= 1 && l <= level
        })
        .collect()
}
/// Record a transient argument set in per-menu history.
fn record_transient_history(ed: &mut Editor, menu: char, args: Vec<String>) {
    let hist = ed.magit_history.entry(menu).or_default();
    if hist.last() != Some(&args) {
        hist.push(args);
        if hist.len() > 32 {
            hist.remove(0);
        }
    }
}
/// Step backward (`prev == true`) or forward through a menu's argument history.
fn transient_history_step(ed: &mut Editor, menu: char, prev: bool) {
    let am = arg_menu(menu);
    let len = ed.magit_history.get(&am).map_or(0, Vec::len);
    if len == 0 {
        ed.set_msg("No transient history for this menu");
        return;
    }
    let next = match (prev, ed.magit_history_pos.clone()) {
        (true, None) => {
            let cur = menu_arguments(ed, am);
            Some((len - 1, cur))
        }
        (true, Some((0, saved))) => {
            ed.set_msg("Beginning of history");
            Some((0, saved))
        }
        (true, Some((i, saved))) => Some((i - 1, saved)),
        (false, None) => {
            ed.set_msg("End of history");
            return;
        }
        (false, Some((i, saved))) if i + 1 >= len => {
            ed.magit_history_pos = None;
            set_menu_arguments(ed, am, &saved);
            crate::pick::magit_menu(ed, menu);
            return;
        }
        (false, Some((i, saved))) => Some((i + 1, saved)),
    };
    if let Some((idx, saved)) = next {
        let args = ed.magit_history[&am][idx].clone();
        ed.magit_history_pos = Some((idx, saved));
        set_menu_arguments(ed, am, &args);
        crate::pick::magit_menu(ed, menu);
    }
}
/// A menu's transient level: set with C-x l (and saved), else 4.
pub fn menu_level(ed: &Editor, menu: char) -> u8 {
    ed.magit_levels
        .get(&menu)
        .copied()
        .or_else(|| saved_level(menu))
        .unwrap_or(4)
}
/// transient-levels-file: "menu<TAB>level" and "menu<TAB>suffix<TAB>level" lines.
fn levels_file() -> PathBuf {
    crate::swap::swap_dir().with_file_name("transient-levels")
}
fn saved_level(menu: char) -> Option<u8> {
    // Tests share a process: a level one sets must not reach another.
    if cfg!(test) {
        return None;
    }
    std::fs::read_to_string(levels_file())
        .ok()?
        .lines()
        .find_map(|l| {
            let parts: Vec<&str> = l.split('\t').collect();
            (parts.len() == 2 && parts[0] == menu.to_string())
                .then(|| parts[1].trim().parse().ok())?
        })
}
fn saved_suffix_level(menu: char, key: &str) -> Option<u8> {
    if cfg!(test) {
        return None;
    }
    std::fs::read_to_string(levels_file())
        .ok()?
        .lines()
        .find_map(|l| {
            let parts: Vec<&str> = l.split('\t').collect();
            (parts.len() == 3 && parts[0] == menu.to_string() && parts[1] == key)
                .then(|| parts[2].trim().parse().ok())?
        })
}
fn save_level(menu: char, suffix: Option<&str>, level: u8) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    let file = levels_file();
    let m = menu.to_string();
    let mut lines: Vec<String> = std::fs::read_to_string(&file)
        .unwrap_or_default()
        .lines()
        .filter(|l| {
            let parts: Vec<&str> = l.split('\t').collect();
            match suffix {
                None => !(parts.len() == 2 && parts[0] == m),
                Some(k) => !(parts.len() == 3 && parts[0] == m && parts[1] == k),
            }
        })
        .map(str::to_owned)
        .collect();
    match suffix {
        None => lines.push(format!("{menu}\t{level}")),
        Some(k) => lines.push(format!("{menu}\t{k}\t{level}")),
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&file, lines.join("\n") + "\n").map_err(|e| format!("{}: {e}", file.display()))
}
/// A prefix's :value, the arguments a fresh invocation starts with.
pub fn default_arguments(menu: char) -> Vec<String> {
    let args: &[&str] = match menu {
        // magit-log-arguments' default.
        'l' => &["-n256", "--graph", "--decorate"],
        // magit-diff-mode's default arguments.
        'd' => &["--stat", "--no-ext-diff"],
        'C' => &["--verbose"],
        'Z' => &["--verbose", "--jobs=4"],
        // magit-commit-absorb and magit-commit-autofixup.
        'A' => &["--verbose"],
        'H' => &["-vv"],
        'w' => &["--3way"],
        'S' => &["--numbered", "--summary"],
        'r' => &["--autostash"],
        'x' => &["--ff"],
        'v' => &["--edit"],
        'O' => &["-f"],
        'B' => &["-w"],
        _ => &[],
    };
    args.iter().map(|a| a.to_string()).collect()
}
/// transient-values-file: arguments saved with C-x C-s, a line per menu
/// (menu id, then its arguments, tab-separated).
fn values_file() -> PathBuf {
    if cfg!(test) {
        return std::env::temp_dir().join(format!("fred-transient-values-{}", std::process::id()));
    }
    crate::swap::swap_dir().with_file_name("transient-values")
}
fn saved_values(menu: char) -> Option<Vec<String>> {
    let text = std::fs::read_to_string(values_file()).ok()?;
    text.lines().find_map(|l| {
        let mut f = l.split('\t');
        (f.next()? == menu.to_string()).then(|| f.map(str::to_owned).collect())
    })
}
fn save_values(menu: char, args: &[String]) -> Result<(), String> {
    if args.iter().any(|a| a.contains(['\t', '\n'])) {
        return Err("Cannot save arguments containing tabs or newlines".into());
    }
    let file = values_file();
    let old = std::fs::read_to_string(&file).unwrap_or_default();
    let mut lines: Vec<String> = old
        .lines()
        .filter(|l| l.split('\t').next() != Some(&menu.to_string()))
        .map(str::to_owned)
        .collect();
    lines.push(
        std::iter::once(menu.to_string())
            .chain(args.iter().cloned())
            .collect::<Vec<_>>()
            .join("\t"),
    );
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&file, lines.join("\n") + "\n").map_err(|e| format!("{}: {e}", file.display()))
}
pub fn arg_menu(menu: char) -> char {
    match menu {
        'D' => 'd',
        // magit-log-refresh shares magit-log's arguments.
        'R' => 'l',
        m => m,
    }
}
pub fn current_choice(ed: &Editor, menu: char, prefix: &str) -> Option<&'static str> {
    ed.magit_options.iter().find_map(|o| match o {
        MenuOption::Choice(m, p, v) if *m == menu && *p == prefix => Some(*v),
        _ => None,
    })
}
fn cycle_choice(ed: &mut Editor, menu: char, prefix: &'static str) {
    let all = choices(menu, prefix);
    let next = match current_choice(ed, menu, prefix) {
        None => all.first(),
        Some(v) => all.iter().skip_while(|c| **c != v).nth(1),
    };
    ed.magit_options
        .retain(|o| !matches!(o, MenuOption::Choice(m, p, _) if *m == menu && *p == prefix));
    if let Some(next) = next {
        ed.magit_options
            .insert(MenuOption::Choice(menu, prefix, next));
    }
}
/// Arguments for `menu`: if the menu has been opened/edited in this buffer,
/// return its active `menu_arguments`; otherwise seed from `saved_or_default_arguments`
/// so direct `:Magit` suffixes and direct keys (`a`, `-`) honor transient `:value` defaults.
pub fn effective_menu_arguments(ed: &Editor, menu: char) -> Vec<String> {
    let am = arg_menu(menu);
    if ed.magit_menus_init.contains(&am) {
        menu_arguments(ed, am)
    } else {
        let cur = menu_arguments(ed, am);
        if cur.is_empty() {
            saved_or_default_arguments(ed, am)
        } else {
            cur
        }
    }
}

/// Reset unsaved one-shot arguments for `menu` back to its session-set/saved/default values.
pub fn reset_menu_oneshot(ed: &mut Editor, menu: char) {
    let am = arg_menu(menu);
    ed.magit_menus_init.remove(&am);
    let saved = saved_or_default_arguments(ed, am);
    set_menu_arguments(ed, am, &saved);
}

pub fn menu_arguments(ed: &Editor, menu: char) -> Vec<String> {
    let mut args: Vec<_> = ed
        .magit_options
        .iter()
        .filter(|option| option.menu() == menu)
        .map(|option| option.argument())
        .chain(
            ed.magit_values
                .iter()
                .filter(|((m, _), _)| *m == menu)
                .flat_map(|((_, prefix), value)| {
                    if *prefix == "--push-option=" {
                        value
                            .split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(|s| format!("{prefix}{s}"))
                            .collect::<Vec<_>>()
                    } else {
                        vec![format!("{prefix}{value}")]
                    }
                }),
        )
        .collect();
    args.sort();
    args
}

/// The commit menu's arguments for drafts and commands: -C/-c only apply to
/// a new commit (magit-commit-create), where they are read separately.
pub fn commit_arguments(ed: &Editor) -> Vec<String> {
    menu_arguments(ed, 'C')
        .into_iter()
        .filter(|a| !a.starts_with("--reuse-message=") && !a.starts_with("--reedit-message="))
        .collect()
}
/// Make a menu's displayed switches and choices match explicit arguments.
pub fn set_menu_arguments(ed: &mut Editor, menu: char, args: &[String]) {
    ed.magit_options.retain(|option| option.menu() != menu);
    ed.magit_values.retain(|(m, _), _| *m != menu);
    for (_, _, _, action) in menu_entries(menu) {
        match action {
            Action::ReadOption(prefix) => {
                if prefix == "--push-option=" {
                    let vals: Vec<&str> =
                        args.iter().filter_map(|a| a.strip_prefix(prefix)).collect();
                    if !vals.is_empty() {
                        ed.magit_values.insert((menu, prefix), vals.join(","));
                    }
                } else if let Some(value) = args.iter().find_map(|a| a.strip_prefix(prefix)) {
                    ed.magit_values.insert((menu, prefix), value.to_owned());
                }
            }
            Action::ToggleOption(option) if args.contains(&option.argument()) => {
                ed.magit_options.insert(option);
            }
            Action::CycleOption(prefix) => {
                if let Some(value) = choices(menu, prefix)
                    .iter()
                    .find(|v| args.contains(&format!("{prefix}{v}")))
                {
                    ed.magit_options
                        .insert(MenuOption::Choice(menu, prefix, value));
                }
            }
            _ => (),
        }
    }
}
/// A draft's execution arguments are also its displayed transient state.
pub fn sync_commit_options(ed: &mut Editor) {
    let args = ed.commit_args.clone();
    set_menu_arguments(ed, 'C', &args);
}
