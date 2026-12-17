//! Alternate-screen evidence for macOS line editing in the Claude Code composer.
use pebrel_terminal::grid::Dimensions as _;
use pebrel_terminal::index::{Column, Line, Point};
use pebrel_terminal::term::TermMode;

use super::TerminalView;

impl TerminalView {
    pub(super) fn claude_composer_owns_cursor(&self) -> bool {
        let Some(session) = &self.session else { return false };
        let term = session.term.lock();
        if !composer_cursor_mode(*term.mode()) || term.grid().display_offset() != 0 {
            return false;
        }
        let cursor = term.grid().cursor.point;
        let Ok(cursor_row) = usize::try_from(cursor.line.0) else { return false };
        let columns = term.columns();
        cursor_inside_composer(cursor_row, term.screen_lines(), columns, |row| {
            let line = Line(row as i32);
            term.bounds_to_string(
                Point::new(line, Column(0)),
                Point::new(line, Column(columns - 1)),
            )
        })
    }
}

fn composer_cursor_mode(mode: TermMode) -> bool {
    // Vim's application cursor mode remains an unconditional exclusion, even
    // if it is displaying a document with a copy of a Claude prompt.
    mode.contains(TermMode::ALT_SCREEN | TermMode::SHOW_CURSOR)
        && !mode.contains(TermMode::APP_CURSOR)
}

fn cursor_inside_composer(
    cursor: usize,
    rows: usize,
    columns: usize,
    row: impl Fn(usize) -> String,
) -> bool {
    if cursor >= rows || columns < 8 {
        return false;
    }
    // Read only around the live cursor. A pasted transcript or old prompt must
    // not grant ownership to a foreground editor. Allow wrapped composer rows.
    let rule_width = (columns * 3 / 4).max(8);
    let starts_with_rule = |text: &str| {
        text.trim_start().chars().take_while(|&c| c == '─').take(rule_width).count() == rule_width
    };
    let is_lower_rule =
        |text: &str| starts_with_rule(text) && text.trim().chars().all(|c| c == '─');
    let mut prompt = None;
    for line in (1.max(cursor.saturating_sub(16))..=cursor).rev() {
        let text = row(line);
        if starts_with_rule(&text) {
            break;
        }
        if text
            .trim_start()
            .strip_prefix('❯')
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            // The upper rule can contain a right-aligned Claude status label.
            if starts_with_rule(&row(line - 1)) {
                prompt = Some(line);
            }
            break;
        }
    }
    prompt.is_some_and(|prompt| {
        (cursor + 1..rows.min(prompt + 17)).any(|line| is_lower_rule(&row(line)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_the_live_claude_composer_but_not_its_transcript_or_footer() {
        let rows = [
            "❯ earlier prompt",
            "ordinary output",
            "─────────────────── label",
            "❯\u{a0}draft text",
            "  a wrapped or multiline draft",
            "────────────────────────",
            "status bar",
        ];
        let focused = |cursor| cursor_inside_composer(cursor, rows.len(), 24, |i| rows[i].into());
        assert!(focused(3));
        assert!(focused(4));
        for cursor in [0, 1, 2, 5, 6] {
            assert!(!focused(cursor), "cursor row {cursor}");
        }
    }

    #[test]
    fn rejects_editor_and_menu_screens_even_with_a_stale_claude_label() {
        for rows in [
            ["mark 41 tail", "~", "~", "\"document.txt\""],
            ["Do you want to proceed?", "❯ 1. Yes", "  2. No", "Esc to cancel"],
            ["────────────────────────", "❯ draft", "truncated", "footer"],
        ] {
            assert!(!cursor_inside_composer(1, rows.len(), 24, |i| rows[i].into()));
        }
        let mode = TermMode::ALT_SCREEN | TermMode::SHOW_CURSOR;
        assert!(composer_cursor_mode(mode));
        assert!(!composer_cursor_mode(mode | TermMode::APP_CURSOR));
        assert!(!composer_cursor_mode(TermMode::ALT_SCREEN));
    }
}
