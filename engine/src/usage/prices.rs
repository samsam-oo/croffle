//! What tokens cost at list price, for an estimate and never a bill: a
//! subscription has no price per token, and discounts, taxes, regional
//! surcharges and fees per search or image are not in here.
//!
//! Read on [`AS_OF`] from the pages the vendors publish:
//! - <https://platform.claude.com/docs/en/about-claude/pricing>, "Model
//!   pricing", "Fast mode pricing" and "Long context pricing";
//! - <https://developers.openai.com/api/docs/pricing>, "Standard" and "Fast".
//!
//! A model that is not here has no known cost. To update it, change the
//! tables and [`AS_OF`] together. Every estimate uses the prices of today's
//! table, also for runs of earlier days.

/// The day the tables were compared with their sources.
pub(crate) const AS_OF: &str = "2026-12-30";

/// Token counts to price; `None` was not reported and costs nothing here.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Counts {
    /// Input that was neither read from nor written to the cache.
    pub(crate) input: Option<i64>,
    pub(crate) cache_write: Option<i64>,
    /// The part of `cache_write` that is kept for an hour.
    pub(crate) cache_write_1h: Option<i64>,
    pub(crate) cache_read: Option<i64>,
    /// Output, reasoning included.
    pub(crate) output: Option<i64>,
}

/// US dollars for a million tokens of standard speed and a short prompt.
struct Price {
    model: &'static str,
    input: f64,
    output: f64,
    cache_read: f64,
    /// Cache writes: Claude's of 5 minutes, OpenAI's of 30.
    cache_write: f64,
    /// Claude's cache writes of an hour.
    cache_write_1h: f64,
    /// Times every price in Fast mode; `None` where it has no price.
    fast: Option<f64>,
    long: Option<Long>,
}

/// Prices of a call with a long prompt, for all of its tokens.
#[derive(Clone, Copy)]
struct Long {
    /// Most tokens of a short prompt, cached ones included.
    over: i64,
    /// Times the prices of input and of the cache.
    input: f64,
    output: f64,
    /// Whether Fast mode has long prices too.
    fast: bool,
}

/// Claude: a cache write is 1.25 times the input for 5 minutes and twice for
/// an hour, and Fast mode multiplies all of them.
const fn claude(
    model: &'static str,
    (input, output, cache_read): (f64, f64, f64),
    fast: Option<f64>,
) -> Price {
    Price {
        model,
        input,
        output,
        cache_read,
        cache_write: input * 1.25,
        cache_write_1h: input * 2.0,
        fast,
        long: None,
    }
}

/// OpenAI models with a price for cache writes, which is 1.25 times the
/// input. Longer prompts cost more at either speed.
const fn openai(model: &'static str, (input, output, cache_read): (f64, f64, f64)) -> Price {
    Price {
        cache_write: input * 1.25,
        long: OPENAI_LONG,
        ..openai_plain(model, (input, output, cache_read), Some(2.0))
    }
}

/// OpenAI models without a price of their own for cache writes.
const fn openai_plain(
    model: &'static str,
    (input, output, cache_read): (f64, f64, f64),
    fast: Option<f64>,
) -> Price {
    Price {
        model,
        input,
        output,
        cache_read,
        cache_write: input,
        cache_write_1h: input,
        fast,
        long: None,
    }
}

const OPENAI_LONG: Option<Long> = Some(Long {
    over: 272_000,
    input: 2.0,
    output: 1.5,
    fast: true,
});

