// Original copyright notices of the code this file ports or follows, from the
// Second Life viewer and Firestorm sources (indra/):
//   llcommon/llleap.cpp, llcommon/llleap.h
//     Copyright (c) 2012, Linden Research, Inc.
//     originally LGPL 2.1 only
// Firestorm's changes to these sources: Copyright (C) The Phoenix Firestorm
// Project, Inc. Translated to Rust and modified by the BorAIlis contributors
// (a modified version of Aurora Viewer) from December 2026 on (dates in the
// Git history). LGPL 2.1 code is distributed here under GPL-3.0-or-later.
// See NOTICE.md.

//! The LEAP child and its pipes, as LLLeap runs them: the viewer starts the
//! command given with `--leap`, writes framed binary LLSD to its stdin and
//! reads framed notation from its stdout; its stderr goes to the log.
//!
//! Three plain threads, none of them the viewer's: the reader parses
//! frames into a bounded channel (a full channel makes the child wait, as a
//! full pipe would), the writer drains a bounded queue of frames (a client
//! that stops reading loses messages instead of stalling the viewer: `send`
//! never blocks), and a third logs stderr. A frame out of step ends the
//! link, as LLLeap's bad_protocol does.

use crate::leap::{self, FrameReader, LeapError, Message};
use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};

/// Requests waiting for the viewer's next frame.
const INBOX: usize = 256;
/// Frames waiting for the child to read them.
const OUTBOX: usize = 4096;

#[derive(Debug, PartialEq)]
pub enum Inbound {
    Message(Message),
    /// The stream went out of step; the link is over.
    Broken(LeapError),
    /// The child closed its stdout (exited).
    Closed,
}

pub struct Link {
    inbox: Receiver<Inbound>,
    outbox: Option<Sender<Vec<u8>>>,
    child: Option<Child>,
}

impl Link {
    /// Start the child from a `--leap` command line and greet it.
    pub fn spawn(command_line: &str, handshake: Message) -> std::io::Result<Link> {
        let words = split_command(command_line);
        let Some((program, args)) = words.split_first() else {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "empty --leap command"));
        };
        let mut cmd = Command::new(program);
        cmd.args(args);
        Link::spawn_command(cmd, handshake)
    }

    /// Start `cmd` (program, arguments and environment set by the caller) as
    /// the child and greet it.
    pub fn spawn_command(mut cmd: Command, handshake: Message) -> std::io::Result<Link> {
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        no_console(&mut cmd);
        let mut child = cmd.spawn()?;
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
            let _ = child.kill();
            return Err(std::io::Error::other("the child's pipes were not opened"));
        };
        std::thread::Builder::new().name("agent-bridge-stderr".into()).spawn(move || {
            for line in BufReader::new(stderr).lines() {
                match line {
                    Ok(l) => log::info!("agent bridge child: {l}"),
                    Err(_) => break,
                }
            }
        })?;
        let mut link = Link::over(stdout, stdin, handshake)?;
        link.child = Some(child);
        Ok(link)
    }

    /// A link over any pair of streams (the child's pipes, or a test's).
    /// The handshake goes out first, before anything else can.
    pub fn over<R: Read + Send + 'static, W: Write + Send + 'static>(reader: R, writer: W, handshake: Message) -> std::io::Result<Link> {
        let (in_tx, inbox) = bounded(INBOX);
        let (outbox, out_rx) = bounded::<Vec<u8>>(OUTBOX);
        outbox
            .try_send(leap::encode(&handshake.pump, handshake.data))
            .map_err(|_| std::io::Error::other("outbox"))?;
        std::thread::Builder::new()
            .name("agent-bridge-read".into())
            .spawn(move || read_loop(reader, in_tx))?;
        std::thread::Builder::new()
            .name("agent-bridge-write".into())
            .spawn(move || write_loop(writer, out_rx))?;
        Ok(Link {
            inbox,
            outbox: Some(outbox),
            child: None,
        })
    }

    pub fn try_recv(&self) -> Option<Inbound> {
        self.inbox.try_recv().ok()
    }

    /// Queue a message for the child. False when the child isn't reading
    /// (the queue is full) or the link is gone: the message is dropped.
    pub fn send(&self, m: Message) -> bool {
        let Some(tx) = &self.outbox else {
            return false;
        };
        match tx.try_send(leap::encode(&m.pump, m.data)) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => false,
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // the writer ends and closes the child's stdin: a LEAP child exits
        // when its stdin closes (Ibasho's stub does). One that doesn't is
        // killed after a moment, off the viewer's thread.
        self.outbox = None;
        if let Some(mut child) = self.child.take() {
            let _ = std::thread::Builder::new().name("agent-bridge-reap".into()).spawn(move || {
                for _ in 0..20 {
                    if matches!(child.try_wait(), Ok(Some(_))) {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                let _ = child.kill();
                let _ = child.wait();
            });
        }
    }
}

fn read_loop<R: Read>(mut reader: R, tx: Sender<Inbound>) {
    let mut frames = FrameReader::default();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) | Err(_) => {
                let _ = tx.send(Inbound::Closed);
                return;
            }
            Ok(n) => n,
        };
        frames.push(&buf[..n]);
        loop {
            match frames.next_frame() {
                Ok(None) => break,
                Ok(Some(payload)) => {
                    let item = match leap::decode(&payload) {
                        Ok(m) => Inbound::Message(m),
                        Err(e) => {
                            let _ = tx.send(Inbound::Broken(e));
                            return;
                        }
                    };
                    if tx.send(item).is_err() {
                        return;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Inbound::Broken(e));
                    return;
                }
            }
        }
    }
}

