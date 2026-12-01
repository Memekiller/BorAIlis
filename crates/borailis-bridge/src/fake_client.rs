//! A LEAP client in a few lines, the far end of [`crate::link::Link`] as
//! Ibasho's `leap.py` is: it reads the handshake, writes notation requests
//! with `reply` and `reqid`, and reads binary answers and events. For the
//! tests of this crate and the viewer's; nothing in the viewer runs it.

use crate::leap::{self, FrameReader, Message};
use aurora_llsd::Llsd;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

pub struct FakeClient {
    to_viewer: std::io::PipeWriter,
    from_viewer: std::io::PipeReader,
    frames: FrameReader,
    pub reply_pump: String,
    pub command_pump: String,
    next_id: i32,
    /// Messages read while waiting for something else.
    pub seen: Vec<Message>,
}

impl FakeClient {
    /// A client and the link the viewer side holds, connected by pipes; the
    /// handshake is already read.
    pub fn connect(make_bridge: impl FnOnce(Box<dyn FnOnce(Message) -> std::io::Result<crate::link::Link>>)) -> FakeClient {
        let (viewer_reads, to_viewer) = std::io::pipe().expect("pipe");
        let (from_viewer, viewer_writes) = std::io::pipe().expect("pipe");
        make_bridge(Box::new(move |hello| crate::link::Link::over(viewer_reads, viewer_writes, hello)));
        let mut c = FakeClient {
            to_viewer,
            from_viewer,
            frames: FrameReader::default(),
            reply_pump: String::new(),
            command_pump: String::new(),
            next_id: 1,
            seen: Vec::new(),
        };
        let hello = c.read_message(Duration::from_secs(5)).expect("handshake");
        c.reply_pump = hello.pump;
        c.command_pump = match hello.data.get("command") {
            Llsd::String(s) => s.clone(),
            _ => String::new(),
        };
        c
    }

    pub fn post(&mut self, pump: &str, mut data: Llsd) -> i32 {
        let id = self.next_id;
        self.next_id += 1;
        data.insert("reply", self.reply_pump.clone());
        data.insert("reqid", id);
        let mut packet = Llsd::new_map();
        packet.insert("pump", pump);
        packet.insert("data", data);
        let payload = aurora_llsd::to_notation(&packet);
        let _ = self.to_viewer.write_all(format!("{}:{payload}", payload.len()).as_bytes());
        id
    }

    /// The next message from the viewer. Blocking read; the viewer side
    /// must be polled from another thread meanwhile, or have answered.
    fn read_message(&mut self, within: Duration) -> Option<Message> {
        let end = Instant::now() + within;
        let mut buf = [0u8; 65536];
        loop {
            if let Ok(Some(p)) = self.frames.next_frame() {
                return leap::decode(&p).ok();
            }
            if Instant::now() > end {
                return None;
            }
            let n = self.from_viewer.read(&mut buf).ok()?;
            if n == 0 {
                return None;
            }
            self.frames.push(&buf[..n]);
        }
    }

    /// The answer to request `id`, keeping whatever else came in `seen`.
    pub fn answer(&mut self, id: i32) -> Option<Llsd> {
        if let Some(i) = self.seen.iter().position(|m| m.data.get("reqid") == &Llsd::Integer(id)) {
            return Some(self.seen.remove(i).data);
        }
        loop {
            let m = self.read_message(Duration::from_secs(5))?;
            if m.pump == self.reply_pump && m.data.get("reqid") == &Llsd::Integer(id) {
                return Some(m.data);
            }
            self.seen.push(m);
        }
    }

    /// The next message on `pump` (an event), keeping the rest in `seen`.
    pub fn event(&mut self, pump: &str) -> Option<Llsd> {
        if let Some(i) = self.seen.iter().position(|m| m.pump == pump) {
            return Some(self.seen.remove(i).data);
        }
        loop {
            let m = self.read_message(Duration::from_secs(5))?;
            if m.pump == pump {
                return Some(m.data);
            }
            self.seen.push(m);
        }
    }

    pub fn command(&mut self, op: &str, mut args: Llsd) -> i32 {
        args.insert("op", op);
        let pump = self.command_pump.clone();
        self.post(&pump, args)
    }

    /// Close the client's end towards the viewer (the child exiting).
    pub fn hang_up(self) {}
}
