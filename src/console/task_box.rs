//! Where a person types or pastes a task in the terminal. Enter sends it, and a paste of
//! many lines arrives in one piece. The console's own prompt can't take one: between two keys
//! the terminal keeps at most 1,024 bytes of a line, and drops the rest without a word.

use std::fs::File;
use std::io::{self, Read, Write};
use std::mem::take;
use std::os::fd::AsFd;
use std::process::{Command, Stdio};

const PASTE: &[u8] = b"\x1b[200~";
const PASTE_ENDS: &[u8] = b"\x1b[201~";

/// Longer pastes show as a note of their size, so that the box stays small.
const SHOWN: usize = 200;

/// The most rows of the text on screen at once.
const ROWS: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Key {
    Text(char),
    Paste(String),
    NewLine,
    Send,
    Leave,
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
    /// Takes away the word before the cursor.
    Word,
    /// Takes away everything before the cursor.
    Clear,
}

/// What a terminal sends, as keys. A key may arrive in pieces, so what isn't complete stays.
#[derive(Default)]
struct Keys(Vec<u8>);

impl Keys {
    /// The keys in `bytes` and what was left before them. With no bytes nothing followed for
    /// a moment, so what is left is complete.
    fn read(&mut self, bytes: &[u8]) -> Vec<Key> {
        self.0.extend_from_slice(bytes);
        let mut keys = Vec::new();
        while let Some((key, length)) = next(&self.0, bytes.is_empty()) {
            keys.extend(key);
            self.0.drain(..length);
        }
        keys
    }
}

/// The first key in `bytes`, if it means anything here, and its length. `None` if there is
/// none, or more of it may come.
fn next(bytes: &[u8], quiet: bool) -> Option<(Option<Key>, usize)> {
    let first = *bytes.first()?;
    if let Some(pasted) = bytes.strip_prefix(PASTE) {
        let end = pasted
            .windows(PASTE_ENDS.len())
            .position(|window| window == PASTE_ENDS)?;
        let text = plain(&String::from_utf8_lossy(&pasted[..end]));
        return Some((Some(Key::Paste(text)), PASTE.len() + end + PASTE_ENDS.len()));
    }
    let key = match first {
        b'\x1b' => return escape(bytes, quiet),
        // A terminal that doesn't mark a paste sends its line ends like Enter. Nobody types
        // on this fast after it.
        b'\r' if bytes.len() > 1 => Key::NewLine,
        b'\r' if quiet => Key::Send,
        b'\r' => return None,
        b'\n' => Key::NewLine,
        0x03 => Key::Leave,
        0x01 => Key::Home,
        0x05 => Key::End,
        0x08 | 0x7f => Key::Backspace,
        0x15 => Key::Clear,
        0x17 => Key::Word,
        b'\t' => Key::Text(' '),
        control if control.is_ascii_control() => return Some((None, 1)),
        _ => return character(bytes, quiet),
    };
    Some((Some(key), 1))
}

fn escape(bytes: &[u8], quiet: bool) -> Option<(Option<Key>, usize)> {
    match bytes.get(1) {
        None if quiet => Some((None, 1)),
        None => None,
        // Option and Enter.
        Some(b'\r' | b'\n') => Some((Some(Key::NewLine), 2)),
        Some(b'[' | b'O') => {
            let Some(end) = bytes[2..].iter().position(|byte| (0x40..=0x7e).contains(byte)) else {
                return quiet.then_some((None, bytes.len()));
            };
            let key = match &bytes[2..=end + 2] {
                b"C" => Some(Key::Right),
                b"D" => Some(Key::Left),
                b"H" | b"1~" | b"7~" => Some(Key::Home),
                b"F" | b"4~" | b"8~" => Some(Key::End),
                b"3~" => Some(Key::Delete),
                _ => None,
            };
            Some((key, end + 3))
        }
        Some(_) => Some((None, 2)),
    }
}

fn character(bytes: &[u8], quiet: bool) -> Option<(Option<Key>, usize)> {
    let start = &bytes[..bytes.len().min(4)];
    let valid = match std::str::from_utf8(start) {
        Ok(text) => text,
        Err(error) if error.valid_up_to() > 0 => std::str::from_utf8(&start[..error.valid_up_to()]).ok()?,
        Err(error) if error.error_len().is_none() && !quiet => return None,
        Err(_) => return Some((None, 1)),
    };
    let character = valid.chars().next()?;
    Some((Some(Key::Text(character)), character.len_utf8()))
}

