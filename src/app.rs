//! The terminal front end: fullscreen or inline viewport, event loop, signals.

use crate::args::{Args, LineArg};
use crate::complete::nearby;
use crate::config::Config;
use crate::editor::Mode;
use crate::ex::addr::Range;
use crate::fileio;
use crate::highlight::Highlighter;
use crate::key::{Key, KeyCode};
use crate::session::{Session, SwapChoice};
use crate::swap::{self, SwapInfo};
use crate::ui::{self, window_height};
use anyhow::{Result, anyhow};
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::cursor::{self, MoveTo, SetCursorStyle};
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event, KeyEvent, KeyEventKind, KeyModifiers, KeyboardEnhancementFlags,
    PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{
    self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::layout::Rect;
use ratatui::{Terminal, TerminalOptions, Viewport};
use std::io::{self, IsTerminal, Stdout, Write};
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How often the current file is checked for changes on disk.
const AUTOREAD: Duration = Duration::from_secs(1);

pub(crate) const TICK: Duration = Duration::from_millis(50);
/// After this long with nothing happening, check in every `IDLE_TICK`
/// instead: an idle fred barely wakes.
pub(crate) const IDLE_AFTER: Duration = Duration::from_secs(2);
pub(crate) const IDLE_TICK: Duration = Duration::from_millis(250);
/// How long `Space` waits before showing its keys (as Emacs's which-key).
pub(crate) const WHICH_KEY: Duration = Duration::from_millis(400);
pub(crate) const HIGHLIGHT_BUDGET: Duration = Duration::from_millis(20);
/// How long to wait for more pending input before drawing. Not zero: with
/// `use-dev-tty`, crossterm's poll reads nothing when given no time.
const BATCH: Duration = Duration::from_millis(1);
/// How often a terminal you're typing in shows its output.
pub(crate) const TERM_TICK: Duration = Duration::from_millis(4);
/// A frame of Claude's typing (`fred_keys`): a key or a few, then a redraw.
pub(crate) const TYPE_TICK: Duration = Duration::from_millis(30);

type Term = Terminal<CrosstermBackend<Stdout>>;

/// The whole terminal on the alternate screen (`full`), or an inline
/// window `height` rows tall under the prompt.
fn open_term(full: bool, height: u16) -> io::Result<Term> {
    if full {
        execute!(io::stdout(), EnterAlternateScreen)?;
    }
    Terminal::with_options(
        CrosstermBackend::new(io::stdout()),
        TerminalOptions {
            viewport: if full {
                Viewport::Fullscreen
            } else {
                Viewport::Inline(height)
            },
        },
    )
}

/// The editor's window: the whole screen, or inline under the prompt.
struct Ui {
    term: Term,
    full: bool,
    area: Option<Rect>,
    height: u16,
    bar_cursor: bool,
}

/// After a draw: the active window's viewport and page height.
pub(crate) fn drawn(s: &mut Session) {
    // The active window: its text rows (above its status line) and columns.
    let win = s.placed().into_iter().find(|p| p.id == s.active);
    s.ed.viewport = win.map(|p| crate::zap::Viewport::of(p.text(), &s.ed, s.win().view));
    let rows = s.ed.viewport.map_or(0, |v| v.rows);
    // Paging scrolls by the text rows actually on screen, not the
    // configured height, which may be "max".
    s.ed.win_height = rows.max(1);
}

impl Ui {
    fn new(full: bool, height: u16) -> io::Result<Ui> {
        Ok(Ui {
            term: open_term(full, height)?,
            full,
            area: None,
            height,
            bar_cursor: false,
        })
    }

    fn draw(&mut self, s: &mut Session, cfg: &Config) -> io::Result<()> {
        // Test hook: debug builds panic while drawing a line containing
        // PANIC when FRED_DEBUG_PANIC is set (see tests/e2e.rs).
        #[cfg(debug_assertions)]
        if std::env::var_os("FRED_DEBUG_PANIC").is_some()
            && s.ed.buf.line(s.ed.cur.line).contains("PANIC")
        {
            panic!("debug panic while drawing");
        }
        let done = self
            .term
            .draw(|f| ui::windows::draw_session(f, s, cfg, HIGHLIGHT_BUDGET))?;
        // `done.area` is the whole terminal; the buffer covers just the window.
        self.area = Some(done.buffer.area);
        drawn(s);
        let bar = s.ed.mode == Mode::Insert && s.ed.term.is_none();
        if bar != self.bar_cursor {
            self.bar_cursor = bar;
            let style = if bar {
                SetCursorStyle::SteadyBar
            } else {
                SetCursorStyle::SteadyBlock
            };
            execute!(io::stdout(), style)?;
        }
        Ok(())
    }

    /// Erase the window and leave the cursor where it started (fullscreen:
    /// back to the shell's screen, as it was).
    fn erase(&mut self) -> io::Result<()> {
        if self.full {
            return execute!(io::stdout(), LeaveAlternateScreen);
        }
        let y = self.area.map_or(0, |a| a.y);
        execute!(io::stdout(), MoveTo(0, y), Clear(ClearType::FromCursorDown))
    }

    /// Recreate the inline window (terminal resized, or the window needs to
    /// grow). Fullscreen follows the terminal's size by itself.
    fn rebuild(&mut self, height: u16) -> io::Result<()> {
        if self.full {
            return Ok(());
        }
        self.erase()?;
        self.term = open_term(false, height)?;
        self.height = height;
        self.area = None;
        Ok(())
    }

    /// Give the terminal back to the shell.
    fn close(&mut self) -> io::Result<()> {
        self.erase()?;
        execute!(
            io::stdout(),
            cursor::Show,
            SetCursorStyle::DefaultUserShape,
            DisableBracketedPaste,
            DisableMouseCapture,
            PopKeyboardEnhancementFlags
        )?;
        terminal::disable_raw_mode()?;
        io::stdout().flush()
    }

    fn reopen(&mut self) -> io::Result<()> {
        terminal::enable_raw_mode()?;
        execute!(io::stdout(), EnableBracketedPaste, EnableMouseCapture, KEYS)?;
        self.term = open_term(self.full, self.height)?;
        self.area = None;
        self.bar_cursor = false;
        Ok(())
    }
}

/// crossterm key → fred keys. Alt+X becomes Esc, X: fred binds no Alt keys,
/// and an Esc that arrives together with the next key (SSH, tmux) is
/// reported as Alt+key.
pub fn map_keys(k: KeyEvent) -> Vec<Key> {
    match map_key(k) {
        Some(key) if key.alt => vec![Key::new(KeyCode::Esc), Key { alt: false, ..key }],
        Some(key) => vec![key],
        None => vec![],
    }
}

/// Terminals that know the kitty keyboard protocol then tell Shift-Enter
/// from Enter (a line break in the Claude chat); others ignore it.
const KEYS: PushKeyboardEnhancementFlags =
    PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES);

