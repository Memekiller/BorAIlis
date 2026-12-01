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

//! LEAP framing, as LLLeapImpl writes and reads it (llleap.cpp): every
//! message is `<decimal byte length>:<payload>`, and the payload is an LLSD
//! map `{pump, data}`. The viewer writes binary LLSD headed by
//! `<? LLSD/Binary ?>\n` (LLSDSerialize::serialize with LLSD_BINARY, wstdin);
//! the child writes notation. Like Ibasho's `leap.parse`, we also take
//! headed notation and XML from the child, so a lazy test client works.

use aurora_llsd::Llsd;

/// Largest frame either way, checked before anything is allocated for it
/// (Ibasho's `FRAME_MAX`).
pub const FRAME_MAX: usize = 64 * 1024 * 1024;

/// The header `LLSDSerialize::serialize(…, LLSD_BINARY)` prepends.
pub const BINARY_HEADER: &[u8] = b"<? LLSD/Binary ?>\n";

/// Digits allowed in a length prefix: 64 MiB has 8.
const MAX_PREFIX: usize = 20;

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub pump: String,
    pub data: Llsd,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeapError {
    /// Something other than digits before the `:` (LLLeap's "invalid
    /// protocol").
    BadPrefix,
    TooLarge(usize),
    /// The payload is not LLSD.
    Unparseable(String),
    /// LLSD, but not a map with a string `pump` and a `data` key
    /// (llleap.cpp: "missing 'pump' or 'data'").
    NotMessage,
}

impl std::fmt::Display for LeapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LeapError::BadPrefix => f.write_str("bad frame length prefix"),
            LeapError::TooLarge(n) => write!(f, "frame of {n} bytes over the {FRAME_MAX} byte limit"),
            LeapError::Unparseable(e) => write!(f, "unparseable LLSD: {e}"),
            LeapError::NotMessage => f.write_str("missing 'pump' or 'data'"),
        }
    }
}

impl std::error::Error for LeapError {}

/// One framed message as the viewer sends it: binary LLSD with its header.
pub fn encode(pump: &str, data: Llsd) -> Vec<u8> {
    let mut packet = Llsd::new_map();
    packet.insert("pump", pump);
    packet.insert("data", data);
    let mut payload = BINARY_HEADER.to_vec();
    payload.extend_from_slice(&aurora_llsd::to_binary(&packet));
    let mut out = payload.len().to_string().into_bytes();
    out.push(b':');
    out.extend_from_slice(&payload);
    out
}

/// A frame's payload, as the child wrote it.
pub fn decode(payload: &[u8]) -> Result<Message, LeapError> {
    let value = parse_llsd(payload)?;
    let Llsd::Map(mut m) = value else {
        return Err(LeapError::NotMessage);
    };
    let (Some(Llsd::String(pump)), Some(data)) = (m.remove("pump"), m.remove("data")) else {
        return Err(LeapError::NotMessage);
    };
    Ok(Message { pump, data })
}

fn parse_llsd(payload: &[u8]) -> Result<Llsd, LeapError> {
    let bad = |e: aurora_llsd::LlsdError| LeapError::Unparseable(e.to_string());
    if payload.starts_with(b"<?") {
        let nl = payload
            .iter()
            .position(|&b| b == b'\n')
            .ok_or(LeapError::Unparseable("header without a newline".into()))?;
        let header: Vec<u8> = payload[..nl]
            .iter()
            .filter(|b| !b.is_ascii_whitespace())
            .map(u8::to_ascii_lowercase)
            .collect();
        let body = &payload[nl + 1..];
        if contains(&header, b"binary") {
            return aurora_llsd::from_binary(body).map(|(v, _)| v).map_err(bad);
        }
        if contains(&header, b"notation") {
            return aurora_llsd::from_notation(body).map_err(bad);
        }
        if contains(&header, b"xml") {
            return aurora_llsd::from_xml(payload).map_err(bad);
        }
        return Err(LeapError::Unparseable("unknown LLSD header".into()));
    }
    aurora_llsd::from_notation(payload).map_err(bad)
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Splits a byte stream into frame payloads (LLLeapImpl::rstdout's two
/// modes, "read prefix" and "read payload"). Bytes go in as they arrive;
/// whole payloads come out.
#[derive(Default)]
pub struct FrameReader {
    buf: Vec<u8>,
    /// The payload length once its prefix is read.
    expect: Option<usize>,
}

impl FrameReader {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// The next whole payload, `Ok(None)` until one is complete. After an
    /// error the stream is out of step: the caller drops the link.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, LeapError> {
        let n = match self.expect {
            Some(n) => n,
            None => {
                let Some(colon) = self.buf.iter().position(|&b| b == b':') else {
                    if self.buf.len() > MAX_PREFIX || !self.buf.iter().all(u8::is_ascii_digit) {
                        return Err(LeapError::BadPrefix);
                    }
                    return Ok(None);
                };
                let digits = &self.buf[..colon];
                if digits.is_empty() || digits.len() > MAX_PREFIX || !digits.iter().all(u8::is_ascii_digit) {
                    return Err(LeapError::BadPrefix);
                }
                // all ASCII digits, at most 20: parses, saturating past usize
                let n = std::str::from_utf8(digits)
                    .ok()
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(usize::MAX);
                if n > FRAME_MAX {
                    return Err(LeapError::TooLarge(n));
                }
                self.buf.drain(..=colon);
                self.expect = Some(n);
                n
            }
        };
        if self.buf.len() < n {
            return Ok(None);
        }
        self.expect = None;
        let rest = self.buf.split_off(n);
        Ok(Some(std::mem::replace(&mut self.buf, rest)))
    }
}

#[cfg(test)]
mod tests;
