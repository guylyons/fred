//! magit-smerge-keep-* (smerge-mode's C-c ^ keys) on the conflict block
//! around point in a file buffer.
use crate::editor::{Editor, Mode};
use crate::key::{Key, KeyCode};

/// Which side of a conflict to keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Upper,
    Base,
    Lower,
    All,
    /// The side point is in.
    Current,
}

/// Line ranges of a conflict around LINE: (start, base, sep, end), where
/// base is the ||||||| line if present.
pub fn conflict(lines: &[String], line: usize) -> Option<(usize, Option<usize>, usize, usize)> {
    if lines.is_empty() {
        return None;
    }
    let start = (0..=line.min(lines.len() - 1))
        .rev()
        .find(|&i| lines[i].starts_with("<<<<<<<"))?;
    let end = (start..lines.len()).find(|&i| lines[i].starts_with(">>>>>>>"))?;
    if end < line {
        return None;
    }
    let sep = (start..end).find(|&i| lines[i].starts_with("======="))?;
    let base = (start..sep).find(|&i| lines[i].starts_with("|||||||"));
    Some((start, base, sep, end))
}

/// Like `conflict`, falling back to the next conflict marker at or after `line`
/// (upstream `magit-call-smerge`: `re-search-forward smerge-begin-re`).
pub fn conflict_at_or_after(
    lines: &[String],
    line: usize,
) -> Option<(usize, Option<usize>, usize, usize)> {
    if let Some(c) = conflict(lines, line) {
        return Some(c);
    }
    let start = (line.min(lines.len())..lines.len()).find(|&i| lines[i].starts_with("<<<<<<<"))?;
    conflict(lines, start)
}

/// Resolve the conflict around `line` in `lines`, returning
/// `(start, end_inclusive, replacement_lines)`. When `allow_forward` is true
/// and `how != Keep::Current`, falls forward to the next conflict marker.
pub fn keep_lines(
    lines: &[String],
    line: usize,
    how: Keep,
    allow_forward: bool,
) -> Option<(usize, usize, Vec<String>)> {
    let (start, base, sep, end) = if allow_forward && how != Keep::Current {
        conflict_at_or_after(lines, line)?
    } else {
        conflict(lines, line)?
    };
    let upper_end = base.unwrap_or(sep);
    let how = match how {
        Keep::Current if line > start && line < upper_end => Keep::Upper,
        Keep::Current if base.is_some_and(|b| line > b && line < sep) => Keep::Base,
        Keep::Current if line > sep && line < end => Keep::Lower,
        // Match existing behavior when cursor is on the <<<<<<< line itself in a file buffer:
        Keep::Current if !allow_forward && line == start => Keep::Upper,
        Keep::Current => return None,
        h => h,
    };
    let keep: Vec<String> = match how {
        Keep::Upper => lines[start + 1..upper_end].to_vec(),
        Keep::Base => {
            let b = base?;
            lines[b + 1..sep].to_vec()
        }
        Keep::Lower => lines[sep + 1..end].to_vec(),
        _ => {
            let mut all = lines[start + 1..upper_end].to_vec();
            all.extend_from_slice(&lines[sep + 1..end]);
            all
        }
    };
    Some((start, end, keep))
}

/// Point is inside a <<<<<<< ... >>>>>>> block (scanning up from point).
fn in_conflict(ed: &Editor) -> bool {
    for i in (0..=ed.cur.line).rev() {
        let l = ed.buf.line(i);
        if l.starts_with(">>>>>>>") && i != ed.cur.line {
            return false;
        }
        if l.starts_with("<<<<<<<") {
            return true;
        }
    }
    false
}

/// Resolve the conflict around point; false if point is not in one.
pub fn keep(ed: &mut Editor, how: Keep) -> bool {
    let lines: Vec<String> = (0..ed.buf.len_lines()).map(|i| ed.buf.line(i)).collect();
    let Some((start, end, keep)) = keep_lines(&lines, ed.cur.line, how, false) else {
        return false;
    };
    let pos = (ed.cur.line, ed.cur.byte);
    ed.undo.begin(pos);
    if let Some((edit, _)) = ed.buf.splice_edit(start, end + 1 - start, &keep) {
        let inverse = ed.buf.apply(edit);
        ed.undo.record(inverse);
    }
    ed.undo.end(pos);
    ed.set_cursor(start.min(ed.buf.len_lines().saturating_sub(1)), 0);
    true
}

/// C-c ^ u/b/l/a/RET in a file buffer with a conflict at point.
pub fn key(ed: &mut Editor, k: Key) -> bool {
    if ed.magit.is_some() || ed.commit_repo.is_some() || ed.mode != Mode::Normal || ed.readonly {
        return false;
    }
    match ed.vim.pending.as_slice() {
        // Only on a conflict: elsewhere C-c keeps Vim's meaning.
        [] if k == Key::ctrl('c') && in_conflict(ed) => {
            ed.vim.pending = vec![k];
            true
        }
        [c] if *c == Key::ctrl('c') => {
            if k.char() == Some('^') {
                ed.vim.pending.push(k);
                return true;
            }
            ed.vim.pending.clear();
            false
        }
        [c, h] if *c == Key::ctrl('c') && *h == Key::ch('^') => {
            ed.vim.pending.clear();
            let how = match (k.char(), k.is(KeyCode::Enter)) {
                (_, true) => Keep::Current,
                (Some('u'), _) => Keep::Upper,
                (Some('b'), _) => Keep::Base,
                (Some('l'), _) => Keep::Lower,
                (Some('a'), _) => Keep::All,
                _ => return false,
            };
            if !keep(ed, how) {
                ed.set_err("No conflict here");
            }
            true
        }
        _ => false,
    }
}