/// crossterm key → fred key.
pub fn map_key(k: KeyEvent) -> Option<Key> {
    use event::KeyCode as C;
    if k.kind == KeyEventKind::Release {
        return None;
    }
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    let alt = k.modifiers.contains(KeyModifiers::ALT);
    let code = match k.code {
        // Disambiguated, these come apart from the keys they always were.
        C::Char('[') if ctrl && !alt => return Some(Key::new(KeyCode::Esc)),
        C::Char('i') if ctrl && !alt => return Some(Key::new(KeyCode::Tab)),
        C::Char('m') if ctrl && !alt => return Some(Key::new(KeyCode::Enter)),
        // Ctrl-G cancels, as in Emacs: it is Esc everywhere.
        C::Char('g' | 'G') if ctrl && !alt => return Some(Key::new(KeyCode::Esc)),
        C::Char(c) => KeyCode::Char(if ctrl { c.to_ascii_lowercase() } else { c }),
        C::Esc => KeyCode::Esc,
        C::Enter => KeyCode::Enter,
        C::Backspace => KeyCode::Backspace,
        C::Tab if k.modifiers.contains(KeyModifiers::SHIFT) => KeyCode::BackTab,
        C::Tab => KeyCode::Tab,
        C::BackTab => KeyCode::BackTab,
        C::Up => KeyCode::Up,
        C::Down => KeyCode::Down,
        C::Left => KeyCode::Left,
        C::Right => KeyCode::Right,
        C::Home => KeyCode::Home,
        C::End => KeyCode::End,
        C::PageUp => KeyCode::PageUp,
        C::PageDown => KeyCode::PageDown,
        C::Delete => KeyCode::Delete,
        _ => return None,
    };
    let shift = k.modifiers.contains(KeyModifiers::SHIFT)
        && !matches!(code, KeyCode::Char(_) | KeyCode::BackTab);
    Some(Key {
        code,
        ctrl,
        alt,
        shift,
    })
}

/// `-i`/`--height` mean inline and `-f` fullscreen; otherwise the config
/// decides (fullscreen by default). "auto" goes fullscreen for a file with
/// more lines than the inline window shows, or to browse a directory.
fn use_fullscreen(args: &Args, cfg: &Config, ed: &crate::editor::Editor, rows: u16) -> bool {
    if args.inline || args.height.is_some() {
        return false;
    }
    if args.fullscreen {
        return true;
    }
    cfg.fullscreen.unwrap_or_else(|| {
        let inline_rows = (window_height(cfg.height, usize::MAX, rows) as usize).saturating_sub(2);
        matches!(ed.mode, Mode::Pick(_)) || ed.line_count() > inline_rows
    })
}