const PRICES: &[Price] = &[
    claude("claude-fable-5-2", (8.0, 40.0, 0.2), Some(2.0)),
    claude("claude-mythos-5-2", (8.0, 40.0, 0.2), Some(2.0)),
    claude("claude-fable-5-1", (10.0, 50.0, 0.25), None),
    claude("claude-mythos-5-1", (10.0, 50.0, 0.25), None),
    claude("claude-fable-5", (10.0, 50.0, 1.0), None),
    claude("claude-mythos-5", (10.0, 50.0, 1.0), None),
    claude("claude-opus-5-6", (4.0, 20.0, 0.2), Some(2.0)),
    claude("claude-opus-5-5", (4.0, 20.0, 0.2), Some(2.0)),
    claude("claude-opus-5", (5.0, 25.0, 0.5), Some(2.0)),
    claude("claude-opus-4-8", (5.0, 25.0, 0.5), None),
    claude("claude-opus-4-7", (5.0, 25.0, 0.5), None),
    claude("claude-opus-4-6", (5.0, 25.0, 0.5), None),
    claude("claude-opus-4-5", (5.0, 25.0, 0.5), None),
    claude("claude-opus-4-1", (15.0, 75.0, 1.5), None),
    claude("claude-opus-4", (15.0, 75.0, 1.5), None),
    claude("claude-sonnet-5-6", (2.0, 10.0, 0.1), None),
    claude("claude-sonnet-5-5", (2.0, 10.0, 0.1), None),
    claude("claude-sonnet-5", (2.0, 10.0, 0.2), None),
    claude("claude-sonnet-4-6", (3.0, 15.0, 0.3), None),
    claude("claude-sonnet-4-5", (3.0, 15.0, 0.3), None),
    claude("claude-sonnet-4", (3.0, 15.0, 0.3), None),
    Price {
        long: Some(Long {
            over: 100_000,
            input: 5.0,
            output: 5.0,
            fast: false,
        }),
        ..claude("claude-haiku-5-5", (0.1, 0.5, 0.01), None)
    },
    claude("claude-haiku-4-5", (1.0, 5.0, 0.1), None),
    openai("gpt-6.3-astra", (8.0, 40.0, 0.4)),
    openai("gpt-6.2-astra", (8.0, 40.0, 0.4)),
    openai("gpt-6-astra", (10.0, 50.0, 1.0)),
    openai("gpt-6.2-sol", (2.0, 10.0, 0.1)),
    openai("gpt-6.1-sol", (2.0, 10.0, 0.1)),
    openai("gpt-6-sol", (2.0, 10.0, 0.2)),
    openai("gpt-6.1-terra", (1.0, 5.0, 0.05)),
    openai("gpt-6-luna", (0.1, 0.5, 0.01)),
    openai("gpt-5.6-sol", (5.0, 30.0, 0.5)),
    openai("gpt-5.6-terra", (2.0, 12.0, 0.2)),
    openai("gpt-5.6-luna", (0.2, 1.2, 0.02)),
    Price {
        long: OPENAI_SHORT_FAST,
        ..openai_plain("gpt-5.5", (5.0, 30.0, 0.5), Some(2.5))
    },
    Price {
        long: OPENAI_SHORT_FAST,
        ..openai_plain("gpt-5.4", (2.5, 15.0, 0.25), Some(2.0))
    },
    openai_plain("gpt-5.4-mini", (0.75, 4.5, 0.075), Some(2.0)),
    openai_plain("gpt-5.4-nano", (0.2, 1.25, 0.02), None),
    openai_plain("gpt-5.2", (1.75, 14.0, 0.175), Some(2.0)),
    openai_plain("gpt-5.1", (1.25, 10.0, 0.125), Some(2.0)),
];

/// As [`OPENAI_LONG`], but Fast mode lists no price for a long prompt.
const OPENAI_SHORT_FAST: Option<Long> = Some(Long {
    over: 272_000,
    input: 2.0,
    output: 1.5,
    fast: false,
});