/// Pasted text with one kind of line end and nothing that would steer the terminal.
fn plain(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|c| matches!(c, '\n' | '\t') || !c.is_control())
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    Character(char),
    Paste(String),
}

/// The task so far, and where the cursor is in it.
#[derive(Default)]
struct Draft {
    pieces: Vec<Piece>,
    at: usize,
}

impl Draft {
    fn press(&mut self, key: Key) {
        match key {
            Key::Text(c) => self.put(Piece::Character(c)),
            Key::NewLine => self.put(Piece::Character('\n')),
            Key::Paste(text) if text.contains('\n') || text.chars().count() > SHOWN => self.put(Piece::Paste(text)),
            Key::Paste(text) => text.chars().for_each(|c| self.put(Piece::Character(c))),
            Key::Backspace => self.remove(self.at.saturating_sub(1)),
            Key::Delete if self.at < self.pieces.len() => {
                self.pieces.remove(self.at);
            }
            Key::Word => {
                let space = |piece: &Piece| matches!(piece, Piece::Character(c) if c.is_whitespace());
                let before = &self.pieces[..self.at];
                let end = before
                    .iter()
                    .rposition(|piece| !space(piece))
                    .map_or(0, |last| last + 1);
                self.remove(before[..end].iter().rposition(space).map_or(0, |last| last + 1));
            }
            Key::Clear => self.remove(0),
            Key::Left => self.at = self.at.saturating_sub(1),
            Key::Right => self.at = (self.at + 1).min(self.pieces.len()),
            Key::Home => self.at = 0,
            Key::End => self.at = self.pieces.len(),
            Key::Delete | Key::Send | Key::Leave => {}
        }
    }

    fn put(&mut self, piece: Piece) {
        self.pieces.insert(self.at, piece);
        self.at += 1;
    }

    /// Takes away everything from `from` to the cursor.
    fn remove(&mut self, from: usize) {
        self.pieces.drain(from..self.at);
        self.at = from;
    }

    fn text(&self) -> String {
        let mut text = String::new();
        for piece in &self.pieces {
            match piece {
                Piece::Character(c) => text.push(*c),
                Piece::Paste(pasted) => text.push_str(pasted),
            }
        }
        text
    }

    /// The rows to draw in `columns`, with the cursor drawn in, and which row it is on.
    fn rows(&self, columns: usize) -> (Vec<String>, usize) {
        let mut rows = vec![String::new()];
        let (mut used, mut cursor) = (0, 0);
        for index in 0..=self.pieces.len() {
            let piece = self.pieces.get(index);
            let shown = match piece {
                Some(Piece::Character('\n')) | None => String::new(),
                Some(Piece::Character(c)) => c.to_string(),
                Some(Piece::Paste(text)) => note(text),
            };
            let here = index == self.at;
            // The cursor needs a place of its own where nothing is drawn.
            let drawn = if here && shown.is_empty() { " " } else { &shown };
            let width: usize = drawn.chars().map(width).sum();
            if used + width > columns && used > 0 {
                rows.push(String::new());
                used = 0;
            }
            let row = rows.last_mut().expect("there is always a row");
            match piece {
                _ if here => *row += &format!("\x1b[7m{drawn}\x1b[0m"),
                Some(Piece::Paste(_)) => *row += &format!("\x1b[38;5;117m{drawn}\x1b[0m"),
                _ => *row += drawn,
            }
            used += width;
            if here {
                cursor = rows.len() - 1;
            }
            if piece == Some(&Piece::Character('\n')) {
                rows.push(String::new());
                used = 0;
            }
        }
        (rows, cursor)
    }
}

fn note(pasted: &str) -> String {
    match pasted.trim_end().lines().count() {
        0 | 1 => format!("[pasted {} characters]", pasted.chars().count()),
        lines => format!("[pasted {lines} lines]"),
    }
}