/// The terminal is gone: its window closed, or the other end of the pty.
fn tty_hung_up() -> bool {
    let mut p = libc::pollfd {
        fd: libc::STDIN_FILENO,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: one valid pollfd and a zero timeout.
    unsafe { libc::poll(&mut p, 1, 0) == 1 && p.revents & libc::POLLHUP != 0 }
}

/// Put the terminal back the way the shell expects it.
fn restore_terminal() {
    let _ = execute!(
        io::stdout(),
        LeaveAlternateScreen,
        cursor::Show,
        SetCursorStyle::DefaultUserShape,
        DisableBracketedPaste,
        DisableMouseCapture,
        PopKeyboardEnhancementFlags
    );
    let _ = terminal::disable_raw_mode();
}

/// Set while the event loop runs under `catch_unwind`: the hook then only
/// records the message, and `run` prints it after saving the swap and
/// erasing the window (which would otherwise erase the message too).
static CATCHING: AtomicBool = AtomicBool::new(false);
static PANIC_NOTE: Mutex<Option<String>> = Mutex::new(None);

fn install_panic_hook() {
    let prev = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        if CATCHING.load(Ordering::SeqCst) {
            if let Ok(mut note) = PANIC_NOTE.lock() {
                *note = Some(info.to_string());
            }
            return;
        }
        restore_terminal();
        let _ = writeln!(io::stdout());
        prev(info);
    }));
}

fn ago(saved_at: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let s = now.saturating_sub(saved_at);
    match s {
        s if s < 60 => format!("{s}s ago"),
        s if s < 3600 => format!("{}m ago", s / 60),
        s if s < 86400 => format!("{}h ago", s / 3600),
        s => format!("{}d ago", s / 86400),
    }
}

/// Ask what to do with a file's existing swap file. `name` is set for `:e`
/// (where `q` cancels the `:e` instead of quitting).
fn ask_swap(
    ui: &mut Ui,
    s: &mut Session,
    cfg: &Config,
    info: &SwapInfo,
    name: Option<&str>,
) -> Result<SwapChoice> {
    let alive = swap::owner_alive(info);
    let what = match name {
        Some(n) => format!("{n}: "),
        None => "swap: ".into(),
    };
    let prompt = if alive {
        format!(
            "{what}file is open in fred (pid {}): [o]pen read-only, [q]uit",
            info.pid
        )
    } else {
        let what = name.map_or(String::new(), |n| format!("{n}: "));
        format!(
            "{what}swap found (saved {}): [r]ecover, [d]elete, [q]uit",
            ago(info.saved_at)
        )
    };
    let saved_msg = s.ed.msg.take();
    let mut redraw = true;
    loop {
        if redraw {
            s.ed.msg = Some((prompt.clone(), false));
            ui.draw(s, cfg)?;
        }
        // Poll rather than block, to notice a terminal that went away.
        redraw = event::poll(TICK)?;
        if !redraw {
            if tty_hung_up() {
                return Ok(SwapChoice::Cancel);
            }
            continue;
        }
        let Event::Key(k) = event::read()? else {
            continue;
        };
        let Some(key) = map_keys(k).pop() else {
            continue;
        };
        let choice = match (alive, key.char(), key.code) {
            (true, Some('o'), _) => SwapChoice::ReadOnly,
            (false, Some('r'), _) => SwapChoice::Recover,
            (false, Some('d'), _) => SwapChoice::Delete,
            (_, Some('q'), _) | (_, _, KeyCode::Esc) => SwapChoice::Cancel,
            _ => continue,
        };
        s.ed.msg = saved_msg;
        return Ok(choice);
    }
}

fn step(s: &mut Session, ev: Event, resized: &mut bool) {
    match ev {
        Event::Key(k) => {
            // Magit-style buffers bind Alt keys (M-j, M-w, M-1 ...): they get
            // the key whole; elsewhere Alt+X stays Esc, X.
            match map_key(k) {
                Some(key)
                    if key.alt
                        && (crate::magit::wants_alt(&s.ed)
                            || crate::org::wants_alt(&s.ed)
                            || crate::occur::wants_alt(&s.ed, key)) =>
                {
                    s.handle_key(key)
                }
                _ => {
                    for key in map_keys(k) {
                        s.handle_key(key);
                    }
                }
            }
        }
        Event::Paste(text) => s.ed.paste(&text),
        Event::Resize(..) => {
            s.ed.zap = None;
            *resized = true;
        }
        _ => {}
    }
    if let Some(d) = s.ed.buf.take_dirty_from() {
        s.hl.invalidate(d);
    }
    s.show_package_errors();
}

/// Give the terminal to something else (`away`), then take it back. The
/// swap is saved first, and the file checked for changes after.
fn hand_over(ui: &mut Ui, s: &mut Session, away: impl FnOnce()) -> Result<()> {
    s.write_swap();
    ui.close()?;
    away();
    ui.reopen()?;
    if let Some(p) = &s.ed.path
        && fileio::changed_on_disk(p, s.stamp.as_ref())
    {
        s.ed.set_err("file changed on disk since it was read");
    }
    Ok(())
}

