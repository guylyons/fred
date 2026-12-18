//! Editor state and key routing.

use crate::buffer::{Buffer, Edit};
use crate::complete::index::WordIndex;
use crate::complete::{self, Popup};
use crate::ex::{self, ExEffect, ExState};
use crate::key::{Key, KeyCode};
use crate::options::Opt;
use crate::search;
use crate::text;
use crate::undo::Undo;
use crate::vim;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    pub line: usize,
    /// Byte offset into the line, always on a grapheme boundary.
    pub byte: usize,
    /// Screen column that j/k try to keep (`usize::MAX` = end of line).
    pub want_col: usize,
}

impl Cursor {
    pub fn pos(&self) -> (usize, usize) {
        (self.line, self.byte)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Insert,
    VisualLine {
        anchor: usize,
    },
    /// Charwise Visual (`v`): `anchor` is the (line, byte) it started at.
    Visual {
        anchor: (usize, usize),
    },
    Command(CmdLine),
    /// File or grep picker (`Space p`, `Space g`).
    Pick(Box<crate::pick::Picker>),
}

/// The `:`, `/` or `?` line being typed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CmdLine {
    pub kind: char,
    /// Shown before the text in place of `kind` (dired's questions).
    pub prompt: String,
    pub text: String,
    /// Byte offset of the cursor in `text`.
    pub cursor: usize,
    hist: Option<usize>,
    stash: String,
    /// Tab completion in progress: candidates, current index, text before Tab.
    pub(crate) comp: Option<(Vec<String>, usize, String)>,
    /// CTRL-R ('r', or 'R' after CTRL-R CTRL-R) or CTRL-V ('v') waiting
    /// for its key.
    pending: Option<char>,
    /// CTRL-V's code so far.
    literal: Option<vim::insert::Literal>,
    /// Cmd-A selected the whole text: typing, Backspace or Delete replaces
    /// it; any other key just drops the selection.
    pub all: bool,
}

impl CmdLine {
    /// Keys that edit the text: typing, Backspace, Delete, Ctrl-W, Ctrl-U,
    /// and cursor movement.
    pub fn edit(&mut self, k: Key) {
        if std::mem::take(&mut self.all) {
            match k.code {
                KeyCode::Backspace | KeyCode::Delete => return self.clear(),
                KeyCode::Char(_) if !k.ctrl && !k.alt => self.clear(),
                _ => {}
            }
        }
        match k.code {
            KeyCode::Backspace if self.cursor > 0 => {
                let p = prev_char(&self.text, self.cursor);
                self.text.replace_range(p..self.cursor, "");
                self.cursor = p;
            }
            KeyCode::Delete if self.cursor < self.text.len() => {
                let n = next_char(&self.text, self.cursor);
                self.text.replace_range(self.cursor..n, "");
            }
            // With Shift or CTRL: a WORD at a time.
            KeyCode::Left if k.shift || k.ctrl => {
                let before = self.text[..self.cursor].trim_end_matches(' ');
                self.cursor = before.rfind(' ').map_or(0, |i| i + 1);
            }
            KeyCode::Right if k.shift || k.ctrl => {
                let rest = &self.text[self.cursor..];
                let word = rest.find(' ').unwrap_or(rest.len());
                let gap = rest[word..].len() - rest[word..].trim_start_matches(' ').len();
                self.cursor += word + gap;
            }
            KeyCode::Left => self.cursor = prev_char(&self.text, self.cursor),
            KeyCode::Right => self.cursor = next_char(&self.text, self.cursor),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.text.len(),
            KeyCode::Char('u') if k.ctrl => {
                self.text.replace_range(..self.cursor, "");
                self.cursor = 0;
            }
            KeyCode::Char('w') if k.ctrl => {
                let start = text::word_start_before(&self.text, self.cursor);
                self.text.replace_range(start..self.cursor, "");
                self.cursor = start;
            }
            KeyCode::Char(c) if !k.ctrl && !k.alt => {
                self.text.insert(self.cursor, c);
                self.cursor += c.len_utf8();
            }
            _ => {}
        }
    }

    fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Register {
    pub text: String,
    pub linewise: bool,
    /// From a Visual-block selection: its lines are a rectangle.
    pub block: bool,
}

pub struct Editor {
    pub buf: Buffer,
    pub undo: Undo,
    pub cur: Cursor,
    pub mode: Mode,
    pub reg: Register,
    /// The other registers and the macro recorder.
    pub regs: vim::register::Registers,
    /// Key mappings (`:map`), and this buffer's own (`<buffer>`).
    pub maps: vim::mappings::Maps,
    pub buf_maps: vim::mappings::Maps,
    pub marks: HashMap<char, usize>,
    /// The byte column of each mark in `marks`.
    pub mark_cols: HashMap<char, usize>,
    pub last_pat: Option<String>,
    /// The last `:substitute` (for `:&`, `&`, `g&`).
    pub last_sub: crate::ex::cmd::LastSub,
    pub last_search_fwd: bool,
    /// Status-row message and whether it is an error.
    pub msg: Option<(String, bool)>,
    /// The chat's `claude::working`, whichever buffer it is, for the status bar.
    pub claude_working: Option<String>,
    pub path: Option<PathBuf>,
    pub readonly: bool,
    /// This buffer lists a directory (see `dired`).
    pub dired: Option<Box<crate::dired::Dired>>,
    /// `:draw` is on: the mouse draws in this buffer (see `draw`).
    pub draw: Option<Box<crate::draw::Draw>>,
    /// This buffer lists another's matching lines (see `occur`).
    pub occur: Option<Box<crate::occur::Occur>>,
    /// This buffer is a chat with Claude Code (see `claude`).
    pub claude: Option<Box<crate::claude::Chat>>,
    /// This buffer is a terminal (`:terminal`, see `term`); Insert mode
    /// in it is terminal mode, where keys go to the shell.
    pub term: Option<Box<std::cell::RefCell<crate::term::Ghost>>>,
    pub magit: Option<Box<crate::magit::View>>,
    /// Hidden line ranges (Org visibility).
    pub folds: crate::fold::Folds,
    /// Vim's folds, for a buffer [`Editor::has_code_folds`]: their closed
    /// lines are `folds`' hidden ranges.
    pub code_folds: crate::fold::CodeFolds,
    /// The cursor waits on a closed fold's first line: that line, where the
    /// cursor was inside the fold (line, byte), and the buffer's version.
    /// Opening the fold puts it back, as Vim keeps the cursor in the fold.
    pub fold_cur: Option<(usize, (usize, usize), u64)>,
    /// Text was typed since the folds were last computed.
    pub fold_typed: bool,
    /// Org-mode state when this buffer visits an Org file.
    pub org: Option<Box<crate::org::Org>>,
    /// A generated Org buffer (agenda and other views).
    pub org_view: Option<Box<crate::org::View>>,
    /// An Org prompt or menu's continuation.
    pub org_then: Option<crate::org::Then>,
    pub org_require_match: bool,
    /// The open Org menu's entries (keys, label) and keys typed so far.
    pub org_menu: Vec<(String, String)>,
    pub org_menu_typed: String,
    /// An Org key sequence in progress (`C-c C-x`).
    pub org_keys: Vec<Key>,
    /// `zz`: the next draw puts the cursor line in the middle of the window.
    pub recenter: std::cell::Cell<bool>,
    /// A scroll command wants this line at the top of the window.
    pub view_req: std::cell::Cell<Option<usize>>,
    /// The selection as the last draw showed it: (text row, column, width)
    /// in the window, for the GUI to draw instead of reversed cells.
    pub drawn_sel: std::cell::RefCell<Vec<(u16, u16, u16)>>,
    /// The prefix argument for the next Org command (`Space u`).
    pub org_arg: crate::org::Prefix,
    /// The active region (Visual-line selection) for an Org command.
    pub org_region: Option<(usize, usize)>,
    /// A special Org buffer's name (`*Org Note*`), its C-c C-c action
    /// and the buffer to return to.
    pub org_buffer_name: Option<String>,
    pub org_finish: Option<crate::org::FinishSlot>,
    pub org_return: Option<usize>,
    /// A path that only decides syntax highlighting (Org source edit buffers).
    pub syntax_path: Option<PathBuf>,
    /// The key Enter answers in the open Org menu (fast selection's RET).
    pub org_menu_enter: Option<String>,
    pub magit_input_generation: u64,
    pub magit_options: std::collections::HashSet<crate::magit::MenuOption>,
    /// Free-form transient-option values by (menu, argument prefix).
    pub magit_values: std::collections::BTreeMap<(char, &'static str), String>,
    /// Menus whose arguments have been initialized via `open_menu` in this buffer.
    pub magit_menus_init: std::collections::HashSet<char>,
    /// Commit OIDs captured from a Visual selection in a Magit Log buffer (newest-first)
    /// when opening `magit-cherry-pick` (`A`), `magit-revert` (`_`), or direct `a`.
    pub magit_visual_commits: Option<Vec<String>>,
    /// Source-file line range captured from Visual mode when invoking `Space m` (`magit-log-buffer-file`).
    pub magit_visual_lines: Option<(usize, usize)>,
    /// Branch names captured from Visual mode in a Refs buffer for multi-branch delete (`x` / `b x`).
    pub magit_visual_branches: Option<Vec<String>>,
    /// Tag names captured from Visual mode in a Refs/Tags buffer for multi-tag delete (`x` / `t x`).
    pub magit_visual_tags: Option<Vec<String>>,
    /// Universal prefix-arg count (`C-u` inside Magit menus, or `:Magit!`): 0=none, 1=C-u, 2=C-u C-u.
    pub magit_prefix: u8,
    /// Active branch scope for `magit-branch` (`b`) / `magit-branch-configure` (`c`).
    /// `None` on detached HEAD until a branch scope is chosen.
    pub magit_branch_scope: Option<String>,
    /// True once `magit_branch_scope` has been seeded for the currently open menu.
    pub magit_branch_scope_ready: bool,
    /// Active remote scope for `magit-remote` (`O`) / `magit-remote-configure` (`e`).
    pub magit_remote_scope: Option<String>,
    /// True once `magit_remote_scope` has been seeded for the currently open menu.
    pub magit_remote_scope_ready: bool,
    /// Live Git config display annotations for `(menu, key)` in configure menus (`b`/`c`/`O`/`e`/`P`).
    pub magit_config_labels: std::collections::HashMap<(char, &'static str), String>,
    /// Dynamic suffix descriptions / group headings for network menus (`f`/`P`/`p`).
    pub magit_net_desc: std::collections::HashMap<(char, &'static str), String>,
    /// Contextually hidden suffixes in network menus (`f`/`P`/`p`/`O`) (e.g. detached HEAD).
    pub magit_net_hidden: std::collections::HashSet<(char, &'static str)>,
    /// Menu to keep open (`:transient t`) after a variable infix finishes in `Session`.
    pub magit_reopen_menu: Option<char>,
    /// Menu levels set with C-x l (transient-set-level).
    pub magit_levels: std::collections::HashMap<char, u8>,
    /// Per-suffix levels set with C-x l <suffix> (transient-set-level).
    pub magit_suffix_levels: std::collections::HashMap<(char, String), u8>,
    /// Menu arguments set with C-x s (transient-set), for this session.
    pub magit_set: std::collections::HashMap<char, Vec<String>>,
    /// Per-menu argument history (transient-history: C-x p / C-x n / M-p / M-n).
    pub magit_history: std::collections::HashMap<char, Vec<Vec<String>>>,
    /// Current position while cycling transient history in the open menu.
    pub magit_history_pos: Option<(usize, Vec<String>)>,
    /// One-shot suffix help mode in the open menu (C-h).
    pub magit_menu_help: bool,
    /// magit-blame-mode on this file buffer.
    pub blame: Option<crate::magit::blame::Blame>,
    /// magit-blob-mode: this buffer shows REV:FILE.
    pub blob: Option<crate::magit::blob::Blob>,
    /// git-rebase-mode: this buffer is an interactive rebase's todo list.
    pub rebase_todo: Option<crate::magit::rebase::Plan>,
    /// evil-collection-magit-toggle-text-mode: todo keys off, plain Vim on.
    pub rebase_text: bool,
    pub commit_args: Vec<String>,
    /// git-commit-prev-message position and the draft text it replaced.
    pub commit_history: Option<(usize, String)>,
    /// git-commit-search-message-backward/forward last search substring.
    pub commit_search_last: Option<String>,
    pub magit_menu: Option<char>,
    /// True only when `open_menu` just opened a fresh transient menu (so
    /// `Session` may seed buffer arguments without clobbering `ReadOption` / `C-x l`).
    pub magit_menu_fresh: bool,
    pub magit_prompt: Option<crate::magit::Prompt>,
    /// magit-revision-stack: (commit, repository toplevel), newest last.
    pub revision_stack: Vec<(String, std::path::PathBuf)>,
    pub commit_mode: crate::magit::CommitMode,
    pub commit_repo: Option<crate::magit::repo::Repo>,
    /// True only when attached by `global-git-commit-mode` to an external Git-owned
    /// message file (so `C-c C-k` exits with status 1 instead of closing an ordinary file).
    pub commit_external: bool,
    /// Cached `core.commentChar` for `git-commit-mode` rendering (default `'#'`).
    pub commit_comment_char: char,
    /// File operation requested by an ex command, performed by the app.
    pub pending_effect: Option<ExEffect>,
    pub win_height: usize,
    pub(crate) viewport: Option<crate::zap::Viewport>,
    pub(crate) zap: Option<crate::zap::Zap>,
    /// Option values (`:set`); see `crate::options`.
    pub opts: crate::options::Options,
    /// Undo state of the text as last saved; `u64::MAX` = never matches.
    pub saved_state: u64,
    pub(crate) vim: vim::State,
    /// Completion menu (Insert mode).
    pub popup: Option<Popup>,
    /// `:explain`: Claude's explanation of these lines, shown over them
    /// until Esc or a click outside it (or on its ✕).
    pub explain: Option<(ex::addr::Range, String)>,
    /// The right-click menu, while it is open.
    pub menu: Option<crate::menu::Menu>,
    /// Words from nearby files, for completion.
    pub nearby: crate::complete::nearby::Nearby,
    pub(crate) word_index: WordIndex,
    /// Lines changed against git's staging area.
    pub git: crate::git::Gutter,
    /// The project the pickers search; outlives `:e`.
    pub project: Arc<crate::pick::Project>,
    cmd_history: Vec<String>,
    /// Answers given to each Magit prompt, newest last (by prompt text).
    prompt_history: std::collections::HashMap<String, Vec<String>>,
    search_history: Vec<String>,
}

impl Editor {
    pub fn new(buf: Buffer) -> Editor {
        let mut ed = Editor {
            buf,
            undo: Undo::default(),
            cur: Cursor::default(),
            mode: Mode::Normal,
            reg: Register::default(),
            regs: Default::default(),
            maps: Default::default(),
            buf_maps: Default::default(),
            marks: HashMap::new(),
            mark_cols: HashMap::new(),
            last_pat: None,
            last_sub: Default::default(),
            last_search_fwd: true,
            msg: None,
            claude_working: None,
            path: None,
            readonly: false,
            dired: None,
            draw: None,
            occur: None,
            claude: None,
            term: None,
            magit: None,
            folds: crate::fold::Folds::default(),
            code_folds: crate::fold::CodeFolds::default(),
            fold_cur: None,
            fold_typed: false,
            org: None,
            org_view: None,
            org_then: None,
            org_require_match: false,
            org_menu: vec![],
            org_menu_typed: String::new(),
            org_keys: vec![],
            recenter: Default::default(),
            view_req: Default::default(),
            drawn_sel: Default::default(),
            org_arg: crate::org::Prefix::None,
            org_region: None,
            org_buffer_name: None,
            org_finish: None,
            org_return: None,
            org_menu_enter: None,
            syntax_path: None,
            magit_input_generation: 0,
            magit_options: std::collections::HashSet::new(),
            magit_values: std::collections::BTreeMap::new(),
            magit_menus_init: std::collections::HashSet::new(),
            magit_visual_commits: None,
            magit_visual_lines: None,
            magit_visual_branches: None,
            magit_visual_tags: None,
            magit_prefix: 0,
            magit_branch_scope: None,
            magit_branch_scope_ready: false,
            magit_remote_scope: None,
            magit_remote_scope_ready: false,
            magit_config_labels: std::collections::HashMap::new(),
            magit_net_desc: std::collections::HashMap::new(),
            magit_net_hidden: std::collections::HashSet::new(),
            magit_reopen_menu: None,
            magit_set: std::collections::HashMap::new(),
            magit_levels: std::collections::HashMap::new(),
            magit_suffix_levels: std::collections::HashMap::new(),
            magit_history: std::collections::HashMap::new(),
            magit_history_pos: None,
            magit_menu_help: false,
            blame: None,
            blob: None,
            rebase_todo: None,
            rebase_text: false,
            commit_args: vec![],
            commit_history: None,
            commit_search_last: None,
            magit_menu: None,
            magit_menu_fresh: false,
            magit_prompt: None,
            revision_stack: vec![],
            commit_mode: crate::magit::CommitMode::New,
            commit_repo: None,
            commit_external: false,
            commit_comment_char: '#',
            pending_effect: None,
            win_height: 12,
            viewport: None,
            zap: None,
            opts: Default::default(),
            saved_state: 0,
            vim: vim::State::default(),
            popup: None,
            explain: None,
            menu: None,
            nearby: Default::default(),
            word_index: WordIndex::default(),
            git: crate::git::Gutter::default(),
            project: Arc::default(),
            cmd_history: vec![],
            prompt_history: std::collections::HashMap::new(),
            search_history: vec![],
        };
        ed.detect_indent();
        ed.set_cursor(0, 0);
        ed
    }

    /// A file indented with spaces gets 'expandtab' and its indent as
    /// 'shiftwidth'.
    pub fn detect_indent(&mut self) {
        let n = detect_indent(&self.buf);
        if n > 0 {
            let _ = self.opts.put(
                Opt::Shiftwidth,
                crate::options::Value::Num(n as i64),
                crate::options::Level::Local,
            );
            let _ = self.opts.put(
                Opt::Expandtab,
                crate::options::Value::Bool(true),
                crate::options::Level::Local,
            );
        }
    }

    /// 'shiftwidth' in effect (0 means 'tabstop').
    pub fn shiftwidth(&self) -> usize {
        match self.opts.num(Opt::Shiftwidth) {
            0 => self.tabstop(),
            n => n as usize,
        }
    }

    /// Take over from `old` what belongs to the session rather than one
    /// file: the register, last search, histories and project.
    pub fn inherit(&mut self, old: &mut Editor) {
        self.reg = std::mem::take(&mut old.reg);
        self.regs = std::mem::take(&mut old.regs);
        self.maps = std::mem::take(&mut old.maps);
        self.revision_stack = std::mem::take(&mut old.revision_stack);
        self.last_pat = old.last_pat.take();
        self.last_sub = std::mem::take(&mut old.last_sub);
        self.last_search_fwd = old.last_search_fwd;
        self.project = Arc::clone(&old.project);
        self.cmd_history = std::mem::take(&mut old.cmd_history);
        self.prompt_history = std::mem::take(&mut old.prompt_history);
        self.search_history = std::mem::take(&mut old.search_history);
        self.magit_levels = std::mem::take(&mut old.magit_levels);
        self.magit_suffix_levels = std::mem::take(&mut old.magit_suffix_levels);
        self.magit_set = std::mem::take(&mut old.magit_set);
        self.magit_history = std::mem::take(&mut old.magit_history);
        self.win_height = old.win_height;
    }

    pub fn handle_key(&mut self, k: Key) {
        // Keys typed (not run by a macro, nor sent again below) are recorded.
        if self.vim.key_depth == 0 {
            vim::register::record(self, k);
        }
        let typed = self.vim.key_depth == 0;
        if typed {
            // Vim syncs undo while it waits for a key: `:undojoin` ends.
            self.undo.sync();
        }
        self.vim.key_depth += 1;
        // Typed keys go through the mappings.
        if typed && (!self.maps.list.is_empty() || !self.buf_maps.list.is_empty()) {
            vim::mappings::typed(self, k);
        } else {
            self.dispatch_key(k);
        }
        self.vim.key_depth -= 1;
    }

    pub(crate) fn dispatch_key(&mut self, k: Key) {
        self.magit_input_generation = self.magit_input_generation.wrapping_add(1);
        // The open right-click menu has the keys first.
        if self.menu.is_some() && crate::menu::key(self, k) {
            return;
        }
        if crate::draw::key(self, k)
            || crate::claude::key(self, k)
            || crate::claude::leader(self, k)
            || crate::occur::start_key(self, k)
            || crate::magit::key(self, k)
            || crate::org::key(self, k)
            || crate::magit::blame::key(self, k)
            || crate::magit::blob::key(self, k)
            || crate::magit::rebase::key(self, k)
        {
            return;
        }
        // A Shift key nothing took is the plain key (unless it selects).
        let insert_arrow = self.mode == Mode::Insert
            && matches!(
                k.code,
                KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down
            );
        // Shifted arrows that don't select: S-Left and S-Right move by
        // words, S-Up and S-Down by pages.
        if k.shift
            && !k.ctrl
            && !k.alt
            && matches!(
                self.mode,
                Mode::Normal | Mode::Visual { .. } | Mode::VisualLine { .. }
            )
            && !vim::select::shift_selects(self, k)
        {
            let key = match k.code {
                KeyCode::Left => Some(Key::ch('b')),
                KeyCode::Right => Some(Key::ch('w')),
                KeyCode::Up => Some(Key::ctrl('b')),
                KeyCode::Down => Some(Key::ctrl('f')),
                _ => None,
            };
            if let Some(key) = key {
                return self.handle_key(key);
            }
        }
        if k.shift && !insert_arrow && !vim::select::shift_selects(self, k) {
            return self.handle_key(Key { shift: false, ..k });
        }
        // An Alt key nothing took: Fred's usual Esc, key (except a Magit
        // prompt's M-p / M-n history keys).
        let prompt_history = matches!(&self.mode, Mode::Command(cl) if cl.kind == '=')
            && matches!(k.code, KeyCode::Char('p' | 'n'));
        if k.alt && !prompt_history {
            self.handle_key(Key::new(KeyCode::Esc));
            return self.handle_key(Key { alt: false, ..k });
        }
        if self.zap.is_some() {
            crate::zap::key(self, k);
            return;
        }
        if self.mode == Mode::Normal
            && self.vim.pending.is_empty()
            && crate::ui::splash::active(self)
            && !k.ctrl
            && !k.alt
        {
            match k.code {
                KeyCode::Char('e') => {
                    vim::normal_key(self, Key::ch('i'));
                    return;
                }
                KeyCode::Char('o') => {
                    self.pending_effect = Some(ExEffect::OpenFolder);
                    return;
                }
                KeyCode::Char('a') => {
                    self.open_cmdline(':', "ai ");
                    return;
                }
                KeyCode::Char('c') => {
                    self.pending_effect = Some(ExEffect::Open {
                        path: crate::config::config_path(),
                        line: 0,
                        col: 0,
                        pattern: None,
                    });
                    return;
                }
                KeyCode::Char('q') => {
                    self.run_ex("q");
                    return;
                }
                KeyCode::Char('f') => {
                    crate::pick::open(self, crate::pick::Kind::Files);
                    return;
                }
                KeyCode::Char('g') => {
                    crate::pick::open(self, crate::pick::Kind::Grep);
                    return;
                }
                KeyCode::Char('r') => {
                    crate::pick::open(self, crate::pick::Kind::Recent);
                    return;
                }
                KeyCode::Char('v') => {
                    self.set_msg(concat!("fred ", env!("CARGO_PKG_VERSION")));
                    return;
                }
                KeyCode::Char(c @ '1'..='5') => {
                    if let Some(path) =
                        crate::ui::splash::recent(self).get((c as u8 - b'1') as usize)
                    {
                        self.pending_effect = Some(ExEffect::Open {
                            path: path.clone(),
                            line: 0,
                            col: 0,
                            pattern: None,
                        });
                    }
                    return;
                }
                _ => {}
            }
        }
        if self.explain.is_some()
            && self.mode == Mode::Normal
            && self.vim.pending.is_empty()
            && k.is(KeyCode::Esc)
        {
            self.explain = None;
            return;
        }
        if !matches!(self.mode, Mode::Command(_)) {
            self.msg = None;
        }
        let was_insert = self.mode == Mode::Insert;
        let was_visual = matches!(self.mode, Mode::Visual { .. } | Mode::VisualLine { .. });
        // A selection that ended elsewhere (a mouse click) ends Select too.
        if self.visual_lines().is_none() {
            self.vim.select = false;
            self.vim.restart_insert = false;
        }
        match self.mode {
            Mode::Normal | Mode::VisualLine { .. } | Mode::Visual { .. } => {
                if !crate::dired::key(self, k) && !crate::occur::key(self, k) {
                    vim::normal_key(self, k)
                }
            }
            Mode::Insert => vim::insert_key(self, k),
            Mode::Command(_) => self.cmdline_key(k),
            Mode::Pick(_) => crate::pick::pick_key(self, k),
        }
        self.clamp_cursor();
        // Undo/redo in Visual-line mode can delete the anchor's line.
        let last = self.buf.len_lines() - 1;
        match &mut self.mode {
            Mode::VisualLine { anchor } => *anchor = (*anchor).min(last),
            Mode::Visual { anchor } => {
                anchor.0 = anchor.0.min(last);
                anchor.1 = anchor.1.min(self.buf.line_len(anchor.0));
            }
            _ => {}
        }
        if !matches!(self.mode, Mode::Visual { .. }) {
            self.vim.block = false;
        }
        if matches!(self.mode, Mode::Visual { .. } | Mode::VisualLine { .. }) {
            if !was_visual {
                self.vim.prev_visual = self.vim.last_visual.clone();
            }
            self.vim.last_visual = Some((self.mode.clone(), self.cur.pos()));
            // `'<` and `'>`: the selection's start and end.
            let cur = self.cur.pos();
            let (a, b) = match self.mode {
                Mode::Visual { anchor } => (anchor.min(cur), anchor.max(cur)),
                Mode::VisualLine { anchor } => {
                    let hi = anchor.max(cur.0);
                    ((anchor.min(cur.0), 0), (hi, self.buf.line_len(hi)))
                }
                _ => unreachable!(),
            };
            vim::marks::set(self, '<', a);
            vim::marks::set(self, '>', b);
        }
        if !was_insert {
            vim::insert::after_ctrl_o(self);
        }
        if self.mode == Mode::Insert && !was_insert {
            self.vim.insert_start = self.cur.pos();
            // Start reading nearby files' words while there's typing to do.
            self.nearby.words();
            self.word_index.ensure(&self.buf, true);
        }
        if self.mode != Mode::Insert {
            self.popup = None;
        }
        self.sync_marks();
        if self.has_code_folds() {
            self.apply_code_folds();
        } else if self.folds.hidden(self.cur.line) {
            self.reveal_cursor();
        }
        if !self.undo.in_group() {
            self.buf.modified = self.undo.state_id() != self.saved_state;
        }
    }

    /// The Visual selection is in Select mode (`gh`, 'selectmode').
    /// Without a window: keep `viewport` as a `rows`-line window would
    /// scroll after each key (for tests and other headless use).
    pub fn follow_view(&mut self, rows: usize, cols: usize) {
        let mut vp = self.viewport.unwrap_or(crate::zap::Viewport {
            view: Default::default(),
            rows,
            cols,
            wrap: false,
        });
        vp.view.scroll(self, rows, cols, false);
        vp.rows = rows;
        self.viewport = Some(vp);
    }

    /// Visual mode is Visual-block (CTRL-V).
    pub fn block_mode(&self) -> bool {
        matches!(self.mode, Mode::Visual { .. }) && self.vim.block
    }

    /// Insert mode is Replace mode (`R`).
    pub fn replace_mode(&self) -> bool {
        self.mode == Mode::Insert && self.vim.replace.is_some()
    }

    pub fn select_mode(&self) -> bool {
        self.vim.select && self.visual_lines().is_some()
    }

    /// The lines a Visual or Visual-line selection covers, lowest first.
    pub fn visual_lines(&self) -> Option<(usize, usize)> {
        let a = match self.mode {
            Mode::VisualLine { anchor } => anchor,
            Mode::Visual { anchor } => anchor.0,
            _ => return None,
        };
        Some((a.min(self.cur.line), a.max(self.cur.line)))
    }

    /// Columns a tab takes ('tabstop').
    pub fn tabstop(&self) -> usize {
        self.opts.num(Opt::Tabstop) as usize
    }

    /// Yanks and puts share the system clipboard ('clipboard').
    pub fn clipboard(&self) -> bool {
        !self.opts.str(Opt::Clipboard).is_empty()
    }

    /// Vim's folds apply: a file's text, not Org (which folds by its own
    /// rules) or a special buffer.
    pub fn has_code_folds(&self) -> bool {
        self.org.is_none()
            && self.magit.is_none()
            && self.blob.is_none()
            && self.dired.is_none()
            && self.occur.is_none()
            && self.claude.is_none()
            && self.term.is_none()
            && self.draw.is_none()
    }

    pub fn fold_opts(&self) -> crate::fold::FoldOpts {
        crate::fold::FoldOpts {
            enable: self.opts.bool(Opt::Foldenable),
            level: self.opts.num(Opt::Foldlevel) as usize,
            minlines: self.opts.num(Opt::Foldminlines) as usize,
        }
    }

    /// The folds' levels are out of date with the text. As in Neovim, they
    /// wait for Insert mode to end.
    pub fn folds_stale(&self) -> bool {
        self.has_code_folds()
            && self.mode != Mode::Insert
            && self.code_folds.synced != Some((self.buf.id, self.buf.version))
    }

    /// New line levels for the text as it is now.
    pub fn set_fold_levels(&mut self, levels: &[crate::fold::Level]) {
        self.code_folds.set_levels(levels);
        self.code_folds.synced = Some((self.buf.id, self.buf.version));
    }

    /// 'foldmethod' indent: bring the folds up to date and show them.
    pub fn sync_indent_folds(&mut self) {
        if self.folds_stale() {
            // shortcut: every line's level is computed again after a change;
            // update only the changed lines' if huge files get slow.
            let levels = crate::fold::indent_levels(
                (0..self.line_count()).map(|l| self.buf.line(l)),
                self.shiftwidth(),
                self.tabstop(),
                self.opts.num(Opt::Foldnestmax) as usize,
            );
            self.set_fold_levels(&levels);
        }
        self.apply_code_folds();
    }

    /// 'foldopen': the cursor's folds open (after a search, a mark, `%`, a
    /// move along the line, undo).
    pub fn open_folds_here(&mut self) {
        if self.has_code_folds() {
            let o = self.fold_opts();
            // A cursor waiting on the fold goes back into it.
            self.code_folds.view(self.cur.line, o);
            self.apply_code_folds();
        }
    }

    /// The lines of the closed fold showing at `l`, else `l` alone.
    pub fn fold_span(&self, l: usize) -> (usize, usize) {
        let hidden = || {
            self.folds
                .range_at(l)
                .or_else(|| self.folds.range_at(l + 1))
        };
        match hidden().filter(|_| self.has_code_folds()) {
            Some((s, e)) => (s - 1, e),
            None => (l, l),
        }
    }

    /// Hide the lines of closed folds. A cursor inside one waits on its
    /// first line; typing opens the cursor's folds.
    pub fn apply_code_folds(&mut self) {
        if !self.has_code_folds() {
            return;
        }
        let o = self.fold_opts();
        let waiting = self.fold_cur.take();
        // Typing keeps the cursor's folds open, also the ones its text made.
        if self.mode == Mode::Insert {
            self.fold_typed = true;
        }
        if self.fold_typed {
            self.code_folds.view(self.cur.line, o);
            self.fold_typed = self.mode == Mode::Insert || self.folds_stale();
        }
        match (self.code_folds.closed_at(self.cur.line, o), waiting) {
            // Still on the closed fold.
            (Some((s, _)), Some(w)) if w.0 == s && self.cur.line == s => self.fold_cur = Some(w),
            (Some((s, _)), _) if s != self.cur.line => {
                self.fold_cur = Some((s, self.cur.pos(), self.buf.version));
                self.set_cursor(s, 0);
            }
            // The fold opened: back to where the cursor was in it.
            (None, Some((s, (l, b), v))) if s == self.cur.line && v == self.buf.version => {
                self.set_cursor(l, b);
            }
            _ => {}
        }
        self.folds.clear();
        for (s, e) in self.code_folds.closed_ranges(o) {
            self.folds.hide(s + 1, e);
        }
    }

    /// The closed fold shown on line `l`: its last line and Vim's
    /// `foldtext()`.
    pub fn closed_fold(&self, l: usize) -> Option<(usize, String)> {
        if !self.has_code_folds() || !self.folds.folded_after(l) {
            return None;
        }
        let (_, e) = self.folds.range_at(l + 1)?;
        let text = self.buf.line(l).trim_start().replace('\t', " ");
        let dashes = "-".repeat(self.code_folds.level(l));
        Some((e, format!("+-{dashes}{:3} lines: {text}", e - l + 1)))
    }

    /// Generated Git text (status/log/diff views and blobs) is never edited or saved.
    pub fn generated(&self) -> bool {
        self.magit.is_some() || self.blob.is_some()
    }

    /// Bracketed paste: insert text as-is (no autoindent or completion).
    pub fn paste(&mut self, text: &str) {
        self.magit_input_generation = self.magit_input_generation.wrapping_add(1);
        if self.generated()
            && matches!(
                self.mode,
                Mode::Normal | Mode::Insert | Mode::VisualLine { .. } | Mode::Visual { .. }
            )
        {
            self.set_err("generated Git buffer is read-only");
            return;
        }
        if self.zap.is_some() {
            crate::zap::paste(self, text);
            return;
        }
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        match &mut self.mode {
            Mode::Command(cl) => {
                cl.comp = None;
                if std::mem::take(&mut cl.all) {
                    cl.clear();
                }
                let first = text.lines().next().unwrap_or("");
                cl.text.insert_str(cl.cursor, first);
                cl.cursor += first.len();
            }
            Mode::Pick(_) => {
                for c in text.lines().next().unwrap_or("").chars() {
                    crate::pick::pick_key(self, Key::ch(c));
                }
            }
            Mode::Insert => {
                vim::ops::insert_text(self, &text);
                self.popup = None;
            }
            Mode::Normal => {
                self.undo.begin(self.cur.pos());
                vim::ops::insert_text(self, &text);
                self.undo.end(self.cur.pos());
                self.clamp_cursor();
                if !self.undo.in_group() {
                    self.buf.modified = self.undo.state_id() != self.saved_state;
                }
            }
            // Select mode: the paste replaces the selection, leaving the
            // registers alone.
            Mode::VisualLine { .. } | Mode::Visual { .. } if self.vim.select => {
                let restart = self.vim.restart_insert;
                if vim::select::change(self, true) {
                    vim::ops::insert_text(self, &text);
                    if !restart {
                        vim::insert::leave(self);
                    }
                }
            }
            Mode::VisualLine { .. } | Mode::Visual { .. } => {}
        }
        self.sync_marks();
    }

    /// Move marks with their lines; a deleted line loses its mark.
    /// Show the hidden text the cursor moved into.
    pub fn reveal_cursor(&mut self) {
        if self.org.is_some() {
            crate::org::fold::show_context(self, self.cur.line);
        } else if self.has_code_folds() {
            self.open_folds_here();
        } else if let Some((s, e)) = self.folds.range_at(self.cur.line) {
            self.folds.show(s, e);
        }
    }

    /// `:g` with a command for the editor: run `cmd` on each marked line,
    /// following the lines as the changes move them; one undo step.
    fn global(&mut self, lines: Vec<usize>, cmd: &str) {
        let mut marked = vec![false; self.line_count()];
        for l in lines {
            marked[l] = true;
        }
        self.sync_marks();
        let p = self.cur.pos();
        self.undo.begin(p);
        let failed = std::mem::replace(&mut self.vim.failed, false);
        self.vim.global = Some((0, false));
        while let Some(l) = marked.iter().position(|&m| m) {
            // An error ends `:g` (emsg() bumps global_busy).
            if self.vim.failed {
                break;
            }
            marked[l] = false;
            self.set_cursor(l, 0);
            self.run_ex(cmd);
            for ch in self.buf.take_line_changes() {
                let end = (ch.at + ch.removed).min(marked.len());
                marked.splice(
                    ch.at.min(marked.len())..end,
                    std::iter::repeat_n(false, ch.inserted),
                );
                self.line_change(ch.at, ch.removed, ch.inserted);
            }
        }
        // As global_exe(): after substituting, the cursor goes to the
        // first non-blank; E486 if no substitute matched anywhere.
        match self.vim.global.take() {
            Some((0, true)) if !self.vim.failed => self.set_err("no match"),
            Some((n, _)) if n > 0 => {
                let l = self.cur.line;
                let b = self.first_nonblank(l);
                self.set_cursor(l, b);
            }
            _ => {}
        }
        self.vim.failed |= failed;
        let p = self.cur.pos();
        self.undo.end(p);
    }

    pub(crate) fn sync_marks(&mut self) {
        for ch in self.buf.take_line_changes() {
            self.line_change(ch.at, ch.removed, ch.inserted);
        }
    }

    /// Lines `at..at + removed` were replaced by `inserted` lines: move
    /// what follows lines.
    fn line_change(&mut self, at: usize, removed: usize, inserted: usize) {
        self.folds.line_change(at, removed, inserted);
        self.code_folds.line_change(at, removed, inserted);
        if let Some(o) = &mut self.org {
            o.specs.line_change(at, removed, inserted);
        }
        vim::marks::line_change(&mut self.vim.lists, at, removed, inserted);
        self.marks.retain(|_, l| *l < at || *l >= at + removed);
        for l in self.marks.values_mut() {
            if *l >= at + removed {
                *l = *l + inserted - removed;
            }
        }
    }

    /// Mark the current text as saved.
    pub fn mark_saved(&mut self) {
        self.saved_state = self.undo.state_id();
        self.buf.modified = false;
    }

    pub fn apply(&mut self, e: Edit) {
        let inv = self.buf.apply(e);
        // `'[` and `']` around the new text, `'.` and the changelist.
        let start = self.buf.char_to_pos(inv.start);
        let end = self
            .buf
            .char_to_pos(inv.end.saturating_sub(1).max(inv.start));
        vim::marks::set(self, '[', start);
        vim::marks::set(self, ']', end);
        vim::marks::changed(self, start);
        if std::mem::take(&mut self.vim.uline_fresh)
            && let Some(u) = self.vim.uline.as_mut()
            && u.0 == start.0
        {
            u.2 = start.1;
        }
        let at = self.cur.pos();
        self.undo.record_at(inv, at);
    }

    /// Claude's reply to `:ai` in place of lines `r`, as one undo step.
    pub fn ai_reply(&mut self, r: ex::addr::Range, out: &str) {
        let lines: Vec<String> = ex::unfence(out).lines().map(String::from).collect();
        self.undo.begin((self.cur.line, self.cur.byte));
        vim::ops::splice_lines(self, r.start, r.end - r.start + 1, &lines);
        let last = (r.start + lines.len().saturating_sub(1)).min(self.line_count() - 1);
        self.undo.end((last, 0));
        self.set_cursor(last, self.first_nonblank(last));
    }

    pub fn set_msg(&mut self, m: impl Into<String>) {
        self.msg = Some((m.into(), false));
    }

    /// The last command line run (`":`).
    pub fn last_cmd(&self) -> Option<String> {
        self.cmd_history.last().cloned()
    }

    pub fn set_err(&mut self, m: impl Into<String>) {
        self.vim.failed = true;
        self.msg = Some((format!("? {}", m.into()), true));
    }

    pub fn line_count(&self) -> usize {
        self.buf.len_lines()
    }

    pub fn first_nonblank(&self, line: usize) -> usize {
        let l = self.buf.line(line);
        l.len() - l.trim_start_matches([' ', '\t']).len()
    }

    /// Byte of the last grapheme on the line (0 on an empty line).
    pub fn last_grapheme(&self, line: usize) -> usize {
        let l = self.buf.line(line);
        text::prev_grapheme(&l, l.len())
    }

    /// Move the cursor and remember its screen column.
    pub fn set_cursor(&mut self, line: usize, byte: usize) {
        self.cur.line = line.min(self.line_count() - 1);
        let l = self.buf.line(self.cur.line);
        self.cur.byte = text::floor_grapheme(&l, byte);
        self.cur.want_col = text::col_of_byte(&l, self.cur.byte, self.tabstop());
        // In Normal mode the cursor sits on a tab's last column, as in Vim.
        if self.mode == Mode::Normal && l[self.cur.byte..].starts_with('\t') {
            let ts = self.tabstop();
            self.cur.want_col += ts - self.cur.want_col % ts - 1;
        }
    }

    /// Move to `line`, keeping the remembered screen column.
    pub fn set_line_keep_col(&mut self, line: usize) {
        self.cur.line = line.min(self.line_count() - 1);
        let l = self.buf.line(self.cur.line);
        self.cur.byte = if self.cur.want_col == usize::MAX {
            match self.mode {
                Mode::Visual { .. } | Mode::VisualLine { .. } => l.len(),
                _ => text::prev_grapheme(&l, l.len()),
            }
        } else {
            text::byte_of_col(&l, self.cur.want_col, self.tabstop())
        };
    }

    pub fn clamp_cursor(&mut self) {
        let n = self.line_count();
        if self.cur.line >= n {
            self.cur.line = n - 1;
        }
        let l = self.buf.line(self.cur.line);
        // Insert and Visual mode may stand on the line's end.
        let max = match self.mode {
            Mode::Insert | Mode::Visual { .. } | Mode::VisualLine { .. } => l.len(),
            _ => text::prev_grapheme(&l, l.len()),
        };
        self.cur.byte = text::floor_grapheme(&l, self.cur.byte.min(max));
    }

    // ---- command line ----

    pub fn open_cmdline(&mut self, kind: char, text: &str) {
        self.mode = Mode::Command(CmdLine {
            kind,
            prompt: String::new(),
            text: text.into(),
            cursor: text.len(),
            ..Default::default()
        });
    }

    /// Ask a question on the command line; the answer goes to dired.
    pub fn open_prompt(&mut self, prompt: &str, text: &str) {
        self.open_cmdline('@', text);
        if let Mode::Command(cl) = &mut self.mode {
            cl.prompt = prompt.into();
        }
    }

    fn cmdline_key(&mut self, k: Key) {
        // `:` abbreviations expand before a non-keyword character or Enter.
        if matches!(&self.mode, Mode::Command(cl) if cl.kind == ':' && cl.pending.is_none())
            && vim::mappings::ends_word(k)
            && !matches!(k.code, KeyCode::Esc | KeyCode::Tab)
        {
            vim::mappings::expand_cmdline(self);
            if k == Key::ctrl(']') {
                return;
            }
        }
        let Mode::Command(cl) = &mut self.mode else {
            return;
        };
        if cl.kind == '=' && k == Key::ctrl('g') {
            self.magit_prompt = None;
            if let Some(m) = self.magit_reopen_menu.take() {
                crate::magit::reset_menu_oneshot(self, m);
            }
            self.magit_branch_scope = None;
            self.magit_branch_scope_ready = false;
            self.magit_remote_scope = None;
            self.magit_remote_scope_ready = false;
            self.magit_prefix = 0;
            self.mode = Mode::Normal;
            return;
        }
        if k.is(KeyCode::Esc) && cl.comp.take().is_some() {
            return;
        }
        if !matches!(k.code, KeyCode::Tab | KeyCode::BackTab) {
            cl.comp = None;
        }
        let leaving = matches!(k.code, KeyCode::Esc)
            || k == Key::ctrl('c')
            || (k.code == KeyCode::Backspace && cl.text.is_empty());
        if leaving {
            self.magit_prompt = None;
            if let Some(m) = self.magit_reopen_menu.take() {
                crate::magit::reset_menu_oneshot(self, m);
            }
            self.magit_branch_scope = None;
            self.magit_branch_scope_ready = false;
            self.magit_remote_scope = None;
            self.magit_remote_scope_ready = false;
            self.magit_prefix = 0;
            self.org_then = None;
            self.vim.pending_op = None;
        }
        let Mode::Command(cl) = &mut self.mode else {
            return;
        };
        // Magit prompts keep a history per question (transient-history,
        // the minibuffer's): M-p / M-n as well as Up / Down.
        let empty = vec![];
        let hist = match cl.kind {
            ':' => &self.cmd_history,
            '=' => self.prompt_history.get(&cl.prompt).unwrap_or(&empty),
            _ => &self.search_history,
        };
        // CTRL-R {reg} and CTRL-V {key}.
        if let Some(p) = cl.pending.take() {
            let mut then = None;
            let text = match (p, k.code, k.ctrl) {
                ('v', _, _) => match cl.literal.take().unwrap_or_default().step(k) {
                    vim::insert::LiteralStep::More(st) => {
                        cl.literal = Some(st);
                        cl.pending = Some('v');
                        return;
                    }
                    vim::insert::LiteralStep::Done(text, key) => {
                        then = key;
                        text
                    }
                },
                (_, KeyCode::Char('r' | 'o' | 'p'), true) => {
                    cl.pending = Some('R');
                    return;
                }
                // The word, WORD, line or file name under the cursor.
                (_, KeyCode::Char(c @ ('w' | 'a' | 'l' | 'f')), true) => {
                    let line = self.buf.line(self.cur.line);
                    let b = self.cur.byte.min(line.len());
                    match c {
                        'l' => line,
                        _ => {
                            let class = |ch: char| match c {
                                'w' => ch.is_alphanumeric() || ch == '_',
                                'f' => !ch.is_whitespace() && !"\"'<>|".contains(ch),
                                _ => !ch.is_whitespace(),
                            };
                            let start = line[..b].rfind(|ch: char| !class(ch)).map_or(0, |i| {
                                i + line[i..].chars().next().map_or(1, char::len_utf8)
                            });
                            let end = line[b..]
                                .find(|ch: char| !class(ch))
                                .map_or(line.len(), |i| b + i);
                            line[start..end.max(start)].to_string()
                        }
                    }
                }
                (_, KeyCode::Char(c), false) => {
                    let Mode::Command(_) = &self.mode else { return };
                    match vim::register::get(self, c) {
                        Some(r) if r.linewise => r.text + "\r",
                        Some(r) => r.text,
                        None => String::new(),
                    }
                }
                _ => String::new(),
            };
            let Mode::Command(cl) = &mut self.mode else {
                return;
            };
            cl.text.insert_str(cl.cursor, &text);
            cl.cursor += text.len();
            if let Some(k) = then {
                self.cmdline_key(k);
            }
            return;
        }
        let k = match (k.code, k.ctrl, k.shift) {
            (KeyCode::Char('p'), false, _) if k.alt && cl.kind == '=' => Key::new(KeyCode::Up),
            (KeyCode::Char('n'), false, _) if k.alt && cl.kind == '=' => Key::new(KeyCode::Down),
            (KeyCode::Char('r'), true, _) => {
                cl.pending = Some('r');
                return;
            }
            (KeyCode::Char('v' | 'q'), true, _) => {
                cl.pending = Some('v');
                return;
            }
            (KeyCode::Char('b'), true, _) => Key::new(KeyCode::Home),
            (KeyCode::Char('e'), true, _) => Key::new(KeyCode::End),
            (KeyCode::Char('h'), true, _) => Key::new(KeyCode::Backspace),
            (KeyCode::Char('j' | 'm'), true, _) => Key::new(KeyCode::Enter),
            (KeyCode::Char('i'), true, _) => Key::new(KeyCode::Tab),
            (KeyCode::Char('['), true, _) => Key::new(KeyCode::Esc),
            // CTRL-N and CTRL-P: the next completion, else history.
            (KeyCode::Char('n'), true, _) if cl.comp.is_some() => Key::new(KeyCode::Tab),
            (KeyCode::Char('p'), true, _) if cl.comp.is_some() => Key::new(KeyCode::BackTab),
            (KeyCode::Char('n'), true, _) => Key::with(KeyCode::PageDown, ""),
            (KeyCode::Char('p'), true, _) => Key::with(KeyCode::PageUp, ""),
            (KeyCode::Up, _, true) => Key::new(KeyCode::PageUp),
            (KeyCode::Down, _, true) => Key::new(KeyCode::PageDown),
            _ => k,
        };
        if !matches!(k.code, KeyCode::Tab | KeyCode::BackTab) {
            cl.comp = None;
        }
        match k.code {
            KeyCode::Esc => self.mode = Mode::Normal,
            KeyCode::Char('c') if k.ctrl => self.mode = Mode::Normal,
            KeyCode::Enter => {
                let cl = std::mem::take(cl);
                self.mode = Mode::Normal;
                if cl.kind == '=' && !cl.text.is_empty() {
                    let h = self.prompt_history.entry(cl.prompt.clone()).or_default();
                    if h.last() != Some(&cl.text) {
                        h.push(cl.text.clone());
                    }
                }
                self.run_cmdline(cl.kind, &cl.text);
            }
            KeyCode::Backspace if cl.text.is_empty() => self.mode = Mode::Normal,
            // Up and Down recall the lines starting with what was typed;
            // PageUp and PageDown (S-Up, S-Down) any line.
            KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown => {
                let older = matches!(k.code, KeyCode::Up | KeyCode::PageUp);
                let prefix = if matches!(k.code, KeyCode::Up | KeyCode::Down) {
                    if cl.hist.is_none() {
                        cl.text.clone()
                    } else {
                        cl.stash.clone()
                    }
                } else {
                    String::new()
                };
                let fits = |i: usize| hist[i].starts_with(&prefix);
                let len = hist.len();
                let next = if older {
                    let below = cl.hist.unwrap_or(len);
                    (0..below).rev().find(|&i| fits(i)).or(cl.hist)
                } else {
                    cl.hist.and_then(|h| (h + 1..len).find(|&i| fits(i)))
                };
                if cl.hist.is_none() {
                    cl.stash = cl.text.clone();
                }
                if next != cl.hist || next.is_none() {
                    cl.text = next.map_or_else(|| cl.stash.clone(), |i| hist[i].clone());
                    cl.cursor = cl.text.len();
                    cl.hist = next;
                }
            }
            KeyCode::Tab | KeyCode::BackTab => self.complete_cmdline(k.code == KeyCode::BackTab),
            // magit-whitespace-disallowed: a space in a branch name is a dash.
            KeyCode::Char(' ')
                if !k.ctrl
                    && !k.alt
                    && self
                        .magit_prompt
                        .as_ref()
                        .is_some_and(crate::magit::reads_branch_name) =>
            {
                cl.edit(Key::ch('-'))
            }
            _ => cl.edit(k),
        }
    }

    /// Tab on the command line (filled in by completion).
    fn complete_cmdline(&mut self, back: bool) {
        let Mode::Command(cl) = &mut self.mode else {
            return;
        };
        let init_base = if cl.kind == '=' {
            match &self.magit_prompt {
                Some(crate::magit::Prompt::InitDir(base)) => Some(base.clone()),
                _ => None,
            }
        } else {
            None
        };
        if cl.kind != ':' && init_base.is_none() {
            return;
        }
        let (items, i, base) = match cl.comp.take() {
            Some((items, i, base)) => {
                let next = if back {
                    (i + items.len()) % (items.len() + 1)
                } else {
                    (i + 1) % (items.len() + 1)
                };
                (items, next, base)
            }
            None => {
                let items = if let Some(dir_base) = init_base {
                    let typed = cl.text.as_str();
                    let (dir_prefix, leaf_prefix) = if typed == "~" {
                        ("~/", "")
                    } else {
                        match typed.rfind('/') {
                            Some(pos) => (&typed[..=pos], &typed[pos + 1..]),
                            None => ("", typed),
                        }
                    };
                    let search_dir = match dir_prefix.strip_prefix("~/") {
                        Some(rest) => std::env::var_os("HOME")
                            .map(PathBuf::from)
                            .unwrap_or_default()
                            .join(rest),
                        None if dir_prefix.is_empty() => dir_base,
                        None => dir_base.join(dir_prefix),
                    };
                    let mut dirs: Vec<String> = std::fs::read_dir(&search_dir)
                        .ok()
                        .into_iter()
                        .flatten()
                        .flatten()
                        .filter(|e| e.path().is_dir())
                        .filter_map(|e| e.file_name().into_string().ok())
                        .filter(|name| name.starts_with(leaf_prefix))
                        .map(|name| format!("{dir_prefix}{name}/"))
                        .collect();
                    dirs.sort();
                    dirs
                } else {
                    let cwd = std::env::current_dir().unwrap_or_default();
                    complete::cmdline_candidates(&cl.text, &cwd)
                };
                if items.is_empty() {
                    return;
                }
                let i = if back { items.len() - 1 } else { 0 };
                (items, i, cl.text.clone())
            }
        };
        cl.text = items.get(i).cloned().unwrap_or_else(|| base.clone());
        cl.cursor = cl.text.len();
        cl.comp = Some((items, i, base));
    }

    fn run_cmdline(&mut self, kind: char, text: &str) {
        if kind == '=' {
            return crate::magit::answer(self, text);
        }
        if kind == '@' {
            return crate::dired::answer(self, text);
        }
        if kind == 'o' {
            return crate::org::answer(self, text);
        }
        if kind == 'D' {
            return crate::draw::answer(self, text);
        }
        let hist = if kind == ':' {
            &mut self.cmd_history
        } else {
            &mut self.search_history
        };
        if !text.is_empty() && hist.last().map(String::as_str) != Some(text) {
            hist.push(text.to_string());
        }
        match kind {
            ':' => self.run_ex(text),
            _ => {
                if !text.is_empty() {
                    self.last_pat = Some(text.to_string());
                }
                self.last_search_fwd = kind == '/';
                match self.vim.pending_op.take() {
                    Some((op, count, reg)) => vim::finish_op_search(self, op, count, reg),
                    None => {
                        vim::marks::setpcmark(self);
                        self.search_next(false);
                        vim::marks::checkpcmark(self);
                        self.open_folds_here();
                    }
                }
            }
        }
    }

    /// Run an ex command line.
    pub fn run_ex(&mut self, text: &str) {
        // Modifiers Fred has nothing to do for: `:silent`, `:keepjumps`…
        let mut text = text.trim_start();
        loop {
            let word_end = text
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(text.len());
            let (word, rest) = text.split_at(word_end);
            let modifier = [
                "silent",
                "keepjumps",
                "keepmarks",
                "keeppatterns",
                "lockmarks",
                "noautocmd",
                "unsilent",
                "keepalt",
            ]
            .iter()
            .zip([3, 5, 3, 5, 3, 3, 3, 5])
            .any(|(m, min)| word.len() >= min && m.starts_with(word));
            if !modifier {
                break;
            }
            text = rest.strip_prefix('!').unwrap_or(rest).trim_start();
        }
        // `|` ends a command, except where the rest is its argument.
        if let Some((first, rest)) = ex::cmd::split_bar(text) {
            // An error ends the chain: `:s/q/r/|d` deletes nothing when
            // the pattern isn't found (do_cmdline stops on did_emsg).
            // One undo step for the whole line, as Vim (`:undojoin` joins
            // the rest with the step before instead).
            let join = first.trim_start().starts_with("undoj");
            let p = self.cur.pos();
            if !join {
                self.undo.begin(p);
            }
            let failed = std::mem::replace(&mut self.vim.failed, false);
            self.run_ex(first);
            if !self.vim.failed {
                self.vim.failed = failed;
                self.run_ex(rest);
            }
            if !join {
                let p = self.cur.pos();
                self.undo.end(p);
            }
            return;
        }
        // `:0put` is `:1put!`.
        let zero_put;
        if let Some(rest) = text.strip_prefix('0')
            && let Some(rest) = rest.trim_start().strip_prefix("pu")
        {
            let rest = rest.strip_prefix('t').unwrap_or(rest);
            let rest = rest.strip_prefix('!').unwrap_or(rest);
            zero_put = format!("1put!{rest}");
            text = &zero_put;
        }
        // ponytail: `:0r` (read above line 1) isn't supported; refuse it
        // rather than let line 0 become line 1.
        if let Some(r) = text.strip_prefix('0')
            && let r = r.trim_start()
            && ["r", "re", "rea", "read"].contains(
                &&r[..r
                    .find(|c: char| !c.is_ascii_alphabetic())
                    .unwrap_or(r.len())],
            )
        {
            self.set_err("invalid address");
            return;
        }
        if crate::org::ex(self, text) {
            return;
        }
        if self.generated() {
            let mut buf = self.buf.clone();
            let mut undo = Undo::default();
            let mut st = ExState::new(
                &mut buf,
                &mut undo,
                self.cur.line,
                &self.marks,
                &mut self.last_pat,
            );
            let result = ex::run(&mut st, text);
            let line = st.cur;
            if buf.version != self.buf.version {
                self.set_err("generated Git buffer is read-only");
                return;
            }
            match result {
                Ok(eff) => {
                    self.set_cursor(line.min(self.line_count() - 1), 0);
                    self.effect(eff);
                }
                Err(e) => self.set_err(e),
            }
            return;
        }
        let line = self.cur.line;
        let before = self.undo.state_id();
        let mut st = ExState::new(
            &mut self.buf,
            &mut self.undo,
            line,
            &self.marks,
            &mut self.last_pat,
        );
        st.file = self.path.clone();
        st.last_sub = Some(&mut self.last_sub);
        let r = ex::run(&mut st, text);
        let new_cur = st.cur;
        if let Some(g) = &mut self.vim.global {
            g.0 += st.subs;
        }
        match r {
            Ok(eff) => {
                if new_cur != line || self.undo.state_id() != before {
                    let b = self.first_nonblank(new_cur.min(self.line_count() - 1));
                    self.set_cursor(new_cur, b);
                }
                self.effect(eff);
            }
            // In `:g` a substitute that finds nothing is no error
            // (do_sub() under global_busy); `:g` reports it at the end.
            Err(e) if e == "no match" || e.starts_with("E486") => match &mut self.vim.global {
                Some(g) => g.1 = true,
                None => self.set_err(e),
            },
            Err(e) => self.set_err(e),
        }
    }

    /// What an ex command asks for: options are the editor's own; the rest
    /// is for the session.
    fn effect(&mut self, eff: ExEffect) {
        match eff {
            ExEffect::None => {}
            ExEffect::Message(m) => self.set_msg(m),
            ExEffect::Editor(call) => {
                let p = self.cur.pos();
                self.undo.begin(p);
                vim::excmd::run(self, call);
                let p = self.cur.pos();
                self.undo.end(p);
            }
            ExEffect::Global { lines, cmd } => self.global(lines, &cmd),
            ExEffect::Set { args, level } => {
                let r = crate::options::set(&mut self.opts, &args, level);
                self.undo.levels = self.opts.num(crate::options::Opt::Undolevels);
                match r {
                    Ok(shown) if !shown.is_empty() => self.set_msg(shown),
                    Ok(_) => {}
                    Err(e) => self.set_err(e),
                }
            }
            ExEffect::Help(query) => self.help(&query),
            eff => self.pending_effect = Some(eff),
        }
    }

    /// `:help`: every command and what it does, to search; the one picked
    /// goes on the `:` line.
    pub fn help(&mut self, query: &str) {
        use crate::ex::cmd::{COMMANDS, NEEDARG};
        let w = COMMANDS
            .iter()
            .map(|c| c.synopsis().len())
            .max()
            .unwrap_or(0);
        let row = move |c: &crate::ex::cmd::Command| format!("{:<w$}  {}", c.synopsis(), c.about);
        crate::pick::choose(self, "commands", COMMANDS.iter().map(row).collect(), query);
        self.org_require_match = true;
        self.org_then = Some(Box::new(move |ed, picked| {
            if let Some(c) = COMMANDS.iter().find(|&c| row(c) == picked) {
                let space = if c.flags & NEEDARG != 0 { " " } else { "" };
                ed.open_cmdline(':', &format!("{}{space}", c.name));
            }
        }));
    }

    /// Jump to the next match of the last pattern (`reverse` flips direction).
    pub fn search_next(&mut self, reverse: bool) {
        if let Some(p) = self.search_target(reverse) {
            self.set_cursor(p.0, p.1);
        }
    }

    pub fn search_target(&mut self, reverse: bool) -> Option<(usize, usize)> {
        self.search_target_n(reverse, 1)
    }

    /// The `count`-th match of the last pattern from the cursor. The regex is
    /// compiled once, and once the matches start repeating (the search wraps
    /// around the file) whole laps are skipped, so a huge count is cheap.
    pub fn search_target_n(&mut self, reverse: bool, count: usize) -> Option<(usize, usize)> {
        let Some(pat) = self.last_pat.clone() else {
            self.set_err("no previous pattern");
            return None;
        };
        let re = match search::compile_vim(&pat, true) {
            Ok(re) => re,
            Err(e) => {
                self.set_err(e);
                return None;
            }
        };
        let fwd = self.last_search_fwd != reverse;
        let count = count.max(1);
        let mut p = self.cur.pos();
        let mut first = None;
        let mut wrapped = false;
        let mut i = 0;
        while i < count {
            let Some(q) = search::find(&self.buf, &re, p, fwd, true) else {
                self.set_err(format!("pattern not found: {pat}"));
                return None;
            };
            wrapped |= if fwd { q <= p } else { q >= p };
            i += 1;
            match first {
                None => first = Some(q),
                Some(f) if f == q => {
                    // A full lap of `i - 1` matches: skip the remaining laps.
                    let lap = i - 1;
                    i = count - (count - i) % lap;
                }
                _ => {}
            }
            p = q;
        }
        if wrapped {
            self.set_msg(if fwd {
                "search wrapped to top"
            } else {
                "search wrapped to bottom"
            });
        }
        Some(p)
    }
}

fn prev_char(s: &str, i: usize) -> usize {
    s[..i].char_indices().last().map_or(0, |(j, _)| j)
}

fn next_char(s: &str, i: usize) -> usize {
    s[i..].chars().next().map_or(i, |c| i + c.len_utf8())
}

/// Spaces per indent level if the file indents with spaces, else 0 (tabs).
fn detect_indent(buf: &Buffer) -> usize {
    let (mut tabs, mut spaces, mut width) = (0, 0, 0usize);
    for i in 0..buf.len_lines().min(1000) {
        let l = buf.line(i);
        if l.starts_with('\t') {
            tabs += 1;
        } else {
            let n = l.len() - l.trim_start_matches(' ').len();
            // One leading space is alignment (e.g. ` * ` comments), not indent.
            if n >= 2 && n < l.len() {
                spaces += 1;
                width = gcd(width, n);
            }
        }
    }
    match (spaces > tabs, width) {
        (false, _) => 0,
        (true, w @ 2..=8) => w,
        (true, _) => 4,
    }
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::key::parse_keys;

    pub(crate) fn ed(text: &str, keys: &str) -> Editor {
        let mut e = Editor::new(Buffer::from_text(text));
        for k in parse_keys(keys) {
            e.handle_key(k);
        }
        e
    }

    #[test]
    fn basic_motions() {
        assert_eq!(ed("abc def", "w").cur.pos(), (0, 4));
        assert_eq!(ed("abc def", "$").cur.pos(), (0, 6));
        assert_eq!(ed("abc def\nx", "$j").cur.pos(), (1, 0));
        assert_eq!(ed("abc def\nxyz", "$jk").cur.pos(), (0, 6));
        assert_eq!(ed("a\nb\nc", "G").cur.pos(), (2, 0));
        assert_eq!(ed("a\nb\nc", "G2G").cur.pos(), (1, 0));
        assert_eq!(ed("a\nb\nc", "Ggg").cur.pos(), (0, 0));
        assert_eq!(ed("foo.bar baz", "w").cur.pos(), (0, 3));
        assert_eq!(ed("foo.bar baz", "W").cur.pos(), (0, 8));
        assert_eq!(ed("foo bar", "e").cur.pos(), (0, 2));
        assert_eq!(ed("foo bar", "ee").cur.pos(), (0, 6));
        assert_eq!(ed("foo bar", "$b").cur.pos(), (0, 4));
        assert_eq!(ed("foo\n  bar", "w").cur.pos(), (1, 2));
        assert_eq!(ed("foo\n\nbar", "w").cur.pos(), (1, 0));
        assert_eq!(ed("foo\nbar", "jb").cur.pos(), (0, 0));
        assert_eq!(ed("a b c", "fc").cur.pos(), (0, 4));
        assert_eq!(ed("a b c", "tc").cur.pos(), (0, 3));
        assert_eq!(ed("a,b,c", "f,;").cur.pos(), (0, 3));
        assert_eq!(ed("a,b,c", "$F,,").cur.pos(), (0, 3));
        assert_eq!(ed("a,b,c", "2f,").cur.pos(), (0, 3));
        assert_eq!(ed("ab\n\ncd", "}").cur.pos(), (1, 0));
        assert_eq!(ed("ab\n\ncd", "G{").cur.pos(), (1, 0));
        assert_eq!(ed("  x", "^").cur.pos(), (0, 2));
        assert_eq!(ed("  x", "$0").cur.pos(), (0, 0));
        assert_eq!(ed("abc", "lll").cur.pos(), (0, 2));
        assert_eq!(ed("abc", "3lh").cur.pos(), (0, 1));
        assert_eq!(ed("a\nb\nc", "2j").cur.pos(), (2, 0));
        assert_eq!(ed("a\nb\nc", "9j").cur.pos(), (2, 0));
        assert_eq!(ed("a\nb", "<Down><Right>").cur.pos(), (1, 0));
    }

    #[test]
    fn search_motions() {
        assert_eq!(ed("abc\nfoo\nabc", "/abc<Enter>").cur.pos(), (2, 0));
        assert_eq!(ed("abc\nfoo\nabc", "/abc<Enter>n").cur.pos(), (0, 0));
        assert_eq!(ed("abc\nfoo\nabc", "/abc<Enter>N").cur.pos(), (0, 0));
        assert_eq!(ed("abc\nfoo\nabc", "?foo<Enter>").cur.pos(), (1, 0));
        assert_eq!(ed("x abc", "/b<Enter>").cur.pos(), (0, 3));
        let e = ed("abc", "/zzz<Enter>");
        assert_eq!(e.cur.pos(), (0, 0));
        assert!(e.msg.unwrap().1);
    }

    #[test]
    fn marks_motion() {
        assert_eq!(ed("a\n  b\nc", "jmaG'a").cur.pos(), (1, 2));
    }

    #[test]
    fn grapheme_motion() {
        assert_eq!(ed("e\u{301}漢x", "l").cur.pos(), (0, 3));
        assert_eq!(ed("e\u{301}漢x", "ll").cur.pos(), (0, 6));
        assert_eq!(ed("e\u{301}漢x", "$h").cur.pos(), (0, 3));
        // j/k keep the screen column across wide chars
        assert_eq!(ed("漢字x\nabcde", "$j").cur.pos(), (1, 4));
        assert_eq!(ed("abcd\n漢字", "lllj").cur.pos(), (1, 3));
    }

    #[test]
    fn half_page() {
        let t = (0..30)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let mut e = Editor::new(Buffer::from_text(&t));
        e.win_height = 10;
        // The window scrolls half its height and the cursor with it, then
        // keeps 'scrolloff' (2) lines above it.
        e.handle_key(crate::key::Key::ctrl('d'));
        assert_eq!(e.cur.line, 7);
        e.handle_key(crate::key::Key::ctrl('u'));
        assert_eq!(e.cur.line, 2);
    }

    #[test]
    fn empty_buffer_motions_dont_panic() {
        for k in [
            "j", "k", "G", "gg", "w", "b", "e", "W", "B", "E", "$", "0", "^", "}", "{", "n", "N",
            "x", "X", "dd", "p", "P", "J", "u", "<C-r>", "D", "C<Esc>", "fz", ";", "'a", "o<Esc>",
            "dw", "db", "de", "cw<Esc>", "yy", "Vd", "~", "r", ".",
        ] {
            ed("", k);
            ed("\n\n", k);
        }
    }
}
