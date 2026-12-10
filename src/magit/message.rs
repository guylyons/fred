//! git-commit.el in Fred's commit draft: message history, trailers and
//! magit-diff-while-committing.
use super::Action;
use super::repo::Repo;
use crate::{
    editor::{Editor, Mode},
    ex::ExEffect,
    key::{Key, KeyCode},
};

/// The trailer keys git-commit binds under C-c (git-commit-redundant-bindings).
fn trailer_for(k: Key) -> Option<&'static str> {
    if k.alt && k.code == KeyCode::Char('i') {
        return Some("Suggested-by");
    }
    if !k.ctrl && !k.is(KeyCode::Enter) {
        return None;
    }
    let c = match k.code {
        KeyCode::Char(c) => Some(c),
        _ => None,
    };
    Some(match (c, k.is(KeyCode::Enter)) {
        (_, true) | (Some('m'), _) => "Modified-by",
        (Some('a'), _) => "Acked-by",
        (Some('o'), _) => "Cc",
        (Some('p'), _) => "Reported-by",
        (Some('r'), _) => "Reviewed-by",
        (Some('s'), _) => "Signed-off-by",
        (Some('t'), _) => "Tested-by",
        _ => return None,
    })
}

/// Default list of trailers recognized by `git-commit-trailers`.
pub const DEFAULT_TRAILERS: &[&str] = &[
    "Acked-by",
    "Modified-by",
    "Reviewed-by",
    "Signed-off-by",
    "Tested-by",
    "Cc",
    "Reported-by",
    "Suggested-by",
    "Co-authored-by",
    "Co-developed-by",
];

/// Configured list of Git trailers (`git-commit-trailers`).
pub fn known_trailers() -> Vec<String> {
    super::options::strings("git-commit-trailers", DEFAULT_TRAILERS)
}

/// Configured Git comment character (`core.commentChar`, default `'#'`).
pub fn comment_char(repo: Option<&Repo>) -> char {
    let Some(repo) = repo else {
        return '#';
    };
    repo.read(&["config", "--get", "core.commentChar"])
        .ok()
        .and_then(|o| {
            let s = String::from_utf8_lossy(&o).trim().to_owned();
            if s.is_empty() || s.eq_ignore_ascii_case("auto") {
                None
            } else {
                s.chars().next()
            }
        })
        .unwrap_or('#')
}

/// Exact upstream scissors match: `^<cc> -+ >8 -+$`.
pub fn is_scissors(line: &str, cc: char) -> bool {
    let Some(rest) = line.strip_prefix(cc) else {
        return false;
    };
    let Some(rest) = rest.strip_prefix(' ') else {
        return false;
    };
    let Some((left, right)) = rest.split_once(" >8 ") else {
        return false;
    };
    !left.is_empty()
        && left.bytes().all(|b| b == b'-')
        && !right.is_empty()
        && right.bytes().all(|b| b == b'-')
}

/// Upstream `git-commit--trailer-regexp`: returns `Some((token_with_colon, value))`
/// when `line` starts with a known trailer from `git-commit-trailers`, or with
/// `[-a-zA-Z]+: Name <email>`.
pub fn match_trailer_line<'a>(line: &'a str, known: &[String]) -> Option<(&'a str, &'a str)> {
    let (token, rest) = line.split_once(':')?;
    if !rest.starts_with(' ') || token.is_empty() {
        return None;
    }
    if known.iter().any(|k| k == token) {
        return Some((&line[..token.len() + 1], rest));
    }
    if token.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-') {
        let val = rest.trim_start();
        if let Some((name, email_rest)) = val.split_once('<')
            && !name.trim().is_empty()
            && email_rest.ends_with('>')
            && email_rest.len() > 1
            && !email_rest[..email_rest.len() - 1].trim().is_empty()
            && !email_rest[..email_rest.len() - 1].contains(['<', '>'])
        {
            return Some((&line[..token.len() + 1], rest));
        }
    }
    None
}

/// git-commit-self-ident: "Name <email>", resolving name and email
/// independently (GIT_AUTHOR_*, GIT_COMMITTER_*, EMAIL, user.*, then
/// `git var GIT_COMMITTER_IDENT`).
pub fn ident(repo: &Repo) -> String {
    let env = |k: &str| {
        std::env::var(k)
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
    };
    let git_cfg = |k: &str| {
        repo.read(&["config", "--get", k])
            .ok()
            .map(|o| String::from_utf8_lossy(&o).trim().to_owned())
            .filter(|s| !s.is_empty())
    };
    let fallback_ident = || {
        repo.read(&["var", "GIT_COMMITTER_IDENT"])
            .ok()
            .map(|o| {
                let s = String::from_utf8_lossy(&o).trim().to_owned();
                let mut parts: Vec<&str> = s.rsplitn(3, ' ').collect();
                parts.pop().unwrap_or("").to_owned()
            })
            .filter(|s| !s.is_empty())
    };
    let mut name = env("GIT_AUTHOR_NAME")
        .or_else(|| env("GIT_COMMITTER_NAME"))
        .or_else(|| git_cfg("user.name"));
    let mut email = env("GIT_AUTHOR_EMAIL")
        .or_else(|| env("GIT_COMMITTER_EMAIL"))
        .or_else(|| env("EMAIL"))
        .or_else(|| git_cfg("user.email"));
    if (name.is_none() || email.is_none())
        && let Some(id) = fallback_ident()
    {
        if let Some((n, rest)) = id.rsplit_once('<')
            && let Some(e) = rest.strip_suffix('>')
        {
            if name.is_none() && !n.trim().is_empty() {
                name = Some(n.trim().to_owned());
            }
            if email.is_none() && !e.trim().is_empty() {
                email = Some(e.trim().to_owned());
            }
        } else if name.is_none() && email.is_none() {
            return id;
        }
    }
    match (name, email) {
        (Some(n), Some(e)) => format!("{n} <{e}>"),
        (Some(n), None) => n,
        (None, Some(e)) => format!("<{e}>"),
        (None, None) => String::new(),
    }
}