fn suspend(ui: &mut Ui, s: &mut Session) -> Result<()> {
    hand_over(ui, s, || {
        // Stop the whole process group, as vim does: when fred runs under
        // another program (git's $EDITOR), stopping only fred would leave
        // that parent waiting and the terminal looking hung.
        // SAFETY: sending a signal has no memory-safety preconditions.
        unsafe {
            libc::kill(0, libc::SIGTSTP);
        }
    })
}

/// `:!cmd`: run it on the real terminal, then wait for Enter, as vim does.
/// `:ai`: Claude (`cfg.ai_command`, plus `cfg.ai_rules`) answers in the
/// background while a spinner holds the editor; keys typed meanwhile are
/// dropped, so the lines can't change under the reply. `:explain`
/// (`cfg.explain_command`) shows the reply in a box over the lines instead.
// ponytail: no cancel; kill the child on Esc if a stuck claude bites.
fn ask_claude(
    ui: &mut Ui,
    s: &mut Session,
    cfg: &Config,
    r: Range,
    prompt: String,
    explain: bool,
) -> Result<()> {
    let job = start_ai(cfg, prompt, explain);
    let start = Instant::now();
    while !job.is_finished() {
        ai_spin(s, r, explain, start);
        ui.draw(s, cfg)?;
        if event::poll(TICK)? {
            event::read()?;
        }
        if tty_hung_up() {
            return Ok(());
        }
    }
    finish_ai(s, r, explain, job.join());
    Ok(())
}

pub(crate) type AiJob = std::thread::JoinHandle<Result<String, String>>;

/// Claude (`cfg.ai_command`, or `cfg.explain_command`, plus `cfg.ai_rules`)
/// answering `prompt` on another thread.
pub(crate) fn start_ai(cfg: &Config, prompt: String, explain: bool) -> AiJob {
    let cmd = if explain {
        cfg.explain_command.clone()
    } else {
        cfg.ai_command.clone()
    };
    let prompt = match cfg.ai_rules.trim() {
        "" => prompt,
        rules => format!("{prompt}\nRules: {rules}\n"),
    };
    std::thread::spawn(move || crate::shell::capture(&cmd, Some(prompt)))
}

fn ai_what(r: Range) -> String {
    match r.end - r.start {
        0 => format!("line {}", r.start + 1),
        _ => format!("lines {}-{}", r.start + 1, r.end + 1),
    }
}

/// The spinner while Claude works, since `start`.
pub(crate) fn ai_spin(s: &mut Session, r: Range, explain: bool, start: Instant) {
    const SPIN: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
    let verb = if explain { "explaining" } else { "rewriting" };
    let t = start.elapsed();
    let spin = SPIN[(t.as_millis() / 100) as usize % SPIN.len()];
    s.ed.set_msg(format!(
        "{spin} Claude is {verb} {}… {}s",
        ai_what(r),
        t.as_secs()
    ));
}

/// Claude's reply: rewritten lines, or the `:explain` box.
pub(crate) fn finish_ai(
    s: &mut Session,
    r: Range,
    explain: bool,
    joined: std::thread::Result<Result<String, String>>,
) {
    match joined {
        Ok(Ok(out)) if explain => {
            s.ed.explain = Some((r, out.trim().to_string()));
            s.ed.msg = None;
        }
        Ok(Ok(out)) => {
            s.ed.ai_reply(r, &out);
            s.ed.set_msg(format!("Claude rewrote {}", ai_what(r)));
        }
        Ok(Err(e)) => s.ed.set_err(e),
        Err(_) => s.ed.set_err("claude: crashed"),
    }
}

fn run_shell(ui: &mut Ui, s: &mut Session, cmd: &str) -> Result<()> {
    hand_over(ui, s, || {
        let mut out = io::stdout();
        let _ = writeln!(out, ":!{cmd}");
        let note = match crate::shell::command(cmd).status() {
            Ok(st) if st.success() => String::new(),
            Ok(st) => st
                .code()
                .map_or("[killed] ".into(), |c| format!("[exit {c}] ")),
            Err(e) => format!("[{e}] "),
        };
        let _ = write!(out, "\n{note}Press Enter to continue");
        let _ = out.flush();
        let _ = io::stdin().read_line(&mut String::new());
    })
}

