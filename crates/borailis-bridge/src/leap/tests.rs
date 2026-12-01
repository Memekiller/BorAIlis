use super::*;
use aurora_llsd::llsd_map;

fn frame(payload: &[u8]) -> Vec<u8> {
    let mut out = payload.len().to_string().into_bytes();
    out.push(b':');
    out.extend_from_slice(payload);
    out
}

#[test]
fn encode_is_a_headed_binary_frame_that_decodes_back() {
    let data = llsd_map! { "command" => "abc", "features" => Llsd::new_map() };
    let bytes = encode("reply-pump", data.clone());
    let colon = bytes.iter().position(|&b| b == b':').expect("prefix");
    let n: usize = std::str::from_utf8(&bytes[..colon]).expect("ascii").parse().expect("number");
    let payload = &bytes[colon + 1..];
    assert_eq!(n, payload.len());
    assert!(payload.starts_with(BINARY_HEADER));
    let m = decode(payload).expect("decodes");
    assert_eq!(
        m,
        Message {
            pump: "reply-pump".into(),
            data
        }
    );
}

#[test]
fn decode_takes_notation_with_and_without_a_header_and_xml() {
    let plain = b"{'pump':'LLAgent','data':{'op':'getID','reqid':i7}}";
    let m = decode(plain).expect("notation");
    assert_eq!(m.pump, "LLAgent");
    assert_eq!(m.data.get("reqid"), &Llsd::Integer(7));
    let mut headed = b"<? LLSD/Notation ?>\n".to_vec();
    headed.extend_from_slice(plain);
    assert_eq!(decode(&headed).expect("headed"), m);
    let xml = b"<?xml version=\"1.0\" ?>\n<llsd><map><key>pump</key><string>p</string><key>data</key><map/></map></llsd>";
    assert_eq!(decode(xml).expect("xml").pump, "p");
}

#[test]
fn decode_refuses_what_is_not_a_message() {
    assert_eq!(decode(b"[i1]"), Err(LeapError::NotMessage));
    assert_eq!(decode(b"{'pump':'x'}"), Err(LeapError::NotMessage));
    assert_eq!(decode(b"{'pump':i3,'data':i1}"), Err(LeapError::NotMessage));
    assert!(matches!(decode(b"{'pump':"), Err(LeapError::Unparseable(_))));
    assert!(matches!(decode(b"<? LLSD/Klingon ?>\n{}"), Err(LeapError::Unparseable(_))));
    assert!(matches!(decode(b"<? no newline"), Err(LeapError::Unparseable(_))));
}

#[test]
fn reader_splits_frames_across_any_chunking() {
    let a = frame(b"{'pump':'a','data':i1}");
    let b = frame(b"{'pump':'b','data':i2}");
    let stream: Vec<u8> = a.iter().chain(b.iter()).copied().collect();
    for chunk in 1..stream.len() {
        let mut r = FrameReader::default();
        let mut got = Vec::new();
        for piece in stream.chunks(chunk) {
            r.push(piece);
            while let Some(p) = r.next_frame().expect("in step") {
                got.push(decode(&p).expect("message").pump);
            }
        }
        assert_eq!(got, ["a", "b"], "chunk size {chunk}");
    }
}

#[test]
fn reader_takes_an_empty_payload_and_waits_for_the_rest() {
    let mut r = FrameReader::default();
    r.push(b"0:");
    assert_eq!(r.next_frame(), Ok(Some(Vec::new())));
    r.push(b"5:ab");
    assert_eq!(r.next_frame(), Ok(None));
    r.push(b"cde");
    assert_eq!(r.next_frame(), Ok(Some(b"abcde".to_vec())));
    assert_eq!(r.next_frame(), Ok(None));
}

#[test]
fn reader_refuses_bad_and_oversized_prefixes() {
    for bad in [&b"x:"[..], b":abc", b"-1:", b"1 2:", b"123456789012345678901"] {
        let mut r = FrameReader::default();
        r.push(bad);
        assert_eq!(r.next_frame(), Err(LeapError::BadPrefix), "{:?}", String::from_utf8_lossy(bad));
    }
    let mut r = FrameReader::default();
    r.push(format!("{}:", FRAME_MAX + 1).as_bytes());
    assert_eq!(r.next_frame(), Err(LeapError::TooLarge(FRAME_MAX + 1)));
    let mut r = FrameReader::default();
    r.push(b"99999999999999999999:");
    assert!(matches!(r.next_frame(), Err(LeapError::TooLarge(_))));
}

#[test]
fn reader_and_decoder_never_panic_on_random_bytes() {
    // a small xorshift: the same bytes every run
    let mut s: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    for _ in 0..2000 {
        let len = (next() % 64) as usize;
        let bytes: Vec<u8> = (0..len)
            .map(|_| {
                let b = next() as u8;
                // lean on the bytes that matter to the parsers
                match b % 8 {
                    0 => b':',
                    1 => b'0' + (b % 10),
                    2 => b"{}[]'is"[(b % 7) as usize],
                    _ => b,
                }
            })
            .collect();
        let _ = decode(&bytes);
        let mut r = FrameReader::default();
        r.push(&bytes);
        while let Ok(Some(p)) = r.next_frame() {
            let _ = decode(&p);
        }
    }
}