/// Replace the whole buffer (one undo step), keeping the cursor at the top.
pub fn replace_text(ed: &mut Editor, text: &str) {
    replace_all(ed, text);
}
fn replace_all(ed: &mut Editor, text: &str) {
    let lines: Vec<String> = text
        .trim_end_matches('\n')
        .split('\n')
        .map(str::to_owned)
        .collect();
    let pos = (ed.cur.line, ed.cur.byte);
    ed.undo.begin(pos);
    if let Some((edit, _)) = ed.buf.splice_edit(0, ed.buf.len_lines(), &lines) {
        let inverse = ed.buf.apply(edit);
        ed.undo.record(inverse);
    }
    ed.undo.end(pos);
    ed.set_cursor(0, 0);
}

/// git-commit-insert-trailer: append "KEY: VALUE" with git interpret-trailers,
/// keeping a blank summary line on an empty draft and preserving cursor position.
pub fn insert_trailer(ed: &mut Editor, key: &str, value: &str) {
    let Some(repo) = ed.commit_repo.clone() else {
        return;
    };
    let value = match value.trim() {
        "" => ident(&repo),
        v => v.to_owned(),
    };
    if value.is_empty() || value.contains('\n') {
        return ed.set_err("A trailer value is required");
    }
    let cc = comment_char(Some(&repo));
    let orig_pos = (ed.cur.line, ed.cur.byte);
    let text = ed.buf.text();
    // On an empty/comment-only buffer OR a trailer-only buffer (leading blank line
    // followed only by trailers), preserve the leading blank summary line so the
    // trailer never becomes the commit summary line (git-commit.el:1038-1040).
    let known = known_trailers();
    let first_non_blank = text
        .lines()
        .take_while(|l| !is_scissors(l, cc))
        .find(|l| !l.starts_with(cc) && !l.trim().is_empty());
    let trailer_only = text.starts_with('\n')
        && first_non_blank.is_some_and(|l| match_trailer_line(l, &known).is_some());
    let needs_blank_summary = first_non_blank.is_none() || trailer_only;
    let input = if needs_blank_summary && !text.starts_with('\n') {
        format!("\n{text}")
    } else {
        text
    };
    match repo.run(
        &[
            "interpret-trailers".into(),
            "--trailer".into(),
            format!("{key}: {value}").into(),
        ],
        Some(input.as_bytes()),
    ) {
        Ok(out) => {
            let mut out_s = String::from_utf8_lossy(&out).into_owned();
            if needs_blank_summary && !out_s.starts_with('\n') {
                out_s.insert(0, '\n');
            }
            replace_all(ed, &out_s);
            let line = orig_pos.0.min(ed.buf.len_lines().saturating_sub(1));
            let byte = orig_pos.1.min(ed.buf.line(line).len());
            ed.set_cursor(line, byte);
        }
        Err(e) => ed.set_err(e),
    }
}

/// Validate a "NAME <EMAIL>" identity for `git-commit-read-ident`, or return
/// `ident(repo)` when the user accepts the empty default.
pub fn insert_trailer_ident(ed: &mut Editor, key: &str, value: &str) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return insert_trailer(ed, key, "");
    }
    if let Some((name, rest)) = trimmed.split_once('<')
        && !name.trim().is_empty()
        && rest.ends_with('>')
        && rest.len() > 1
        && !rest[..rest.len() - 1].trim().is_empty()
        && !rest[..rest.len() - 1].contains(['<', '>'])
    {
        let normalized = format!("{} <{}>", name.trim(), rest[..rest.len() - 1].trim());
        insert_trailer(ed, key, &normalized);
    } else {
        ed.set_err("Invalid input (expected \"Name <email>\")");
    }
}