fn run_git(ui: &mut Ui, s: &mut Session, inv: crate::magit::repo::GitInvocation) -> Result<()> {
    // Catch SIGINT in Fred while exec resets the child's handler to the default.
    // Ctrl-C interrupts Git/hooks without killing the editor and its draft.
    let interrupted = Arc::new(AtomicBool::new(false));
    let interrupt_handler =
        signal_hook::flag::register(signal_hook::consts::SIGINT, Arc::clone(&interrupted))?;
    s.git_busy = true;
    let mut result = Err("Git command did not run".into());
    let handoff = hand_over(ui, s, || {
        let mut out = io::stdout();
        let _ = writeln!(
            out,
            "Git: {}",
            inv.args
                .iter()
                .map(|a| a.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" ")
        );
        let mut cmd = inv.repo.command();
        cmd.envs(inv.env.iter().map(|(k, v)| (k, v)));
        if inv.editor
            && let Ok(exe) = std::env::current_exe()
        {
            // GIT_EDITOR is run by a shell: quote Fred's own path.
            let quoted = format!("'{}'", exe.to_string_lossy().replace('\'', "'\\''"));
            cmd.env("GIT_EDITOR", quoted);
            // Fred's -c sequence.editor must win over an inherited override.
            cmd.env_remove("GIT_SEQUENCE_EDITOR");
        }
        cmd.args(&inv.args);
        cmd.stdin(if inv.input.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::inherit()
        });
        result = (|| {
            inv.validate()?;
            let mut child = cmd.spawn().map_err(|e| format!("git: {e}"))?;
            let writer = inv.input.as_ref().map(|bytes| {
                let data = bytes.clone();
                let mut input = child.stdin.take().expect("piped Git input");
                std::thread::spawn(move || input.write_all(&data))
            });
            let status = child.wait().map_err(|e| e.to_string())?;
            if let Some(writer) = writer {
                let _ = writer.join();
            }
            if status.success() {
                Ok(())
            } else {
                Err(format!("Git failed ({status}); see command output"))
            }
        })();
        let note = result
            .as_ref()
            .err()
            .map_or("Git completed", String::as_str);
        let _ = write!(out, "\n{note}\nPress Enter to continue");
        let _ = out.flush();
        if !interrupted.load(Ordering::Relaxed) {
            let _ = io::stdin().read_line(&mut String::new());
        }
    });
    signal_hook::low_level::unregister(interrupt_handler);
    s.finish_git(inv, result);
    handoff
}

pub fn run(args: Args, mut cfg: Config, cfg_err: Option<String>) -> Result<i32> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        eprintln!("fred: not a terminal");
        return Ok(1);
    }
    if let Some(h) = args.height {
        cfg.height = h;
    }
    // Magit's options are process-wide (Git work runs on worker threads).
    let unknown = crate::magit::options::set(cfg.magit.0.clone());
    let cfg_err = cfg_err.or_else(|| unknown.into_iter().next());
    let (mut s, leftover) = match Session::open(args.file.clone(), &cfg, &swap::swap_dir()) {
        Ok(x) => x,
        Err(e) => {
            let name = args
                .file
                .as_ref()
                .map_or(String::new(), |p| format!("{}: ", p.display()));
            eprintln!("fred: {name}{e}");
            return Ok(1);
        }
    };
    match args.line {
        Some(LineArg::N(n)) => s.goto_line(Some(n)),
        Some(LineArg::Last) => s.goto_line(None),
        None => {}
    }
    let truecolor = matches!(
        std::env::var("COLORTERM").as_deref(),
        Ok("truecolor" | "24bit")
    );
    s.hl = match Highlighter::new(&cfg.theme, truecolor) {
        Ok(h) => h,
        Err(e) => {
            s.ed.set_err(e);
            Highlighter::new("ansi", truecolor).map_err(|e| anyhow!(e))?
        }
    };
    s.hl.set_file(
        s.ed.path.as_deref().or(s.ed.syntax_path.as_deref()),
        &s.ed.buf,
    );
    if let Some(r) = &s.hl.disabled {
        s.ed.set_msg(r.clone());
    }
    s.show_package_errors();
    if let Some(e) = cfg_err {
        s.ed.set_err(e);
    }
    s.ed.nearby = nearby::Nearby::new(s.ed.path.clone());

    let stop = Arc::new(AtomicBool::new(false));
    for sig in [signal_hook::consts::SIGTERM, signal_hook::consts::SIGHUP] {
        signal_hook::flag::register(sig, Arc::clone(&stop))?;
    }
    terminal::enable_raw_mode()?;
    let setup = (|| -> Result<Ui> {
        execute!(io::stdout(), EnableBracketedPaste, EnableMouseCapture, KEYS)?;
        let rows = terminal::size()?.1;
        let full = use_fullscreen(&args, &cfg, &s.ed, rows);
        Ok(Ui::new(
            full,
            window_height(cfg.height, s.ed.line_count(), rows),
        )?)
    })();
    let mut ui = match setup {
        Ok(ui) => ui,
        Err(e) => {
            restore_terminal();
            return Err(e.context("could not set up the terminal"));
        }
    };
    install_panic_hook();
    // For Claude to drive this fred (`fred --mcp`); fred works without it.
    let remote = crate::remote::Remote::listen().ok();

    CATCHING.store(true, Ordering::SeqCst);
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        event_loop(&mut ui, &mut s, &cfg, leftover, &stop, remote.as_ref())
    }));
    CATCHING.store(false, Ordering::SeqCst);
    let code = match result {
        Ok(Ok(code)) => code,
        Ok(Err(e)) => {
            s.write_swap();
            let _ = ui.close();
            return Err(e);
        }
        Err(_) => {
            s.write_swap();
            let _ = ui.close();
            let note = PANIC_NOTE.lock().ok().and_then(|mut n| n.take());
            // The terminal may be gone: a failed print must not panic again.
            let mut err = io::stderr();
            let _ = writeln!(err, "fred: {}", note.as_deref().unwrap_or("panicked"));
            if s.ed.buf.modified {
                let _ = writeln!(
                    err,
                    "fred: crashed; unsaved changes are in {} (open the file again to recover them)",
                    s.swap_path.display()
                );
            }
            return Ok(101);
        }
    };
    s.remember_place();
    ui.close()?;
    if code == 0 || s.quit {
        s.cleanup();
    }
    if code == 0
        && let Some(w) = &s.written
    {
        let _ = writeln!(io::stdout(), "{w}");
    }
    Ok(code)
}

