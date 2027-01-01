//! Incremental `text/event-stream` parsing, as the HTML server-sent events
//! rules describe, for the streams an MCP server answers with.
//!
//! Only `message` events (the default type) with non-empty data are
//! delivered. Lines end at CR, LF, or CRLF, also when a CRLF is split across
//! chunks; a leading byte order mark is dropped; comments and unknown fields
//! are ignored. An `id` without NUL becomes the stream's last event ID once
//! its event ends, and an all-digit `retry` the reconnection delay. A line
//! or an event's data over the limit, or text that is not UTF-8, is
//! [`Fault::Unavailable`]. An event the stream ends inside is dropped.

use std::time::Duration;

use crate::Fault;

/// Bytes a line may hold beyond the data limit, for its field name.
const FIELD_BYTES: usize = 16;

pub(super) struct Parser {
    /// Most data bytes one event may carry.
    max: usize,
    /// The current, unfinished line.
    line: Vec<u8>,
    /// Whether the last chunk ended with a CR, so a leading LF of the next
    /// one belongs to that line end.
    after_cr: bool,
    /// Whether no line of this stream has ended yet (byte order mark).
    first: bool,
    data: String,
    has_data: bool,
    /// Whether the current event has a type other than `message`.
    foreign: bool,
    /// The pending event ID, moved to `last` at the next dispatch.
    id: Option<String>,
    /// The stream's last event ID as of its last finished event.
    last: Option<String>,
    retry: Option<Duration>,
}

impl Parser {
    pub(super) fn new(max: usize) -> Self {
        Self {
            max,
            line: Vec::new(),
            after_cr: false,
            first: true,
            data: String::new(),
            has_data: false,
            foreign: false,
            id: None,
            last: None,
            retry: None,
        }
    }

    /// Parses `bytes`, the next part of the stream, and appends the data
    /// of each finished `message` event to `out`.
    pub(super) fn feed(&mut self, mut bytes: &[u8], out: &mut Vec<String>) -> Result<(), Fault> {
        if self.after_cr && !bytes.is_empty() {
            self.after_cr = false;
            bytes = bytes.strip_prefix(b"\n".as_slice()).unwrap_or(bytes);
        }
        while let Some(end) = bytes.iter().position(|byte| matches!(byte, b'\r' | b'\n')) {
            let cr = bytes[end] == b'\r';
            self.extend(&bytes[..end])?;
            self.end_line(out)?;
            bytes = &bytes[end + 1..];
            if cr {
                match bytes.first() {
                    Some(b'\n') => bytes = &bytes[1..],
                    Some(_) => {}
                    None => self.after_cr = true,
                }
            }
        }
        self.extend(bytes)
    }

    /// Starts over for a new stream that resumes this one: the last event
    /// ID and the reconnection delay stay.
    pub(super) fn resume(&mut self) {
        self.line.clear();
        self.after_cr = false;
        self.first = true;
        self.data.clear();
        self.has_data = false;
        self.foreign = false;
    }

    /// The stream's non-empty last event ID, to resume it from.
    pub(super) fn last_id(&self) -> Option<&str> {
        self.last.as_deref().filter(|id| !id.is_empty())
    }

    /// The reconnection delay the server asked for.
    pub(super) fn retry(&self) -> Option<Duration> {
        self.retry
    }

    fn extend(&mut self, bytes: &[u8]) -> Result<(), Fault> {
        if self.line.len() + bytes.len() > self.max + FIELD_BYTES {
            return Err(Fault::Unavailable);
        }
        self.line.extend_from_slice(bytes);
        Ok(())
    }

    fn end_line(&mut self, out: &mut Vec<String>) -> Result<(), Fault> {
        let mut line = std::mem::take(&mut self.line);
        let outcome = self.field(&line, out);
        line.clear();
        self.line = line;
        outcome
    }