/// The name a model is priced and grouped by: without the context size
/// (`[1m]`) and the release date that a CLI may append.
pub(crate) fn canonical(name: &str) -> &str {
    let name = match name.split_once('[') {
        Some((name, size)) if size.ends_with(']') => name,
        _ => name,
    };
    for (len, dashes) in [(9, &[0][..]), (11, &[0, 5, 8][..])] {
        let Some((base, date)) = name
            .len()
            .checked_sub(len)
            .and_then(|at| name.split_at_checked(at))
        else {
            continue;
        };
        let dated = date.bytes().enumerate().all(|(at, b)| {
            if dashes.contains(&at) {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
        if dated && !base.is_empty() {
            return base;
        }
    }
    name
}

fn price(model: &str) -> Option<&'static Price> {
    let model = canonical(model);
    PRICES.iter().find(|price| price.model == model)
}

/// Whether one call of `model` with `prompt` tokens, cached ones included,
/// is priced as a long one.
pub(crate) fn long(model: &str, prompt: i64) -> bool {
    price(model)
        .and_then(|price| price.long)
        .is_some_and(|long| prompt > long.over)
}

/// US dollars at list price; `None` where there is none for this model at
/// this speed.
pub(crate) fn cost(model: &str, fast: bool, long: bool, counts: Counts) -> Option<f64> {
    let price = price(model)?;
    let speed = if fast { price.fast? } else { 1.0 };
    let (input, output) = match price.long.filter(|_| long) {
        None => (1.0, 1.0),
        Some(long) if long.fast || !fast => (long.input, long.output),
        Some(_) => return None,
    };
    let count = |count: Option<i64>| count.unwrap_or(0).max(0) as f64;
    let hour = count(counts.cache_write_1h);
    let brief = (count(counts.cache_write) - hour).max(0.0);
    let prompt = count(counts.input) * price.input
        + count(counts.cache_read) * price.cache_read
        + brief * price.cache_write
        + hour * price.cache_write_1h;
    let output = count(counts.output) * price.output * output;
    Some((prompt * input + output) * speed / 1e6)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn million(cache_write_1h: i64) -> Counts {
        const M: i64 = 1_000_000;
        Counts {
            input: Some(M),
            cache_write: Some(M),
            cache_write_1h: Some(cache_write_1h),
            cache_read: Some(M),
            output: Some(M),
        }
    }

    #[test]
    fn list_prices_follow_the_cache_the_speed_and_the_prompt() {
        for (model, fast, long, hour, dollars) in [
            ("claude-opus-5-6", false, false, 0, 4.0 + 5.0 + 0.2 + 20.0),
            (
                "claude-opus-5-6[1m]",
                false,
                false,
                1_000_000,
                4.0 + 8.0 + 0.2 + 20.0,
            ),
            ("claude-opus-5-5", true, false, 0, 8.0 + 10.0 + 0.4 + 40.0),
            ("claude-haiku-5-5", false, true, 0, 0.5 + 0.625 + 0.05 + 2.5),
            (
                "claude-haiku-4-5-20251001",
                false,
                false,
                0,
                1.0 + 1.25 + 0.1 + 5.0,
            ),
            ("gpt-6.3-astra", false, true, 0, 16.0 + 20.0 + 0.8 + 60.0),
            ("gpt-6.3-astra", true, true, 0, 32.0 + 40.0 + 1.6 + 120.0),
            ("gpt-5.4-2026-03-05", true, false, 0, 5.0 + 5.0 + 0.5 + 30.0),
        ] {
            let cost = cost(model, fast, long, million(hour)).expect(model);
            assert!((cost - dollars).abs() < 1e-9, "{model}: {cost} {dollars}");
        }
    }

    #[test]
    fn a_model_or_speed_without_a_price_has_no_cost() {
        for (model, fast, long) in [
            ("", false, false),
            ("claude-opus-9", false, false),
            ("claude-sonnet-5-5", true, false),
            ("gpt-5.5", true, true),
        ] {
            assert_eq!(cost(model, fast, long, million(0)), None, "{model}");
        }
    }

    #[test]
    fn a_prompt_is_long_only_past_the_limit_of_its_model() {
        assert!(!long("claude-haiku-5-5", 100_000));
        assert!(long("claude-haiku-5-5-20261015", 100_001));
        assert!(long("gpt-6.2-sol", 272_001));
        assert!(!long("claude-opus-5-6", 900_000));
        assert!(!long("unknown", 900_000));
    }
}
