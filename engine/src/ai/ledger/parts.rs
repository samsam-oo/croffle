//! Token counts, and those of a run split by what they are priced by.

use crate::usage::prices;

/// Token counts of one or more calls; `None` was not reported.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::ai) struct Tokens {
    /// Input that was neither read from nor written to the cache.
    pub(in crate::ai) input: Option<i64>,
    pub(in crate::ai) cache_write: Option<i64>,
    /// The part of `cache_write` that is kept for an hour.
    pub(in crate::ai) cache_write_1h: Option<i64>,
    pub(in crate::ai) cache_read: Option<i64>,
    /// Output, reasoning included.
    pub(in crate::ai) output: Option<i64>,
    pub(in crate::ai) reasoning: Option<i64>,
}

impl Tokens {
    fn with(self, other: Self, join: impl Fn(Option<i64>, Option<i64>) -> Option<i64>) -> Self {
        Self {
            input: join(self.input, other.input),
            cache_write: join(self.cache_write, other.cache_write),
            cache_write_1h: join(self.cache_write_1h, other.cache_write_1h),
            cache_read: join(self.cache_read, other.cache_read),
            output: join(self.output, other.output),
            reasoning: join(self.reasoning, other.reasoning),
        }
    }

    pub(in crate::ai) fn plus(self, other: Self) -> Self {
        self.with(other, |a, b| match (a, b) {
            (Some(a), Some(b)) => Some(a.saturating_add(b)),
            (a, b) => a.or(b),
        })
    }

    /// The larger of two counts of the same calls, each of which may have
    /// missed some.
    pub(in crate::ai) fn most(self, other: Self) -> Self {
        self.with(other, Option::max)
    }

    /// The growth of a running total since `earlier`; `None` if it shrank.
    pub(in crate::ai) fn since(self, earlier: Self) -> Option<Self> {
        let grown = self.with(earlier, |now, then| Some(now? - then.unwrap_or(0)));
        grown.counts().all(|count| count >= 0).then_some(grown)
    }

    /// Whether nothing was counted, reported as such or not.
    pub(in crate::ai) fn is_empty(self) -> bool {
        self.counts().all(|count| count == 0)
    }

    /// All that was sent, cached or not.
    pub(in crate::ai) fn prompt(self) -> i64 {
        [self.input, self.cache_write, self.cache_read]
            .into_iter()
            .flatten()
            .fold(0, i64::saturating_add)
    }

    fn counts(self) -> impl Iterator<Item = i64> {
        [
            self.input,
            self.cache_write,
            self.cache_write_1h,
            self.cache_read,
            self.output,
            self.reasoning,
        ]
        .into_iter()
        .flatten()
    }
}

/// The tokens of a run that share a price.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ai) struct Part {
    /// Used beside the conversation.
    pub(in crate::ai) side: bool,
    /// As [`prices::canonical`] names it; empty if unknown.
    pub(in crate::ai) model: String,
    pub(in crate::ai) fast: bool,
    pub(in crate::ai) long: bool,
    pub(in crate::ai) tokens: Tokens,
}

/// The parts of a run, one for each price.
#[derive(Debug, Default, PartialEq, Eq)]
pub(in crate::ai) struct Parts(pub(in crate::ai) Vec<Part>);

impl Parts {
    /// Adds to the part of the same price, or a new one, and returns where.
    pub(in crate::ai) fn add(&mut self, part: Part) -> usize {
        let same = |known: &Part| {
            (known.side, known.fast, known.long) == (part.side, part.fast, part.long)
                && known.model == part.model
        };
        if let Some(at) = self.0.iter().position(same) {
            self.raise(at, part.tokens);
            return at;
        }
        self.0.push(part);
        self.0.len() - 1
    }

    /// Adds one call of the conversation, whose prompt settles its price.
    pub(in crate::ai) fn call(&mut self, model: &str, fast: bool, tokens: Tokens) -> usize {
        let model = prices::canonical(model);
        self.add(Part {
            side: false,
            model: model.to_owned(),
            fast,
            long: prices::long(model, tokens.prompt()),
            tokens,
        })
    }

    pub(in crate::ai) fn raise(&mut self, at: usize, tokens: Tokens) {
        self.0[at].tokens = self.0[at].tokens.plus(tokens);
    }

    pub(in crate::ai) fn total(&self) -> Tokens {
        sum(self.0.iter())
    }
}

pub(in crate::ai) fn sum<'a>(parts: impl Iterator<Item = &'a Part>) -> Tokens {
    parts.fold(Tokens::default(), |sum, part| sum.plus(part.tokens))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(input: i64, output: i64) -> Tokens {
        Tokens {
            input: Some(input),
            output: Some(output),
            ..Tokens::default()
        }
    }

    #[test]
    fn counts_keep_what_was_not_reported_unknown() {
        let cached = Tokens {
            cache_read: Some(7),
            ..Tokens::default()
        };
        let sum = tokens(1, 2).plus(cached).plus(tokens(10, 20));
        assert_eq!(
            sum,
            Tokens {
                cache_read: Some(7),
                ..tokens(11, 22)
            }
        );
        assert_eq!(tokens(5, 1).most(tokens(3, 9)), tokens(5, 9));
        assert_eq!(Tokens::default().most(tokens(3, 9)), tokens(3, 9));
        assert!(Tokens::default().is_empty() && tokens(0, 0).is_empty());
    }

    #[test]
    fn growth_is_unknown_once_a_running_total_shrinks() {
        assert_eq!(tokens(15, 6).since(tokens(10, 6)), Some(tokens(5, 0)));
        assert_eq!(tokens(15, 6).since(Tokens::default()), Some(tokens(15, 6)));
        assert_eq!(tokens(15, 5).since(tokens(10, 6)), None);
    }

    #[test]
    fn calls_share_a_part_only_at_the_same_price() {
        let mut parts = Parts::default();
        for (model, fast, input) in [
            ("claude-haiku-5-5", false, 90_000),
            ("claude-haiku-5-5-20261015", false, 100_000),
            ("claude-haiku-5-5", false, 100_001),
            ("claude-opus-5-5[1m]", false, 5),
            ("claude-opus-5-5", true, 5),
        ] {
            parts.call(model, fast, tokens(input, 1));
        }
        let split: Vec<_> = parts
            .0
            .iter()
            .map(|p| (p.model.as_str(), p.fast, p.long, p.tokens.input))
            .collect();
        assert_eq!(
            split,
            [
                ("claude-haiku-5-5", false, false, Some(190_000)),
                ("claude-haiku-5-5", false, true, Some(100_001)),
                ("claude-opus-5-5", false, false, Some(5)),
                ("claude-opus-5-5", true, false, Some(5)),
            ]
        );
        assert_eq!(parts.total(), tokens(290_011, 5));
    }
}
