//! Exact byte masking before command output reaches any bounded capture.
//!
//! Each pipe has its own matcher so another pipe cannot interrupt a match.
//! A final matcher also protects the combined output. Only an unfinished
//! pattern prefix is withheld, and all retained buffers are bounded by the
//! patterns, not by how much the command writes.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

const REPLACEMENT: &[u8] = b"[redacted]";

#[derive(Default)]
struct Node {
    edges: BTreeMap<u8, usize>,
    failure: usize,
    depth: usize,
    matched: usize,
}

pub(super) struct Patterns {
    nodes: Vec<Node>,
}

impl Patterns {
    pub(super) fn new(masks: &[&str]) -> Result<Option<Arc<Self>>, &'static str> {
        if masks.is_empty() {
            return Ok(None);
        }
        let mut nodes = vec![Node::default()];
        for mask in masks {
            if mask.is_empty() {
                return Err("masks must contain nonempty strings");
            }
            let mut state = 0;
            for byte in mask.bytes() {
                state = match nodes[state].edges.get(&byte) {
                    Some(&next) => next,
                    None => {
                        let next = nodes.len();
                        let depth = nodes[state].depth + 1;
                        nodes.push(Node {
                            depth,
                            ..Node::default()
                        });
                        nodes[state].edges.insert(byte, next);
                        next
                    }
                };
            }
            nodes[state].matched = mask.len();
        }
        let mut queue = VecDeque::new();
        queue.extend(nodes[0].edges.iter().map(|(&byte, &next)| (0, byte, next)));
        while let Some((parent, byte, state)) = queue.pop_front() {
            if parent != 0 {
                let mut failure = nodes[parent].failure;
                while failure != 0 && !nodes[failure].edges.contains_key(&byte) {
                    failure = nodes[failure].failure;
                }
                let failure = nodes[failure].edges.get(&byte).copied().unwrap_or(0);
                nodes[state].failure = failure;
                nodes[state].matched = nodes[state].matched.max(nodes[failure].matched);
            }
            queue.extend(
                nodes[state]
                    .edges
                    .iter()
                    .map(|(&byte, &next)| (state, byte, next)),
            );
        }
        Ok(Some(Arc::new(Self { nodes })))
    }

    fn next(&self, mut state: usize, byte: u8) -> usize {
        loop {
            if let Some(&next) = self.nodes[state].edges.get(&byte) {
                return next;
            }
            if state == 0 {
                return 0;
            }
            state = self.nodes[state].failure;
        }
    }
}

struct Masker {
    patterns: Arc<Patterns>,
    state: usize,
    seen: usize,
    emitted: usize,
    pending: VecDeque<u8>,
    covered: VecDeque<(usize, usize)>,
    redacting: bool,
    clean: Vec<u8>,
}

impl Masker {
    fn new(patterns: Arc<Patterns>) -> Self {
        Self {
            patterns,
            state: 0,
            seen: 0,
            emitted: 0,
            pending: VecDeque::new(),
            covered: VecDeque::new(),
            redacting: false,
            clean: Vec::new(),
        }
    }

    fn push(&mut self, chunk: &[u8], keep: &mut impl FnMut(&[u8])) {
        for &byte in chunk {
            self.step(byte);
            self.emit(self.safe());
        }
        self.deliver(keep);
    }

    fn step(&mut self, byte: u8) {
        self.state = self.patterns.next(self.state, byte);
        self.pending.push_back(byte);
        self.seen += 1;
        let matched = self.patterns.nodes[self.state].matched;
        if matched != 0 {
            self.cover(self.seen - matched, self.seen);
        }
    }

    fn cover(&mut self, mut start: usize, end: usize) {
        while let Some(&(previous, previous_end)) = self.covered.back() {
            if previous_end < start {
                break;
            }
            start = start.min(previous);
            self.covered.pop_back();
        }
        self.covered.push_back((start, end));
    }

    fn safe(&self) -> usize {
        // The automaton's state is the longest suffix which could still
        // become a match. Earlier bytes can never join a future match.
        self.seen - self.patterns.nodes[self.state].depth
    }