    fn field(&mut self, line: &[u8], out: &mut Vec<String>) -> Result<(), Fault> {
        let mut text = std::str::from_utf8(line).map_err(|_| Fault::Unavailable)?;
        if std::mem::take(&mut self.first) {
            text = text.strip_prefix('\u{feff}').unwrap_or(text);
        }
        if text.is_empty() {
            self.dispatch(out);
            return Ok(());
        }
        let (name, value) = match text.split_once(':') {
            Some((name, value)) => (name, value.strip_prefix(' ').unwrap_or(value)),
            None => (text, ""),
        };
        match name {
            "" => {}
            "data" => {
                let separator = usize::from(self.has_data);
                if self.data.len() + separator + value.len() > self.max {
                    return Err(Fault::Unavailable);
                }
                if self.has_data {
                    self.data.push('\n');
                }
                self.data.push_str(value);
                self.has_data = true;
            }
            "event" => self.foreign = !(value.is_empty() || value == "message"),
            "id" if !value.contains('\0') => self.id = Some(value.to_owned()),
            "retry" if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) => {
                if let Ok(millis) = value.parse() {
                    self.retry = Some(Duration::from_millis(millis));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn dispatch(&mut self, out: &mut Vec<String>) {
        if let Some(id) = self.id.take() {
            self.last = Some(id);
        }
        if self.has_data && !self.foreign && !self.data.is_empty() {
            out.push(std::mem::take(&mut self.data));
        }
        self.data.clear();
        self.has_data = false;
        self.foreign = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(chunks: &[&[u8]]) -> (Parser, Vec<String>) {
        let mut parser = Parser::new(64);
        let mut out = Vec::new();
        for chunk in chunks {
            parser.feed(chunk, &mut out).expect("stream parses");
        }
        (parser, out)
    }

    #[test]
    fn delivers_message_events_across_any_split() {
        let stream: &[u8] = b"\xEF\xBB\xBFdata: a\r\n: comment\r\nevent: message\r\ndata:b\r\n\r\nevent: other\ndata: skip\n\nid: 7\ndata\n\ndata: c\rretry: 25\r\r";
        let whole = parse(&[stream]).1;
        assert_eq!(whole, ["a\nb", "c"]);
        for split in 0..stream.len() {
            let (parser, parts) = parse(&[&stream[..split], &stream[split..]]);
            assert_eq!(parts, whole, "split at {split}");
            assert_eq!(parser.last_id(), Some("7"));
            assert_eq!(parser.retry(), Some(Duration::from_millis(25)));
        }
        let mut bytes: Vec<&[u8]> = stream.chunks(1).collect();
        assert_eq!(parse(&bytes).1, whole);
        // Between the CR and LF of the first line.
        bytes.insert(11, b"");
        assert_eq!(parse(&bytes).1, whole);
    }

    #[test]
    fn unfinished_events_and_ids_wait_for_their_blank_line() {
        let (mut parser, out) = parse(&[b"id: 1\ndata: x\n\nid: 2\ndata: y\n".as_slice()]);
        assert_eq!(out, ["x"]);
        assert_eq!(parser.last_id(), Some("1"));
        parser.resume();
        let mut out = Vec::new();
        parser
            .feed(b"data: z\n\n", &mut out)
            .expect("resumed stream");
        assert_eq!(out, ["z"]);
        assert_eq!(parser.last_id(), Some("2"));
        parser.feed(b"id\n\n", &mut out).expect("id reset");
        assert_eq!(parser.last_id(), None);
    }

    #[test]
    fn finished_event_ids_do_not_retain_a_second_payload() {
        let mut parser = Parser::new(1024);
        let mut out = Vec::new();
        let id = "a".repeat(1024);
        parser
            .feed(format!("id: {id}\n\n").as_bytes(), &mut out)
            .expect("ID event");

        assert_eq!(parser.last_id(), Some(id.as_str()));
        assert!(
            parser.id.is_none(),
            "a finished ID belongs only to the resume state"
        );
        parser
            .feed(&vec![b'\n'; 4096], &mut out)
            .expect("empty events");
        assert_eq!(parser.last_id(), Some(id.as_str()));
        assert!(out.is_empty());

        parser.feed(b"id\n\n\n", &mut out).expect("ID reset");
        assert_eq!(parser.last_id(), None);
        assert!(parser.id.is_none());
    }

    #[test]
    fn oversized_or_invalid_text_fails() {
        let mut out = Vec::new();
        let long = vec![b'a'; 200];
        assert!(Parser::new(64).feed(&long, &mut out).is_err());
        let mut parser = Parser::new(8);
        assert!(parser.feed(b"data: 12345\ndata: 6789\n", &mut out).is_err());
        assert!(Parser::new(64).feed(b"data: \xFF\n", &mut out).is_err());
    }
}