/// log-edit-comment-ring, kept per repository (git-commit-save-message).
fn ring_path(repo: &Repo) -> Option<std::path::PathBuf> {
    // git-commit-use-local-message-ring nil: one ring for all repositories
    // (tests keep theirs local).
    if !super::options::flag("git-commit-use-local-message-ring", cfg!(test)) {
        let dir = crate::config::config_path().parent()?.to_path_buf();
        let _ = std::fs::create_dir_all(&dir);
        return Some(dir.join("magit-message-ring"));
    }
    let p = repo
        .read(&["rev-parse", "--git-path", "fred-message-ring"])
        .ok()?;
    Some(repo.root.join(String::from_utf8_lossy(&p).trim()))
}
pub fn saved_messages(repo: &Repo) -> Vec<String> {
    ring_path(repo)
        .and_then(|p| std::fs::read(p).ok())
        .map(|b| {
            String::from_utf8_lossy(&b)
                .split('\0')
                .filter(|m| !m.trim().is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}
/// git-commit-buffer-message: without comment lines and the scissors
/// section, outer blank lines trimmed; None when nothing is left.
pub fn buffer_message(text: &str) -> Option<String> {
    buffer_message_with_cc(text, '#')
}
pub fn buffer_message_with_cc(text: &str, cc: char) -> Option<String> {
    let mut out = vec![];
    for line in text.lines() {
        if is_scissors(line, cc) {
            break;
        }
        if !line.starts_with(cc) {
            out.push(line);
        }
    }
    let s = out.join("\n");
    let s = s.trim_matches('\n');
    (!s.trim().is_empty()).then(|| format!("{s}\n"))
}
/// git-commit-check-style-conventions: the questions this message raises
/// under git-commit-finish-query-functions, git-commit-style-convention-checks,
/// and git-commit-summary-max-length.
pub fn style_questions(text: &str) -> Vec<String> {
    style_questions_with(text, '#', true)
}
pub fn style_questions_for(ed: &Editor) -> Vec<String> {
    // Upstream `git-commit-need-summary-line`: notes don't require a summary line.
    let need_summary = !ed
        .path
        .as_deref()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "NOTES_EDITMSG");
    let cc = comment_char(ed.commit_repo.as_ref());
    style_questions_with(&ed.buf.text(), cc, need_summary)
}
pub fn style_questions_with(text: &str, cc: char, need_summary: bool) -> Vec<String> {
    if !need_summary {
        return vec![];
    }
    // git-commit-finish-query-functions: skip style checks if removed from the list.
    let query_fns = super::options::strings(
        "git-commit-finish-query-functions",
        &["git-commit-check-style-conventions"],
    );
    if !query_fns
        .iter()
        .any(|f| f == "git-commit-check-style-conventions")
    {
        return vec![];
    }
    let checks = super::options::strings(
        "git-commit-style-convention-checks",
        &["non-empty-second-line"],
    );
    let max = super::options::int("git-commit-summary-max-length", 68).max(0) as usize;
    // Match upstream `git-commit-summary-regexp`: skip leading empty/comment lines,
    // stop at scissors, and check the *raw* immediately following line so a comment
    // line on line 2 does not falsely trigger non-empty-second-line.
    let raw: Vec<&str> = text.lines().take_while(|l| !is_scissors(l, cc)).collect();
    let Some(summary_idx) = raw
        .iter()
        .position(|l| !l.starts_with(cc) && !l.trim().is_empty())
    else {
        return vec![];
    };
    let summary = raw[summary_idx];
    let mut out = vec![];
    if checks.iter().any(|c| c == "overlong-summary-line") && summary.chars().count() > max {
        out.push("Summary line is too long.  Commit anyway? (y or n) ".to_owned());
    }
    if checks.iter().any(|c| c == "non-empty-second-line")
        && raw
            .get(summary_idx + 1)
            .is_some_and(|l| !l.starts_with(cc) && !l.trim().is_empty())
    {
        out.push("Second line is not empty.  Commit anyway? (y or n) ".to_owned());
    }
    out
}
/// Push `message` onto the repository's commit-message history ring (newest
/// first, deduplicated, capped at 32 entries).
pub fn push_saved_message(repo: &Repo, message: &str) -> Result<(), String> {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let mut ring = saved_messages(repo);
    ring.retain(|m| m != trimmed);
    ring.insert(0, trimmed.to_owned());
    ring.truncate(32);
    ring_path(repo)
        .ok_or("No git directory".to_owned())
        .and_then(|p| std::fs::write(p, ring.join("\0")).map_err(|e| e.to_string()))
}
/// git-commit-save-message: newest first, without duplicates, at most
/// log-edit-maximum-comment-ring-size (32) entries.
pub fn save_message(ed: &mut Editor) {
    let Some(repo) = ed.commit_repo.clone() else {
        return ed.set_err("Not in a commit message draft");
    };
    let cc = comment_char(Some(&repo));
    let Some(message) = buffer_message_with_cc(&ed.buf.text(), cc) else {
        return ed.set_msg("Only whitespace and/or comments; message not saved");
    };
    match push_saved_message(&repo, &message) {
        Ok(()) => ed.set_msg("Message saved"),
        Err(e) => ed.set_err(e),
    }
}

/// Silently save the current draft message to the message ring (used on finish/cancel).
pub fn save_message_quiet(ed: &Editor) -> bool {
    let Some(repo) = ed.commit_repo.as_ref() else {
        return false;
    };
    let cc = comment_char(Some(repo));
    let Some(message) = buffer_message_with_cc(&ed.buf.text(), cc) else {
        return false;
    };
    push_saved_message(repo, &message).is_ok()
}

/// Replace only the message portion above the first comment line (`^<cc>`),
/// preserving Git's instructions/comments/scissors at the bottom of the buffer
/// separated by a blank line.
fn replace_message_body(ed: &mut Editor, msg: &str, cc: char) {
    let current = ed.buf.text();
    let lines: Vec<&str> = current.split('\n').collect();
    if let Some(comment_idx) = lines.iter().position(|l| l.starts_with(cc)) {
        let mut combined = msg.trim_end_matches('\n').to_owned();
        if !combined.is_empty() {
            combined.push_str("\n\n");
        }
        combined.push_str(&lines[comment_idx..].join("\n"));
        replace_all(ed, &combined);
    } else {
        replace_all(ed, msg);
    }
}

/// Save the draft's edited non-empty message to the ring before overwriting it
/// during history navigation, returning `true` if a new entry was prepended.
fn save_edited_before_replace(repo: &Repo, current: &str, cc: char, ring: &[String]) -> bool {
    let Some(msg) = buffer_message_with_cc(current, cc) else {
        return false;
    };
    let trimmed = msg.trim();
    if trimmed.is_empty() || ring.iter().any(|m| m == trimmed) {
        return false;
    }
    push_saved_message(repo, trimmed).is_ok()
}

fn history_ring(repo: &Repo) -> Vec<String> {
    let mut ring = saved_messages(repo)
        .into_iter()
        .map(|m| m.trim().to_owned())
        .collect::<Vec<_>>();
    let log: Vec<String> = repo
        .read(&["log", "-n", "50", "--format=%B%x00"])
        .map(|o| {
            String::from_utf8_lossy(&o)
                .split('\0')
                .map(|m| m.trim().to_owned())
                .filter(|m| !m.is_empty())
                .collect()
        })
        .unwrap_or_default();
    for m in log {
        if !ring.contains(&m) {
            ring.push(m);
        }
    }
    ring
}

/// git-commit-prev-message / -next-message: saved messages, then recent
/// commit messages, preserving comments at the bottom of the draft.
pub fn cycle(ed: &mut Editor, older: bool) {
    let Some(repo) = ed.commit_repo.clone() else {
        return ed.set_err("Not in a commit message draft");
    };
    let cc = comment_char(Some(&repo));
    let ring = history_ring(&repo);
    let next = match (ed.commit_history.as_ref().map(|h| h.0), older) {
        (None, true) => Some(0),
        (None, false) => return ed.set_err("No next message"),
        (Some(i), true) if i + 1 < ring.len() => Some(i + 1),
        (Some(_), true) => return ed.set_err("No previous message"),
        (Some(0), false) => None,
        (Some(i), false) => Some(i - 1),
    };
    let original = match ed.commit_history.take() {
        Some((_, o)) => o,
        None => ed.buf.text(),
    };
    match next {
        Some(i) => {
            let Some(m) = ring.get(i).cloned() else {
                return ed.set_err("No previous message");
            };
            let current = ed.buf.text();
            let shifted = usize::from(save_edited_before_replace(&repo, &current, cc, &ring));
            replace_message_body(ed, &m, cc);
            ed.commit_history = Some((i + shifted, original));
            ed.set_msg(format!("Comment {}", i + 1));
        }
        None => replace_all(ed, &original),
    }
}

/// Prompt for `git-commit-search-message-backward` / `-forward`.
pub fn prompt_search(ed: &mut Editor, older: bool) {
    if ed.commit_repo.is_none() {
        return ed.set_err("Not in a commit message draft");
    }
    let last = ed.commit_search_last.clone().unwrap_or_default();
    ed.magit_prompt = Some(super::Prompt::CommitSearch(older));
    ed.open_cmdline('=', "");
    if let Mode::Command(cl) = &mut ed.mode {
        cl.prompt = if last.is_empty() {
            "Comment substring: ".to_owned()
        } else {
            format!("Comment substring (default {last}): ")
        };
    }
}

/// Execute `git-commit-search-message-backward` (`older = true`) or `-forward`.
pub fn search_message(ed: &mut Editor, older: bool, query: &str) {
    let Some(repo) = ed.commit_repo.clone() else {
        return ed.set_err("Not in a commit message draft");
    };
    let query = if query.is_empty() {
        ed.commit_search_last.clone().unwrap_or_default()
    } else {
        ed.commit_search_last = Some(query.to_owned());
        query.to_owned()
    };
    if query.is_empty() {
        return ed.set_err("No search string");
    }
    let cc = comment_char(Some(&repo));
    let ring = history_ring(&repo);
    let re = regex::Regex::new(&query).ok();
    let q_lower = query.to_lowercase();
    let matches =
        |m: &str| re.as_ref().is_some_and(|r| r.is_match(m)) || m.to_lowercase().contains(&q_lower);
    let cur = ed.commit_history.as_ref().map(|h| h.0);
    let found = if older {
        let start = cur.map_or(0, |i| i + 1);
        (start..ring.len())
            .find(|&i| matches(&ring[i]))
            .or_else(|| (0..start.min(ring.len())).find(|&i| matches(&ring[i])))
    } else {
        match cur {
            Some(i) if i > 0 => (0..i)
                .rev()
                .find(|&j| matches(&ring[j]))
                .or_else(|| (i..ring.len()).rev().find(|&j| matches(&ring[j]))),
            _ => (0..ring.len()).rev().find(|&j| matches(&ring[j])),
        }
    };
    let Some(idx) = found else {
        return ed.set_err(format!("No matching comment for {query:?}"));
    };
    let original = match ed.commit_history.take() {
        Some((_, o)) => o,
        None => ed.buf.text(),
    };
    let current = ed.buf.text();
    let shifted = usize::from(save_edited_before_replace(&repo, &current, cc, &ring));
    replace_message_body(ed, &ring[idx], cc);
    ed.commit_history = Some((idx + shifted, original));
    ed.set_msg(format!("Comment {}", idx + 1));
}

/// Keys in a commit draft (git-commit-mode-map under evil-collection; works in
/// both Normal and Insert mode for C-c chords and M-p/M-n/M-k/M-j).
pub fn key(ed: &mut Editor, k: Key) -> bool {
    if ed.commit_repo.is_none()
        || ed.magit.is_some()
        || !matches!(ed.mode, Mode::Normal | Mode::Insert)
    {
        return false;
    }
    if ed.vim.pending == [Key::ctrl('c')] {
        ed.vim.pending.clear();
        if k == Key::ctrl('c') {
            ed.mode = Mode::Normal;
            ed.pending_effect = Some(ExEffect::Magit(Action::Commit));
        } else if k == Key::ctrl('k') {
            ed.mode = Mode::Normal;
            ed.pending_effect = Some(ExEffect::Magit(Action::CommitAbort));
        } else if k == Key::ctrl('d') {
            ed.mode = Mode::Normal;
            ed.pending_effect = Some(ExEffect::Magit(Action::DiffWhileCommitting));
        } else if k == Key::ctrl('i') || k.is(KeyCode::Tab) {
            ed.mode = Mode::Normal;
            ed.pending_effect = Some(ExEffect::Magit(Action::Menu('&')));
        } else if let Some(key) = trailer_for(k)
            && !matches!(key, "Cc" | "Reported-by" | "Suggested-by")
        {
            // git-commit-get-ident: your own name and email.
            insert_trailer(ed, key, "");
        } else if let Some(key) = trailer_for(k) {
            super::prompt(ed, super::Prompt::Trailer(key));
        } else if k.alt && matches!(k.code, KeyCode::Char('p' | 'n')) {
            prompt_search(ed, k.code == KeyCode::Char('p'));
        } else if k.alt && k.code == KeyCode::Char('s') {
            save_message(ed);
        } else if k == Key::ctrl('w') {
            pop_revision_stack(ed);
        } else {
            // Not a git-commit key: it keeps its usual meaning.
            return false;
        }
        return true;
    }
    if ed.vim.pending.is_empty() && k == Key::ctrl('c') {
        ed.vim.pending = vec![k];
        return true;
    }
    // gk previous message, gj next (evil-collection, Normal mode); M-p/M-n/M-k/M-j in Normal & Insert.
    let c = match k.code {
        KeyCode::Char(c) => Some(c),
        _ => None,
    };
    let older = match (ed.mode == Mode::Normal, ed.vim.pending.as_slice(), c, k.alt) {
        // git-commit-mode-map's M-p / M-n, evil-collection's M-k / M-j.
        (_, [], Some('k' | 'p'), true) => Some(true),
        (_, [], Some('j' | 'n'), true) => Some(false),
        (true, [g], Some('k'), false) if *g == Key::ch('g') => Some(true),
        (true, [g], Some('j'), false) if *g == Key::ch('g') => Some(false),
        _ => None,
    };
    if let Some(older) = older {
        ed.vim.pending.clear();
        cycle(ed, older);
        return true;
    }
    false
}

/// magit-diff--modified-defuns, adapted: Git's hunk-header function context
/// (its xfuncname, from a -U0 diff) stands in for Emacs's which-function.
pub fn modified_defuns(diff: &[u8]) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = vec![];
    let mut old = String::new();
    for line in String::from_utf8_lossy(diff).lines() {
        if line.starts_with("diff --git ") {
            old.clear();
        } else if let Some(f) = line.strip_prefix("--- a/") {
            old = f.to_owned();
        } else if let Some(f) = line.strip_prefix("+++ ") {
            let file = f.strip_prefix("b/").map_or(old.clone(), str::to_owned);
            out.push((file, vec![]));
        } else if line.starts_with("@@ ")
            && let Some((_, ctx)) = line[3..].split_once(" @@")
            && let Some(name) = defun_name(ctx.trim())
            && let Some((_, defs)) = out.last_mut()
            && !defs.contains(&name)
        {
            defs.push(name);
        }
    }
    out
}
/// The function a hunk changes: the nearest context line above its first
/// change that starts a definition by Git's default funcname rule (a
/// letter, `_` or `$` in column 0), else the header's own context.
pub fn hunk_defun<'a>(hunk: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let mut lines = hunk.into_iter();
    let header = lines.next()?;
    let mut context = vec![];
    for l in lines {
        if l.starts_with(['+', '-']) {
            break;
        }
        context.push(l.strip_prefix(' ').unwrap_or(l));
    }
    let starts_def = |l: &&&str| l.starts_with(|c: char| c.is_alphabetic() || c == '_' || c == '$');
    if let Some(def) = context.iter().rev().find(starts_def) {
        return defun_name(def.trim());
    }
    let (_, ctx) = header.get(3..)?.split_once(" @@")?;
    defun_name(ctx.trim())
}
/// The name in a function header line: the identifier before its first
/// parameter list, else the line itself.
pub fn defun_name(header: &str) -> Option<String> {
    if header.is_empty() {
        return None;
    }
    let ident = |c: char| c.is_alphanumeric() || "_-:.$!?*<>".contains(c);
    for (i, _) in header.match_indices('(').filter(|(i, _)| *i > 0) {
        let before = header[..i].trim_end();
        let start = before
            .char_indices()
            .rev()
            .take_while(|(_, c)| ident(*c))
            .last()
            .map(|(j, _)| j);
        if let Some(j) = start {
            return Some(before[j..].to_owned());
        }
    }
    Some(header.trim_end_matches(['{', ':', ' ']).to_owned())
}
/// git-commit-insert-changelog-gnu (true) and -plain.
pub fn changelog(entries: &[(String, Vec<String>)], gnu: bool) -> Vec<String> {
    let mut out = vec![];
    for (file, defs) in entries {
        if gnu {
            if defs.is_empty() {
                out.push(format!("* {file}:"));
            }
            for (i, d) in defs.iter().enumerate() {
                out.push(if i == 0 {
                    format!("* {file} ({d}):")
                } else {
                    format!("({d}):")
                });
            }
        } else {
            out.push(format!("{file}:"));
            out.extend(defs.iter().map(|d| format!("  `{d}'")));
        }
    }
    out
}
/// The diff being committed (magit-commit-diff--args): staged changes,
/// HEAD^..HEAD when rewording, HEAD when --all, or since HEAD^ (or empty tree) when amending.
pub fn committing_diff_for(
    repo: &Repo,
    mode: &super::CommitMode,
    commit_args: &[String],
) -> Result<Vec<u8>, String> {
    let mut args = vec![
        "diff",
        "-U0",
        "--no-color",
        "--no-ext-diff",
        "--src-prefix=a/",
        "--dst-prefix=b/",
    ];
    let has_head = repo.read(&["rev-parse", "--verify", "-q", "HEAD"]).is_ok();
    let has_parent = repo.read(&["rev-parse", "--verify", "-q", "HEAD^"]).is_ok();
    let all = commit_args.iter().any(|a| a == "--all");
    match mode {
        super::CommitMode::Reword(_) if has_parent => {
            args.push("HEAD^..HEAD");
        }
        super::CommitMode::Reword(_) => {
            if has_head {
                args.extend(["4b825dc642cb6eb9a060e54bf8d69288fbee4904", "HEAD"]);
            } else {
                args.push("--cached");
            }
        }
        super::CommitMode::Amend(_) if has_parent => {
            if !all {
                args.push("--cached");
            }
            args.push("HEAD^");
        }
        super::CommitMode::Amend(_) => {
            if !all {
                args.push("--cached");
            }
            args.push("4b825dc642cb6eb9a060e54bf8d69288fbee4904");
        }
        super::CommitMode::New => {
            if all && has_head {
                args.push("HEAD");
            } else if has_head {
                args.extend(["--cached", "HEAD"]);
            } else {
                args.push("--cached");
            }
        }
    }
    repo.read(&args)
}
pub fn committing_diff(repo: &Repo, amend: bool) -> Result<Vec<u8>, String> {
    let mode = if amend {
        super::CommitMode::Amend(String::new())
    } else {
        super::CommitMode::New
    };
    committing_diff_for(repo, &mode, &[])
}
/// Insert lines at the cursor line (if empty) or below it in a draft.
fn insert_below(ed: &mut Editor, lines: Vec<String>) {
    if lines.is_empty() {
        return ed.set_msg("No changes");
    }
    let pos = (ed.cur.line, ed.cur.byte);
    let empty_cur = ed.buf.line(ed.cur.line).trim().is_empty();
    let (start, end) = if empty_cur {
        (ed.cur.line, (ed.cur.line + 1).min(ed.buf.len_lines()))
    } else {
        let at = (ed.cur.line + 1).min(ed.buf.len_lines());
        (at, at)
    };
    let n = lines.len();
    ed.undo.begin(pos);
    if let Some((edit, _)) = ed.buf.splice_edit(start, end, &lines) {
        let inverse = ed.buf.apply(edit);
        ed.undo.record(inverse);
    }
    ed.undo.end(pos);
    ed.set_cursor(start + n - 1, 0);
}
/// git-commit-insert-changelog-gnu / -plain and magit-generate-changelog.
pub fn insert_changelog(ed: &mut Editor, gnu: bool) {
    let Some(repo) = ed.commit_repo.clone() else {
        return ed.set_err("Not in a commit message buffer");
    };
    // Upstream `git-commit--modified-defuns`: prefer inline `diff --git` in the buffer if present.
    let buf_text = ed.buf.text();
    let inline = buf_text
        .find("\ndiff --git ")
        .map(|i| &buf_text.as_bytes()[i + 1..])
        .or_else(|| {
            buf_text
                .starts_with("diff --git ")
                .then_some(buf_text.as_bytes())
        });
    if let Some(diff) = inline {
        return insert_below(ed, changelog(&modified_defuns(diff), gnu));
    }
    match committing_diff_for(&repo, &ed.commit_mode, &ed.commit_args) {
        Ok(diff) => insert_below(ed, changelog(&modified_defuns(&diff), gnu)),
        Err(e) => ed.set_err(e),
    }
}
/// magit-commit-add-log-insert: add "* FILE (DEFUN): " to the message's
/// changelog entries (before comments and trailers). Returns the new text
/// and the line to put the cursor on.
pub fn add_log_insert(text: &str, file: &str, defun: Option<&str>) -> (String, usize) {
    add_log_insert_with(text, file, defun, '#')
}
pub fn add_log_insert_with(
    text: &str,
    file: &str,
    defun: Option<&str>,
    cc: char,
) -> (String, usize) {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    // The message body ends before comments and the trailer block.
    let mut end = lines
        .iter()
        .position(|l| l.starts_with(cc))
        .unwrap_or(lines.len());
    while end > 0 && lines[end - 1].trim().is_empty() {
        end -= 1;
    }
    let known = known_trailers();
    let mut start = end;
    while start > 0 && match_trailer_line(&lines[start - 1], &known).is_some() {
        start -= 1;
    }
    if start < end {
        end = start;
        while end > 0 && lines[end - 1].trim().is_empty() {
            end -= 1;
        }
    }
    let head = format!("* {file}");
    let entry = (0..end).find(|&i| {
        lines[i] == format!("{head}:")
            || lines[i].starts_with(&format!("{head}: "))
            || lines[i].starts_with(&format!("{head} ("))
    });
    if let Some(i) = entry {
        let same = defun.is_none_or(|d| lines[i].starts_with(&format!("{head} ({d}):")));
        // The entry's continuation lines run to the next "* " entry.
        let mut j = i + 1;
        while j < end && !lines[j].starts_with("* ") && !lines[j].trim().is_empty() {
            if defun.is_some_and(|d| lines[j].starts_with(&format!("({d}):"))) {
                return (lines.join("\n") + "\n", j);
            }
            j += 1;
        }
        if same {
            return (lines.join("\n") + "\n", i);
        }
        lines.insert(j, format!("({}): ", defun.unwrap_or_default()));
        return (lines.join("\n") + "\n", j);
    }
    let new = match defun {
        Some(d) => format!("{head} ({d}): "),
        None => format!("{head}: "),
    };
    // After the last entry block, else after the summary and a blank line.
    let last = (0..end)
        .rev()
        .find(|&i| lines[i].starts_with("* ") || lines[i].starts_with('('));
    let at = match last {
        Some(i) => {
            let mut j = i + 1;
            while j < end && !lines[j].trim().is_empty() && !lines[j].starts_with("* ") {
                j += 1;
            }
            j
        }
        None if end == 0 => 0,
        None => {
            lines.insert(end, String::new());
            end + 1
        }
    };
    lines.insert(at, new);
    (lines.join("\n") + "\n", at)
}