    fn finish(&mut self, keep: &mut impl FnMut(&[u8])) {
        self.emit(self.seen);
        self.deliver(keep);
    }

    fn take(&mut self) -> (u8, bool) {
        while self
            .covered
            .front()
            .is_some_and(|&(_, end)| end <= self.emitted)
        {
            self.covered.pop_front();
        }
        let covered = self
            .covered
            .front()
            .is_some_and(|&(start, _)| start <= self.emitted);
        let byte = self.pending.pop_front().expect("pending output byte");
        self.emitted += 1;
        (byte, covered)
    }

    fn emit(&mut self, until: usize) {
        while self.emitted < until {
            let (byte, covered) = self.take();
            append(&mut self.clean, &mut self.redacting, byte, covered);
        }
    }

    fn deliver(&mut self, keep: &mut impl FnMut(&[u8])) {
        if !self.clean.is_empty() {
            keep(&self.clean);
            self.clean.clear();
        }
    }
}

fn append(clean: &mut Vec<u8>, redacting: &mut bool, byte: u8, covered: bool) {
    if covered {
        if !*redacting {
            clean.extend_from_slice(REPLACEMENT);
        }
    } else {
        clean.push(byte);
    }
    *redacting = covered;
}

pub(super) struct Streams {
    pipes: [Masker; 2],
    /// Global arrival positions of bytes still pending on each pipe.
    positions: [VecDeque<usize>; 2],
    open: [bool; 2],
    raw_state: usize,
    seen: usize,
    redacting: bool,
    clean: Vec<u8>,
    /// Reordering withheld prefixes can create a new adjacent match. Scrub
    /// the emitted stream as well as each pipe and raw arrival order.
    combined: Masker,
}

impl Streams {
    pub(super) fn new(patterns: Arc<Patterns>) -> Self {
        Self {
            pipes: [Masker::new(patterns.clone()), Masker::new(patterns.clone())],
            positions: [VecDeque::new(), VecDeque::new()],
            open: [true; 2],
            raw_state: 0,
            seen: 0,
            redacting: false,
            clean: Vec::new(),
            combined: Masker::new(patterns),
        }
    }

    /// Empty chunks indicate EOF of this pipe, not the other one.
    pub(super) fn push(&mut self, pipe: usize, chunk: &[u8], keep: &mut impl FnMut(&[u8])) {
        if chunk.is_empty() {
            self.open[pipe] = false;
            self.pipes[pipe].state = 0;
            self.emit_safe();
        } else {
            for &byte in chunk {
                self.positions[pipe].push_back(self.seen);
                self.pipes[pipe].step(byte);
                self.seen += 1;
                let patterns = &self.combined.patterns;
                self.raw_state = patterns.next(self.raw_state, byte);
                let matched = patterns.nodes[self.raw_state].matched;
                if matched != 0 {
                    let start = self.seen - matched;
                    for pipe in 0..2 {
                        let first = self.positions[pipe].partition_point(|&pos| pos < start);
                        if first < self.positions[pipe].len() {
                            let output = &mut self.pipes[pipe];
                            output.cover(output.emitted + first, output.seen);
                        }
                    }
                }
                self.emit_safe();
            }
        }
        self.combined.push(&self.clean, keep);
        self.clean.clear();
    }

    fn emit_safe(&mut self) {
        let safe = if self.open.iter().any(|&open| open) {
            self.seen - self.combined.patterns.nodes[self.raw_state].depth
        } else {
            self.seen
        };
        loop {
            let eligible = |pipe: usize| {
                self.positions[pipe].front().copied().filter(|&position| {
                    position < safe && self.pipes[pipe].emitted < self.pipes[pipe].safe()
                })
            };
            let pipe = match (eligible(0), eligible(1)) {
                (Some(left), Some(right)) => usize::from(right < left),
                (Some(_), None) => 0,
                (None, Some(_)) => 1,
                (None, None) => break,
            };
            self.positions[pipe].pop_front();
            let (byte, covered) = self.pipes[pipe].take();
            append(&mut self.clean, &mut self.redacting, byte, covered);
        }
    }

    pub(super) fn finish(&mut self, keep: &mut impl FnMut(&[u8])) {
        self.combined.finish(keep);
    }
}