/// The background work of one frame, shared by the terminal and GUI loops:
/// returns `(dirty, acted)`: anything changed (a redraw is due), and whether
/// Claude's tool calls or typing ran (which counts as activity).
pub fn tick_session(
    s: &mut Session,
    remote: Option<&crate::remote::Remote>,
    checked: &mut Instant,
) -> (bool, bool) {
    let mut dirty = false;
    let mut acted = false;
    if checked.elapsed() >= AUTOREAD {
        *checked = Instant::now();
        if s.auto_read() {
            s.hl.invalidate(0);
            dirty = true;
        }
    }
    if s.tick_magit() {
        dirty = true;
    }
    if s.tick_claude() {
        dirty = true;
    }
    if s.tick_terms() {
        dirty = true;
    }
    // Claude's tool calls; keys are typed a frame at a time, as you
    // would, and the next call waits until they're done.
    let calls: Vec<_> = match s.typing {
        Some(_) => vec![],
        None => remote.into_iter().flat_map(|r| r.take()).collect(),
    };
    let called = !calls.is_empty();
    for (tool, args, reply) in calls {
        s.remote(&tool, &args, reply);
    }
    if called | s.tick_typing() {
        if let Some(d) = s.ed.buf.take_dirty_from() {
            s.hl.invalidate(d);
        }
        s.win_mut().view.last_click = None;
        s.win_mut().view.detached = false;
        acted = true;
        dirty = true;
    }
    if s.reloaded {
        s.reloaded = false;
        // Highlighting and scroll belong to the buffer now (`Session::show`).
        s.ed.nearby = nearby::Nearby::new(s.ed.path.clone());
        dirty = true;
    }
    // Picker results from background threads, or a grep due to start.
    if crate::pick::tick(&mut s.ed) {
        s.win_mut().view.last_click = None;
        dirty = true;
    }
    // A definition search may have found where to jump.
    if let Some(eff) = s.ed.pending_effect.take() {
        s.perform(eff);
        dirty = true;
    }
    // Git marks after an edit (or once the staged text has loaded),
    // diffed on a thread: they may come a tick after the edit.
    dirty |= s.ed.git.refresh(&s.ed.buf);
    let msg = s.ed.msg.clone();
    s.maybe_swap(Instant::now());
    dirty |= s.ed.msg != msg;
    (dirty, acted)
}