/// Today's local date, YYYY-MM-DD (add-log-time-format).
pub fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as libc::time_t);
    // SAFETY: `tm` is plain data that localtime_r fills in.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid for the call.
    if unsafe { libc::localtime_r(&secs, &mut tm) }.is_null() {
        return "1970-01-01".into();
    }
    format!(
        "{}-{:02}-{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday
    )
}
/// add-change-log-entry: under today's heading for this author (added at
/// the top when the first heading differs), an item "* FILE (DEFUN): ";
/// an existing item for the file gains the defun.
pub fn change_log_add(old: &str, heading: &str, file: &str, defun: Option<&str>) -> String {
    let mut lines: Vec<String> = old.lines().map(str::to_owned).collect();
    if lines.first().map(String::as_str) != Some(heading) {
        let mut top = vec![heading.to_owned(), String::new()];
        if !lines.is_empty() {
            top.push(String::new());
        }
        lines.splice(0..0, top);
        // The new item goes between the heading's blank line and the old text.
        let item = match defun {
            Some(d) => format!("\t* {file} ({d}): "),
            None => format!("\t* {file}: "),
        };
        lines.insert(2, item);
        return lines.join("\n") + "\n";
    }
    let end = lines[1..]
        .iter()
        .position(|l| !l.is_empty() && !l.starts_with('\t') && !l.starts_with(' '))
        .map_or(lines.len(), |i| i + 1);
    let head = format!("\t* {file}");
    if let Some(i) = (1..end).find(|&i| lines[i].starts_with(&head)) {
        if let Some(d) = defun
            && !lines[i..end].iter().any(|l| l.contains(&format!("({d})")))
        {
            lines.insert(i + 1, format!("\t({d}): "));
        }
        return lines.join("\n") + "\n";
    }
    let item = match defun {
        Some(d) => format!("{head} ({d}): "),
        None => format!("{head}: "),
    };
    lines.insert(2.min(lines.len()), item);
    lines.join("\n") + "\n"
}

