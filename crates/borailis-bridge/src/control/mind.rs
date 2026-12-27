//! What the agent says to itself, does and writes down, for the panel's
//! live window. Read from the keeper's session log (keeper/session.py
//! `_note` writes it: "HH:MM:SS kind: text", one line each) and from the
//! agent's journal. The model's own reasoning is in neither: Claude Code
//! keeps no text of it. Shown, never acted on.

use super::status::{latest, tail_text};
use std::path::Path;

/// The moments kept, the latest last.
const MOMENTS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Its own words between two actions.
    Thought,
    /// Something it does.
    Action,
    /// An action that failed, or a turn that did.
    Trouble,
    /// What the keeper told it.
    Keeper,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moment {
    /// "14:05:09", as logged.
    pub time: String,
    pub kind: Kind,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Mind {
    pub moments: Vec<Moment>,
    /// The latest day's journal: its date and its text.
    pub journal: Option<(String, String)>,
}

/// A string of the logged JSON, which is cut at 300 characters and so
/// rarely whole.
fn field(json: &str, key: &str) -> Option<String> {
    let from = json.find(&format!("\"{key}\": \""))? + key.len() + 5;
    let mut out = String::new();
    let mut chars = json[from..].chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next() {
                Some('n' | 't' | 'r') => out.push(' '),
                Some(c) => out.push(c),
                None => break,
            },
            c => out.push(c),
        }
    }
    out.push('…');
    Some(out)
}

/// An action in a few words: what the agent said it was for, else the
/// command or the file.
fn action(rest: &str) -> String {
    let (tool, input) = rest.split_once(' ').unwrap_or((rest, ""));
    if let Some(what) = field(input, "description").or_else(|| field(input, "command")) {
        return what;
    }
    match field(input, "file_path") {
        Some(path) => {
            let name = path.rsplit(['/', '\\']).next().unwrap_or(&path);
            format!("{tool}: {name}")
        }
        None => tool.to_owned(),
    }
}

fn moment(line: &str) -> Option<Moment> {
    let (time, rest) = line.split_once(' ')?;
    let clock = time.len() == 8
        && time
            .bytes()
            .enumerate()
            .all(|(i, b)| if i % 3 == 2 { b == b':' } else { b.is_ascii_digit() });
    let (kind, text) = if let Some(t) = rest.strip_prefix("said: ") {
        (Kind::Thought, t.to_owned())
    } else if let Some(t) = rest.strip_prefix("tool: ") {
        (Kind::Action, action(t))
    } else if let Some(t) = rest.strip_prefix("tool error: ") {
        (Kind::Trouble, t.to_owned())
    } else if let Some(t) = rest.strip_prefix("turn ended with an error: ") {
        (Kind::Trouble, t.to_owned())
    } else {
        (Kind::Keeper, rest.strip_prefix("keeper sent: ")?.to_owned())
    };
    clock.then(|| Moment {
        time: time.to_owned(),
        kind,
        text,
    })
}

/// From the keeper's `sessions` folder and the agent's own.
pub(super) fn read(sessions: &Path, agent: &Path) -> Mind {
    let log = latest(sessions, "log").map(|p| tail_text(&p)).unwrap_or_default();
    let mut moments: Vec<Moment> = log.lines().filter_map(moment).collect();
    moments.drain(..moments.len().saturating_sub(MOMENTS));
    let journal = latest(&agent.join("journal"), "md").and_then(|p| {
        let day = p.file_stem()?.to_string_lossy().into_owned();
        Some((day, tail_text(&p)))
    });
    Mind { moments, journal }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_a_thought_an_action_or_nothing() {
        let m = |l: &str| moment(l).map(|m| (m.kind, m.text));
        assert_eq!(
            m("01:02:03 said: A fine view. / Next."),
            Some((Kind::Thought, "A fine view. / Next.".into()))
        );
        assert_eq!(
            m(r#"01:02:03 tool: Bash {"command": "ibasho look", "description": "Look \"around\""}"#),
            Some((Kind::Action, "Look \"around\"".into()))
        );
        assert_eq!(
            m(r#"01:02:03 tool: Bash {"command": "ibasho say 'a long"#),
            Some((Kind::Action, "ibasho say 'a long…".into()))
        );
        assert_eq!(
            m(r#"01:02:03 tool: Read {"file_path": "/a/b/now.md"}"#),
            Some((Kind::Action, "Read: now.md".into()))
        );
        assert_eq!(m("01:02:03 tool: Monitor"), Some((Kind::Action, "Monitor".into())));
        assert_eq!(m("01:02:03 turn ended with an error: x"), Some((Kind::Trouble, "x".into())));
        // a turn's end, a line cut by the tail, an empty one
        for l in ["01:02:03 turn ended (context 50k)", "a said: x", "é said: x", ""] {
            assert_eq!(m(l), None, "{l}");
        }
    }

    #[test]
    fn the_latest_day_is_the_journal() {
        let dir = std::env::temp_dir().join(format!("borailis-mind-{}", uuid::Uuid::new_v4()));
        assert_eq!(read(&dir, &dir), Mind::default());
        std::fs::create_dir_all(dir.join("journal")).expect("dir");
        std::fs::write(dir.join("journal/2026-01-01.md"), "old").expect("write");
        std::fs::write(dir.join("journal/2026-01-02.md"), "new").expect("write");
        std::fs::write(dir.join("1.log"), "00:00:01 said: hi\n").expect("write");
        let mind = read(&dir, &dir);
        assert_eq!(mind.journal, Some(("2026-01-02".into(), "new".into())));
        assert_eq!(mind.moments.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