fn event_loop(
    ui: &mut Ui,
    s: &mut Session,
    cfg: &Config,
    leftover: Option<SwapInfo>,
    stop: &AtomicBool,
    remote: Option<&crate::remote::Remote>,
) -> Result<i32> {
    if let Some(info) = leftover {
        match ask_swap(ui, s, cfg, &info, None)? {
            SwapChoice::Cancel => {
                s.no_swap = true;
                return Ok(0);
            }
            SwapChoice::ReadOnly => {
                s.ed.readonly = true;
                s.no_swap = true;
                s.ed.set_msg("opened read-only");
            }
            SwapChoice::Recover => {
                s.recover(info);
                s.hl.set_file(
                    s.ed.path.as_deref().or(s.ed.syntax_path.as_deref()),
                    &s.ed.buf,
                );
            }
            SwapChoice::Delete => {
                s.discard_swap();
                s.ed.msg = None;
            }
        }
    }
    // The swap file marks the file as open for the whole session.
    s.lock();
    // Draw only when something changed: an idle fred costs no CPU and sends
    // nothing to the terminal (which matters over SSH).
    let mut dirty = true;
    let mut checked = Instant::now();
    let mut active = Instant::now();
    // Your keys while Claude types, for after: the two never mix.
    let mut held: Vec<Event> = vec![];
    // Where they were typed (buffer, mode): only replayed there.
    let mut held_at = None;
    loop {
        // A `Space` left waiting shows what can follow it.
        if !s.which_key && active.elapsed() >= WHICH_KEY && crate::vim::which_key(&s.ed).is_some() {
            s.which_key = true;
            dirty = true;
        }
        if dirty {
            ui.draw(s, cfg)?;
            // Keep drawing while visible lines are still being highlighted.
            dirty = s.hl_incomplete;
        }
        // SIGTERM/SIGHUP, or a terminal that went away without a SIGHUP
        // (crossterm then spins reading end-of-file at 100% CPU).
        if stop.load(Ordering::Relaxed) || tty_hung_up() {
            s.write_swap();
            return Ok(1);
        }
        let mut resized = false;
        let busy = dirty
            || active.elapsed() < IDLE_AFTER
            || matches!(s.ed.mode, Mode::Pick(_))
            || s.working();
        let tick = match () {
            // Quick to echo what you type in a terminal.
            _ if s.in_terminal() && active.elapsed() < IDLE_AFTER => TERM_TICK,
            _ if s.typing.is_some() => TYPE_TICK,
            _ if busy => TICK,
            _ => IDLE_TICK,
        };
        if event::poll(tick)? {
            active = Instant::now();
            dirty = true;
            loop {
                let ev = event::read()?;
                // A picker's wheel is just Up/Down: a burst of them is one
                // frame, not one frame each lagging behind the wheel.
                let picker_wheel = matches!(s.ed.mode, Mode::Pick(_))
                    && matches!(
                        ev,
                        Event::Mouse(m) if matches!(
                            m.kind,
                            event::MouseEventKind::ScrollUp | event::MouseEventKind::ScrollDown
                        )
                    );
                let redraw_view =
                    !picker_wheel && matches!(ev, Event::Mouse(_) | Event::Resize(..));
                if s.typing.is_some() && !matches!(ev, Event::Resize(..)) {
                    match ev {
                        Event::Key(k) if map_key(k) == Some(Key::ctrl('c')) => s.stop_typing(),
                        Event::Key(_) | Event::Paste(_) => {
                            held_at.get_or_insert((s.cur, std::mem::discriminant(&s.ed.mode)));
                            held.push(ev);
                        }
                        // shortcut: clicks and scrolls while Claude types are dropped.
                        _ => {}
                    }
                    if !event::poll(BATCH)? {
                        break;
                    }
                    continue;
                }
                // Terminal mode: keys and pastes go to the shell whole.
                if s.in_terminal() && s.ed.menu.is_none() {
                    let typed = match &ev {
                        Event::Key(k) => {
                            s.term_key(*k);
                            true
                        }
                        Event::Paste(text) => {
                            s.term_paste(text);
                            true
                        }
                        _ => false,
                    };
                    if typed {
                        if !event::poll(BATCH)? {
                            break;
                        }
                        continue;
                    }
                }
                if let Event::Key(k) = ev
                    && map_key(k) == Some(Key::ctrl('z'))
                {
                    suspend(ui, s)?;
                    break;
                }
                match ev {
                    Event::Mouse(m) => {
                        if let Some(area) = ui.area {
                            s.mouse(area, m);
                        }
                    }
                    ev => {
                        let keep_view = s.ed.zap.is_some();
                        let keyboard =
                            matches!(ev, Event::Key(_) | Event::Paste(_) | Event::Resize(..));
                        if keyboard {
                            s.win_mut().view.last_click = None;
                        }
                        step(s, ev, &mut resized);
                        if keyboard
                            && !keep_view
                            && s.ed.zap.is_none()
                            && s.ed.vim.pending != [Key::ch(' ')]
                        {
                            s.win_mut().view.detached = false;
                        }
                    }
                }
                // Synchronize the viewport snapshot before handling keys that
                // follow mouse scrolling or a terminal resize in the same batch.
                if s.quit || redraw_view || !event::poll(BATCH)? {
                    break;
                }
            }
        }
        if s.quit {
            return Ok(s.exit_code);
        }
        let (changed, acted) = tick_session(s, remote, &mut checked);
        if acted {
            active = Instant::now();
        }
        dirty |= changed;
        if s.typing.is_none() && !held.is_empty() {
            let keys = std::mem::take(&mut held);
            // Claude moved you (another buffer, or out of Insert mode): keys meant
            // for where you were would run as commands where it left you.
            if held_at.take() == Some((s.cur, std::mem::discriminant(&s.ed.mode))) {
                for ev in keys {
                    step(s, ev, &mut resized);
                }
            } else {
                let n = keys.len();
                s.ed.set_err(format!(
                    "Claude moved you: {n} keys you typed meanwhile were dropped"
                ));
            }
            dirty = true;
        }
        if let Some(inv) = s.pending_git.take() {
            run_git(ui, s, inv)?;
            dirty = true;
        }
        if let Some(cmd) = s.pending_shell.take() {
            run_shell(ui, s, &cmd)?;
            // Dired's `!` may have changed the directory.
            crate::dired::refresh(&mut s.ed);
            dirty = true;
        }
        if let Some((r, prompt, explain)) = s.pending_ai.take() {
            ask_claude(ui, s, cfg, r, prompt, explain)?;
            dirty = true;
        }
        if let Some(pe) = s.pending_edit.clone() {
            let name = pe.path.display().to_string();
            let choice = ask_swap(ui, s, cfg, &pe.info, Some(&name))?;
            s.resolve_edit(choice);
            dirty = true;
        }
        let rows = terminal::size()?.1;
        let shown = (ui.height as usize).saturating_sub(2);
        // A picker gets the full configured height, whatever the file's size.
        let lines = match s.ed.mode {
            Mode::Pick(_) => usize::MAX,
            _ => s.ed.line_count().max(shown),
        };
        let want = window_height(cfg.height, lines, rows);
        // Fullscreen never grows (its height isn't tracked): without the
        // `!ui.full`, an open picker redrew every tick.
        if resized || (!ui.full && want > ui.height) {
            ui.rebuild(want)?;
            dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use event::KeyCode as C;

    #[test]
    fn fullscreen_when_the_file_outgrows_the_inline_window() {
        use crate::buffer::Buffer;
        use crate::editor::Editor;
        let lines = |n: usize| Editor::new(Buffer::from_text(&"x\n".repeat(n)));
        let args = Args::default();
        // Fullscreen by default, whatever the size.
        assert!(use_fullscreen(&args, &Config::default(), &lines(1), 40));
        let cfg = Config {
            fullscreen: None,
            ..Config::default()
        };
        // "auto", default height 12: 12 lines fit inline, 13 don't.
        assert!(!use_fullscreen(&args, &cfg, &lines(12), 40));
        assert!(use_fullscreen(&args, &cfg, &lines(13), 40));
        // A short terminal shows fewer lines inline.
        assert!(use_fullscreen(&args, &cfg, &lines(8), 10));
        let inline = Args {
            inline: true,
            ..Args::default()
        };
        assert!(!use_fullscreen(&inline, &cfg, &lines(500), 40));
        let full = Args {
            fullscreen: true,
            ..Args::default()
        };
        assert!(use_fullscreen(&full, &cfg, &lines(1), 40));
        let never = Config {
            fullscreen: Some(false),
            ..Config::default()
        };
        assert!(!use_fullscreen(&args, &never, &lines(500), 40));
        let always = Config {
            fullscreen: Some(true),
            ..Config::default()
        };
        assert!(use_fullscreen(&args, &always, &lines(1), 40));
        let max = Config {
            height: usize::MAX,
            fullscreen: None,
            ..Config::default()
        };
        assert!(!use_fullscreen(&args, &max, &lines(30), 40));
        assert!(use_fullscreen(&args, &max, &lines(37), 40));
    }

    fn ev(code: C, m: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, m)
    }

    #[test]
    fn maps_keys() {
        assert_eq!(
            map_key(ev(C::Char('r'), KeyModifiers::CONTROL)),
            Some(Key::ctrl('r'))
        );
        assert_eq!(
            map_key(ev(C::Char('R'), KeyModifiers::SHIFT)),
            Some(Key::ch('R'))
        );
        assert_eq!(
            map_key(ev(C::Tab, KeyModifiers::SHIFT)),
            Some(Key::new(KeyCode::BackTab))
        );
        assert_eq!(
            map_key(ev(C::Char('['), KeyModifiers::CONTROL)),
            Some(Key::new(KeyCode::Esc))
        );
        assert_eq!(
            map_key(ev(C::Enter, KeyModifiers::SHIFT)),
            Some(Key::with(KeyCode::Enter, "S"))
        );
        assert_eq!(
            map_key(ev(C::Esc, KeyModifiers::NONE)),
            Some(Key::new(KeyCode::Esc))
        );
        assert_eq!(
            map_key(ev(C::Char('g'), KeyModifiers::CONTROL)),
            Some(Key::new(KeyCode::Esc))
        );
        let mut release = ev(C::Char('a'), KeyModifiers::NONE);
        release.kind = KeyEventKind::Release;
        assert_eq!(map_key(release), None);
        assert_eq!(map_key(ev(C::F(1), KeyModifiers::NONE)), None);
    }

    #[test]
    fn alt_key_is_esc_then_key() {
        // Esc batched with the next key (SSH, tmux) arrives as Alt+key.
        assert_eq!(
            map_keys(ev(C::Char(':'), KeyModifiers::ALT)),
            vec![Key::new(KeyCode::Esc), Key::ch(':')]
        );
        assert_eq!(
            map_keys(ev(C::Char('d'), KeyModifiers::ALT | KeyModifiers::CONTROL)),
            vec![Key::new(KeyCode::Esc), Key::ctrl('d')]
        );
        assert_eq!(
            map_keys(ev(C::Char('x'), KeyModifiers::NONE)),
            vec![Key::ch('x')]
        );
    }

    #[test]
    fn ages() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        assert_eq!(ago(now - 5), "5s ago");
        assert_eq!(ago(now - 180), "3m ago");
        assert_eq!(ago(now - 7200), "2h ago");
    }
}