fn write_loop<W: Write>(mut writer: W, rx: Receiver<Vec<u8>>) {
    while let Ok(frame) = rx.recv() {
        if writer.write_all(&frame).and_then(|()| writer.flush()).is_err() {
            return;
        }
    }
}

/// A `--leap` command line as words: whitespace separates them, a
/// backslash takes the next character as it is, and quotes group (Ibasho's
/// launch.py writes backslash escapes and no quotes; a person may quote).
pub fn split_command(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (c, quote) {
            ('\\', _) => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
                in_word = true;
            }
            (q, None) if q == '"' || q == '\'' => {
                quote = Some(q);
                in_word = true;
            }
            (q, Some(open)) if q == open => quote = None,
            (w, None) if w.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            (c, _) => {
                cur.push(c);
                in_word = true;
            }
        }
    }
    if in_word {
        words.push(cur);
    }
    words
}

#[cfg(windows)]
pub(crate) fn no_console(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    // CREATE_NO_WINDOW: a console child (python.exe) opens no window
    cmd.creation_flags(0x0800_0000);
}

#[cfg(not(windows))]
pub(crate) fn no_console(_cmd: &mut Command) {}

#[cfg(test)]
mod tests {
    use super::*;
    use aurora_llsd::{Llsd, llsd_map};
    use std::time::{Duration, Instant};

    fn wait(link: &Link) -> Inbound {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(i) = link.try_recv() {
                return i;
            }
            assert!(Instant::now() < end, "nothing arrived");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn split_command_follows_backslashes_and_quotes() {
        assert_eq!(
            split_command(r"C:\\Python\\pythonw.exe stub.py"),
            [r"C:\Python\pythonw.exe", "stub.py"]
        );
        assert_eq!(
            split_command(r#"/usr/bin/python3 "/home/a b/stub.py"  -x"#),
            ["/usr/bin/python3", "/home/a b/stub.py", "-x"]
        );
        assert_eq!(split_command(r"a\ b ''"), ["a b", ""]);
        assert!(split_command("   ").is_empty());
    }

    #[test]
    fn handshake_first_then_requests_in_and_replies_out() {
        let (child_out_r, mut child_out_w) = std::io::pipe().expect("pipe");
        let (mut child_in_r, child_in_w) = std::io::pipe().expect("pipe");
        let link = Link::over(
            child_out_r,
            child_in_w,
            Message {
                pump: "reply".into(),
                data: llsd_map! { "command" => "cmd" },
            },
        )
        .expect("link");
        // what the child reads: the handshake frame
        let mut frames = FrameReader::default();
        let mut buf = [0u8; 4096];
        let first = loop {
            let n = child_in_r.read(&mut buf).expect("read");
            frames.push(&buf[..n]);
            if let Some(p) = frames.next_frame().expect("frame") {
                break leap::decode(&p).expect("message");
            }
        };
        assert_eq!(first.pump, "reply");
        assert_eq!(first.data.get("command"), &Llsd::from("cmd"));
        // the child asks something, in notation
        let payload = b"{'pump':'LLAgent','data':{'op':'getID','reply':'reply','reqid':i1}}";
        child_out_w.write_all(format!("{}:", payload.len()).as_bytes()).expect("w");
        child_out_w.write_all(payload).expect("w");
        let Inbound::Message(m) = wait(&link) else { panic!("message") };
        assert_eq!(m.pump, "LLAgent");
        assert!(link.send(Message {
            pump: "reply".into(),
            data: llsd_map! { "reqid" => 1 },
        }));
        // garbage ends the link
        child_out_w.write_all(b"zz:").expect("w");
        assert_eq!(wait(&link), Inbound::Broken(LeapError::BadPrefix));
    }

    #[test]
    fn a_closed_child_is_reported() {
        let (r, w) = std::io::pipe().expect("pipe");
        let (_r2, w2) = std::io::pipe().expect("pipe");
        let link = Link::over(
            r,
            w2,
            Message {
                pump: "p".into(),
                data: Llsd::new_map(),
            },
        )
        .expect("link");
        drop(w);
        assert_eq!(wait(&link), Inbound::Closed);
    }
}