/// How many columns a terminal gives `c`. Where terminals differ it takes the most, so that
/// no row is ever longer than the screen.
fn width(c: char) -> usize {
    match u32::from(c) {
        0x0300..=0x036f | 0x0591..=0x05bd | 0x064b..=0x065f | 0x200b..=0x200f => 0,
        0x1100..=0x115f | 0x2e80..=0xa4cf | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0xfe30..=0xfe6f => 2,
        0xff00..=0xff60 | 0x2300..=0x27bf | 0x2b00..=0x2bff | 0x1f000..=0x3ffff => 2,
        _ => 1,
    }
}

/// A terminal that hands over each key as it is pressed, until this is dropped.
struct Terminal {
    before: String,
    columns: usize,
    /// The rows drawn below the question's own.
    drawn: usize,
}

impl Terminal {
    fn take() -> io::Result<Terminal> {
        let columns = stty(&["size"])?
            .split_whitespace()
            .nth(1)
            .and_then(|columns| columns.parse().ok())
            .filter(|columns| *columns > 0)
            .unwrap_or(80);
        let terminal = Terminal {
            before: stty(&["-g"])?.trim().to_string(),
            columns,
            drawn: 0,
        };
        // A read ends after a tenth of a second without a key.
        stty(&[
            "-icanon", "-echo", "-isig", "-iexten", "-icrnl", "min", "0", "time", "1",
        ])?;
        // Marks pastes, and hides the cursor, which is drawn with the text.
        write("\x1b[?2004h\x1b[?25l")?;
        Ok(terminal)
    }

    fn draw(&mut self, question: &str, below: &[String]) -> io::Result<()> {
        let mut screen = self.over();
        screen += &format!("\x1b[38;5;117m›\x1b[0m {question}\r\n");
        for row in below {
            screen += &format!("  {row}\r\n");
        }
        self.drawn = below.len() + 1;
        write(&screen)
    }

    /// Moves back over what was drawn and wipes it.
    fn over(&mut self) -> String {
        match take(&mut self.drawn) {
            0 => String::new(),
            rows => format!("\x1b[{rows}A\r\x1b[J"),
        }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = write("\x1b[?2004l\x1b[?25h");
        let _ = stty(&[&self.before]);
    }
}

fn write(text: &str) -> io::Result<()> {
    let mut screen = io::stderr().lock();
    screen.write_all(text.as_bytes())?;
    screen.flush()
}

fn stty(arguments: &[&str]) -> io::Result<String> {
    let output = Command::new("stty").args(arguments).stdin(Stdio::inherit()).output()?;
    if !output.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).into_owned()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Asks `question` and gives the answer once `check` finds nothing wrong with it. `None` if
