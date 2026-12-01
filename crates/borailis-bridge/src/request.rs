//! A LEAP request and its reply address, as LLEventAPI::Response handles
//! them (llevents/lleventapi.cpp): the request map carries `op`, its
//! arguments, `reply` (the pump to answer on) and `reqid`, which the answer
//! echoes. Without `reply` nothing is answered.

use aurora_llsd::Llsd;

/// Where an answer goes. Cheap to keep while an op waits on the grid.
#[derive(Debug, Clone, PartialEq)]
pub struct Ticket {
    pub reply: Option<String>,
    pub reqid: Llsd,
}

impl Ticket {
    /// The answer as a message for the child, `None` when the request
    /// asked for none.
    pub fn answer(&self, mut body: Llsd) -> Option<crate::leap::Message> {
        let pump = self.reply.clone()?;
        if !body.is_map() {
            let mut m = Llsd::new_map();
            m.insert("data", body);
            body = m;
        }
        if !self.reqid.is_undef() {
            body.insert("reqid", self.reqid.clone());
        }
        Some(crate::leap::Message { pump, data: body })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub pump: String,
    pub op: String,
    /// The whole request map, arguments and all.
    pub args: Llsd,
    pub ticket: Ticket,
}

impl Request {
    /// A message from the child as a request. A message whose data is not a
    /// map has no op: the caller answers `{error}` when it can.
    pub fn from_message(m: crate::leap::Message) -> Request {
        let reply = match m.data.get("reply") {
            Llsd::String(s) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };
        let reqid = m.data.get("reqid").clone();
        let op = match m.data.get("op") {
            Llsd::String(s) => s.clone(),
            _ => String::new(),
        };
        Request {
            pump: m.pump,
            op,
            args: m.data,
            ticket: Ticket { reply, reqid },
        }
    }
}

/// `{error: text}`
pub fn error(text: impl Into<String>) -> Llsd {
    let mut m = Llsd::new_map();
    m.insert("error", text.into());
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use aurora_llsd::llsd_map;

    #[test]
    fn answers_echo_reqid_on_the_reply_pump() {
        let r = Request::from_message(crate::leap::Message {
            pump: "LLAgent".into(),
            data: llsd_map! { "op" => "getID", "reply" => "r", "reqid" => 41 },
        });
        assert_eq!((r.pump.as_str(), r.op.as_str()), ("LLAgent", "getID"));
        let m = r.ticket.answer(llsd_map! { "id" => "x" }).expect("asked");
        assert_eq!(m.pump, "r");
        assert_eq!(m.data, llsd_map! { "id" => "x", "reqid" => 41 });
    }

    #[test]
    fn no_reply_pump_no_answer_and_non_maps_are_wrapped() {
        let r = Request::from_message(crate::leap::Message {
            pump: "LLChatBar".into(),
            data: llsd_map! { "op" => "sendChat" },
        });
        assert_eq!(r.ticket.answer(Llsd::new_map()), None);
        let t = Ticket {
            reply: Some("r".into()),
            reqid: Llsd::Undef,
        };
        assert_eq!(t.answer(Llsd::Integer(3)).expect("asked").data, llsd_map! { "data" => 3 });
    }

    #[test]
    fn a_non_map_request_has_no_op() {
        let r = Request::from_message(crate::leap::Message {
            pump: "LLAgent".into(),
            data: Llsd::Integer(1),
        });
        assert!(r.op.is_empty());
        assert_eq!(r.ticket.reply, None);
    }
}