#[cfg(test)]
mod tests {
    use super::{Patterns, Streams};

    fn streams(masks: &[&str]) -> Streams {
        Streams::new(Patterns::new(masks).expect("valid masks").expect("masks"))
    }

    #[test]
    fn masks_chunk_boundaries_and_interleaved_pipes_before_capture() {
        let mut streams = streams(&["example-secret", "Basic dXNlcjpwYXNz", "user:pass"]);
        let mut output = Vec::new();
        let mut keep = |bytes: &[u8]| output.extend_from_slice(bytes);
        streams.push(0, b"request: example-", &mut keep);
        streams.push(1, b"warning: Basic dXN", &mut keep);
        streams.push(0, b"secret accepted\n", &mut keep);
        streams.push(1, b"lcjpwYXNz user:", &mut keep);
        streams.push(1, b"pass done\n", &mut keep);
        streams.push(0, b"", &mut keep);
        streams.push(1, b"", &mut keep);
        streams.finish(&mut keep);
        let output = String::from_utf8(output).expect("text");
        assert!(output.contains("request: "));
        assert!(output.contains("accepted\n"));
        assert!(output.contains("warning: "));
        assert!(output.contains("done\n"));
        for secret in ["example-secret", "Basic dXNlcjpwYXNz", "user:pass"] {
            assert!(!output.contains(secret), "{output}");
        }
        assert!(output.contains("[redacted]"));
    }

    #[test]
    fn pending_prefixes_are_not_visible_to_poll_and_safe_text_is_not_delayed() {
        let mut streams = streams(&["secret"]);
        let mut output = Vec::new();
        streams.push(0, b"progress: sec", &mut |b| output.extend_from_slice(b));
        assert_eq!(output, b"progress: ");
        streams.push(0, b"ret!", &mut |b| output.extend_from_slice(b));
        assert_eq!(output, b"progress: [redacted]!");
        streams.push(1, b"se", &mut |b| output.extend_from_slice(b));
        assert_eq!(output, b"progress: [redacted]!");
        streams.push(1, b"", &mut |b| output.extend_from_slice(b));
        streams.push(0, b"", &mut |b| output.extend_from_slice(b));
        streams.finish(&mut |b| output.extend_from_slice(b));
        assert_eq!(output, b"progress: [redacted]!se");
    }

    #[test]
    fn overlapping_masks_and_utf8_match_at_every_chunk_boundary() {
        for mask in ["abcdef", "가나다"] {
            for split in 0..=mask.len() {
                let mut streams = streams(&[mask, "abc", "bcdef"]);
                let mut output = Vec::new();
                let mut keep = |b: &[u8]| output.extend_from_slice(b);
                streams.push(0, &mask.as_bytes()[..split], &mut keep);
                streams.push(0, &mask.as_bytes()[split..], &mut keep);
                streams.push(0, b"", &mut keep);
                streams.push(1, b"", &mut keep);
                streams.finish(&mut keep);
                assert_eq!(output, b"[redacted]", "{split}");
            }
        }
    }

    #[test]
    fn masks_cross_pipe_matches_as_well_as_each_pipe_independently() {
        let mut streams = streams(&["secret"]);
        let mut output = Vec::new();
        let mut keep = |b: &[u8]| output.extend_from_slice(b);
        streams.push(0, b"sec", &mut keep);
        streams.push(1, b"ret!", &mut keep);
        streams.push(0, b"", &mut keep);
        streams.push(1, b"", &mut keep);
        streams.finish(&mut keep);
        assert!(!output.windows(3).any(|w| w == b"sec" || w == b"ret"));
        assert!(output.contains(&b'!'));
    }

    #[test]
    fn prefixes_never_grow_with_unrelated_output_on_another_pipe() {
        let mut streams = streams(&["secret"]);
        streams.push(0, b"sec", &mut |_| {});
        for _ in 0..100 {
            streams.push(1, &[b'x'; 4096], &mut |_| {});
        }
        assert_eq!(streams.pipes[0].pending.len(), 3);
        assert!(streams.pipes[1].pending.is_empty());
        assert!(streams.combined.pending.is_empty());
    }
}