/// the person leaves with Ctrl+C.
pub(super) fn ask(
    question: &str,
    example: &str,
    check: impl Fn(&str) -> Result<(), String>,
) -> io::Result<Option<String>> {
    let mut terminal = Terminal::take()?;
    let mut input = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    let room = terminal.columns.saturating_sub(4).max(20);
    let (mut keys, mut draft) = (Keys::default(), Draft::default());
    let mut wrong = None;
    let mut buffer = [0; 4096];
    loop {
        let mut below = if draft.pieces.is_empty() {
            let example: String = example.chars().take(room.saturating_sub(1)).collect();
            vec![format!("\x1b[7m \x1b[0m\x1b[2m{example}\x1b[0m")]
        } else {
            let (rows, cursor) = draft.rows(room);
            let first = (cursor + 1).saturating_sub(ROWS);
            rows.into_iter().skip(first).take(ROWS).collect()
        };
        below.push(match &wrong {
            Some(why) => format!("\x1b[38;5;203m{why}\x1b[0m"),
            None => "\x1b[38;5;243mEnter to send · Option+Enter for a new line · Ctrl+C to leave\x1b[0m".into(),
        });
        terminal.draw(question, &below)?;

        let pressed = loop {
            let read = input.read(&mut buffer)?;
            let pressed = keys.read(&buffer[..read]);
            if !pressed.is_empty() {
                break pressed;
            }
        };
        wrong = None;
        for key in pressed {
            match key {
                Key::Leave => return Ok(None),
                Key::Send => match check(&draft.text()) {
                    Ok(()) => {
                        let text = draft.text();
                        // What was sent stays on screen, without a cursor in it.
                        draft.at = usize::MAX;
                        let mut screen = terminal.over() + &format!("\x1b[38;5;243m›\x1b[0m {question}\r\n");
                        for row in draft.rows(room).0.iter().take(ROWS) {
                            screen += &format!("  {row}\r\n");
                        }
                        write(&screen)?;
                        return Ok(Some(text));
                    }
                    Err(why) => wrong = Some(why),
                },
                key => draft.press(key),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(bytes: &[u8]) -> Draft {
        let mut draft = Draft::default();
        let mut keys = Keys::default();
        for key in keys.read(bytes).into_iter().chain(keys.read(b"")) {
            draft.press(key);
        }
        draft
    }

    #[test]
    fn enter_sends_only_once_nothing_follows_it() {
        let mut keys = Keys::default();
        assert_eq!(keys.read(b"a"), [Key::Text('a')]);
        assert_eq!(keys.read(b"\r"), []);
        assert_eq!(keys.read(b""), [Key::Send]);
        // A paste in a terminal that doesn't mark it, cut in two after a line's end.
        assert_eq!(keys.read(b"b\r"), [Key::Text('b')]);
        assert_eq!(keys.read(b"c"), [Key::NewLine, Key::Text('c')]);
        assert_eq!(keys.read(b"\x1b\r"), [Key::NewLine]);
    }

    #[test]
    fn a_paste_arrives_whole_however_it_is_cut() {
        let text = format!(
            "Fix it.\r\n\r\n{}\ré, 日本 and \u{200b}\x07end\r",
            "long ".repeat(4_000)
        );
        let sent = [PASTE, text.as_bytes(), PASTE_ENDS].concat();
        for size in [1, 7, 1_024, sent.len()] {
            let mut keys = Keys::default();
            let pressed: Vec<Key> = sent.chunks(size).flat_map(|bytes| keys.read(bytes)).collect();
            // Its line ends send nothing, and nothing in it steers the terminal. What it hides
            // stays for the check that shows it.
            let expected = text.replace("\r\n", "\n").replace('\r', "\n").replace('\x07', "");
            assert_eq!(pressed, [Key::Paste(expected)], "in pieces of {size}");
        }
    }

    #[test]
    fn characters_and_keys_cut_in_two_are_put_together() {
        let sent = "שלום é 日\x1b[D\x1b[3~!".as_bytes();
        let mut keys = Keys::default();
        let mut draft = Draft::default();
        for byte in sent {
            for key in keys.read(&[*byte]) {
                draft.press(key);
            }
        }
        assert_eq!(draft.text(), "שלום é !");
        // What isn't text, and Escape by itself, does nothing.
        assert_eq!(typed(b"a\xff\x1b[15~\x1bOP\x00b\x1b").text(), "ab");
    }

    #[test]
    fn the_cursor_moves_and_takes_away() {
        assert_eq!(typed(b"ac\x1b[Db").text(), "abc");
        assert_eq!(typed(b"\x7f\x1b[Da\x1b[C\x1b[Cb\x7f").text(), "a");
        assert_eq!(typed(b"bc\x01a\x05d").text(), "abcd");
        assert_eq!(typed(b"fix the  \x17it").text(), "fix it");
        assert_eq!(typed(b"wrong\x15right\x1b[3~").text(), "right");
        let mut pasted = typed(b"see \x1b[200~one\rtwo\x1b[201~!");
        assert_eq!(pasted.text(), "see one\ntwo!");
        pasted.press(Key::Left);
        pasted.press(Key::Backspace);
        assert_eq!(pasted.text(), "see !");
    }

    #[test]
    fn no_row_is_longer_than_the_screen() {
        let draft = typed("日本 a long line that has to go on\nand on 🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉🎉".as_bytes());
        let (rows, cursor) = draft.rows(20);
        assert_eq!(cursor, rows.len() - 1);
        for row in &rows {
            let shown = row.replace("\x1b[7m", "").replace("\x1b[0m", "");
            assert!(shown.chars().map(width).sum::<usize>() <= 20, "{row:?}");
        }
        let (rows, _) = typed(b"\x1b[200~one\rtwo\rthree\r\x1b[201~").rows(40);
        assert!(rows[0].contains("[pasted 3 lines]"), "{rows:?}");
    }
}
