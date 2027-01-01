//! Quiet reactions in the current conversation, never a model-selected audience.

use super::{Context, engine, running};
use crate::Fault;
use crate::auth::{Auth, Kind};
use crate::events::reactions::valid_emoji;

pub const HELP: &str = "/reaction add|remove <emoji> [cursor-or-post-id] changes only your own \
reaction in this conversation. Omit the target for the question of this turn. In a private \
one-bot chat the target is a positive message cursor from this chat; in a shared room or \
private Ask exchange it is a post ID from this room. A private Ask target must belong to your \
own exchange with the requester; only the requester sees it, not your owner. \
No chat, owner, bot or audience can be selected. Exactly one Unicode \
emoji grapheme, at most 64 UTF-8 bytes; at most 8 active emoji per actor on one message. \
Answers {\"ok\":true}, or a fault. Successful calls add no tool step. Unavailable in private \
groups, channels and archived chats.";

/// Engine-bound public target of a hidden room turn. Never supplied in an action.
#[derive(Clone, Copy)]
pub struct Room<'a> {
    pub id: &'a str,
    pub question: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
struct Request<'a> {
    on: bool,
    emoji: &'a str,
    target: Option<&'a str>,
}

fn parse(body: &str) -> Result<Request<'_>, Fault> {
    if body.len() > croffle_proto::MAX_CHAT_TEXT_BYTES || body.contains('\0') {
        return Err(Fault::Invalid);
    }
    let mut words = body.split_whitespace();
    let on = match words.next() {
        Some("add") => true,
        Some("remove") => false,
        _ => return Err(Fault::Invalid),
    };
    let emoji = words
        .next()
        .filter(|emoji| valid_emoji(emoji))
        .ok_or(Fault::Invalid)?;
    let target = words.next();
    if words.next().is_some()
        || target.is_some_and(|target| {
            !(target.parse::<i64>().is_ok_and(|cursor| cursor > 0)
                || target.len() == 32
                    && target
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
        })
    {
        return Err(Fault::Invalid);
    }
    Ok(Request { on, emoji, target })
}

/// Runs without an `ai_tool`/`result` pair: the reaction itself is the durable outcome.
pub async fn execute(context: &Context<'_>, body: &str) -> Result<String, Fault> {
    let request = parse(body)?;
    Auth::new(context.pool.clone())
        .check(context.device, Kind::Device)
        .await?;
    running(context.pool, context).await?;
    engine()?
        .reaction(context, request.target, request.emoji, request.on)
        .await?;
    Ok("{\"ok\":true}".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaction_requests_reject_audience_arguments_and_nonemoji() {
        for body in [
            "",
            "add",
            "add hello",
            "toggle 👍",
            "add 👍 42 other-chat",
            "add 👍 42 bot=7",
            "remove 👍 42 room=secret",
            "add 👍👍",
            "add 🏽",
            "add 👍 other-chat",
            "add 👍 -1",
            "add 👍 0",
        ] {
            assert_eq!(parse(body), Err(Fault::Invalid), "{body}");
        }
        assert_eq!(
            parse("remove 👩🏽‍💻 42"),
            Ok(Request {
                on: false,
                emoji: "👩🏽‍💻",
                target: Some("42"),
            })
        );
        assert_eq!(
            parse("add 🇰🇷"),
            Ok(Request {
                on: true,
                emoji: "🇰🇷",
                target: None,
            })
        );
    }
}