/// magit-pop-revision-stack with the default magit-pop-revision-stack-format:
/// "[N: %h] " at point and "N: %cs %H\n   %s" near the end, N one more than
/// the last index before point.
pub fn pop_revision_stack(ed: &mut Editor) {
    let Some((rev, root)) = ed.revision_stack.last().cloned() else {
        return ed.set_err("Revision stack is empty");
    };
    let repo = Repo { root };
    let cc = comment_char(Some(&repo));
    let text = ed.buf.text();
    let lines: Vec<&str> = text.split('\n').collect();
    let before: String = lines[..ed.cur.line.min(lines.len())].join("\n")
        + "\n"
        + lines
            .get(ed.cur.line)
            .map_or("", |l| &l[..ed.cur.byte.min(l.len())]);
    // magit-pop-revision-stack-format: [POINT-FORMAT EOB-FORMAT INDEX-REGEXP]
    // (false for nil); the regexp is Emacs syntax.
    let custom = super::options::value("magit-pop-revision-stack-format")
        .and_then(|v| v.as_array().cloned());
    let part = |i: usize, default: &str| -> Option<String> {
        match &custom {
            Some(a) => a.get(i).and_then(|v| v.as_str()).map(str::to_owned),
            None => Some(default.to_owned()),
        }
    };
    let pnt_format = part(0, "[%N: %h] ");
    let eob_format = part(1, "%N: %cs %H%n   %s");
    let re = part(2, r"\[\([0-9]+\)[]:]").and_then(|r| {
        regex::Regex::new(
            &r.replace(r"\(", "(")
                .replace(r"\)", ")")
                .replace("[]", r"[\]"),
        )
        .ok()
    });
    let n = re
        .as_ref()
        .and_then(|re| re.captures_iter(&before).last())
        .and_then(|c| c.get(1)?.as_str().parse::<usize>().ok())
        .map_or(1, |n| n + 1);
    let format = |f: &str| {
        repo.read(&[
            "log",
            "--no-walk",
            &format!("--format={f}"),
            "--end-of-options",
            &rev,
            "--",
        ])
        .map(|o| {
            String::from_utf8_lossy(&o)
                .trim_end_matches('\n')
                .to_owned()
        })
    };
    let fill = |f: Option<String>| match f {
        Some(f) => format(&f.replace("%N", &n.to_string()).replace('\n', "%n")),
        None => Ok(String::new()),
    };
    let (Ok(at_point), Ok(at_end)) = (fill(pnt_format), fill(eob_format)) else {
        return ed.set_err(format!("Cannot describe {rev}"));
    };
    ed.revision_stack.pop();
    // Point text first, then the entry before the comment lines at the end.
    let line = ed.cur.line;
    let mut new: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    if let Some(l) = new.get_mut(line) {
        let at = ed.cur.byte.min(l.len());
        l.insert_str(at, &at_point);
    }
    let mut end = new
        .iter()
        .position(|l| l.starts_with(cc))
        .unwrap_or(new.len());
    while end > 0 && new[end - 1].trim().is_empty() {
        end -= 1;
    }
    let mut entry: Vec<String> = at_end.lines().map(str::to_owned).collect();
    if entry.is_empty() {
        let cursor = (line, ed.cur.byte + at_point.len());
        replace_all(ed, &new.join("\n"));
        ed.set_cursor(cursor.0, cursor.1);
        return;
    }
    let previous_entry = end > 0 && {
        let mut i = end - 1;
        while i > 0 && new[i].starts_with("   ") {
            i -= 1;
        }
        new[i]
            .split_once(": ")
            .is_some_and(|(d, _)| d.parse::<usize>().is_ok())
    };
    if !previous_entry {
        entry.insert(0, String::new());
    }
    new.splice(end..end, entry);
    let cursor = (line, ed.cur.byte + at_point.len());
    replace_all(ed, &new.join("\n"));
    ed.set_cursor(cursor.0, cursor.1);
}
