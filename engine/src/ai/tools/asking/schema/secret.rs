//! Whether a question asks for a credential, in English or Korean, going by
//! what it calls its answer ([`named`]) and by what the text around it asks
//! for ([`asked`], [`described`]).
//!
//! English names are those [`guard::check`] refuses a value for, at the end
//! of the text or before a word such as "for". Korean puts the request
//! after the name, so there a name counts only where the text ends or goes
//! on to ask for it: "비밀번호를 입력하세요" does, "비밀번호 재설정 안내 문구"
//! does not. Running text may mention a credential, so there only a request
//! counts: "Paste your API key here" does, "Never enter your password" does
//! not. Like the guard this goes by shape: an unusual wording or another
//! language passes.

use crate::guard;

/// No credential, only shaped like one to the guard.
const PROBE: &str = "A1B2C3D4E5F6";
/// Codes the guard has no label for.
const CODES: [&str; 5] = [
    "otp",
    "passcode",
    "2fa code",
    "authentication code",
    "security code",
];
/// Words after which a phrase only says more about what it asked for.
const CONNECTORS: [&str; 12] = [
    "for", "of", "to", "from", "on", "with", "and", "or", "here", "below", "please", "used",
];
/// What may be asked about a credential without asking for it: "name of".
const ABOUT: [&str; 14] = [
    "name",
    "names",
    "title",
    "label",
    "description",
    "purpose",
    "reason",
    "format",
    "length",
    "type",
    "kind",
    "number",
    "count",
    "limit",
];
/// Words before "token" that make it no credential.
const PLAIN_TOKENS: [&str; 19] = [
    "design",
    "color",
    "colour",
    "style",
    "theme",
    "css",
    "font",
    "spacing",
    "typography",
    "max",
    "maximum",
    "min",
    "minimum",
    "total",
    "input",
    "output",
    "context",
    "stop",
    "many",
];

/// Words that may follow a credential in a request for it, beside
/// [`CONNECTORS`].
const AFTER: [&str; 17] = [
    "in", "into", "so", "that", "which", "you", "we", "i", "it", "is", "as", "at", "if", "when",
    "now", "then", "again",
];
/// Verbs that ask for what follows.
const VERBS: [&str; 12] = [
    "enter", "paste", "type", "provide", "give", "send", "share", "tell", "supply", "submit",
    "insert", "write",
];
/// Words that let a verb after them still address the user.
const LEADS: [&str; 5] = ["and", "then", "just", "now", "also"];
/// Words before a verb that turn the request around.
const NEGATIONS: [&str; 7] = ["never", "not", "don", "cannot", "avoid", "no", "without"];
/// Words that make what a verb is about something else than the user's own
/// credential.
const OTHERS: [&str; 14] = [
    "their",
    "users",
    "customers",
    "each",
    "every",
    "how",
    "why",
    "whether",
    "where",
    "who",
    "no",
    "not",
    "never",
    "without",
];
/// Words of a short text that is about a credential but no request for it:
/// "Reset password".
const CHANGES: [&str; 16] = [
    "reset",
    "change",
    "rotate",
    "revoke",
    "forgot",
    "forgotten",
    "lost",
    "missing",
    "renew",
    "store",
    "hide",
    "show",
    "create",
    "remove",
    "no",
    "or",
];
/// Most words of a text that is only a name, not a sentence.
const SHORT: usize = 3;
/// Most words between a verb and the end of what it asks for.
const REACH: usize = 16;

/// Korean names of credentials, without spaces and in lower case.
const KOREAN: [&str; 23] = [
    "비밀번호",
    "비번",
    "패스워드",
    "패스프레이즈",
    "암호",
    "핀번호",
    "인증번호",
    "인증코드",
    "확인코드",
    "보안코드",
    "로그인코드",
    "일회용코드",
    "시크릿",
    "자격증명",
    "api키",
    "액세스키",
    "접근키",
    "비밀키",
    "개인키",
    "시크릿키",
    "인증키",
    "보안키",
    "암호키",
];
/// [`PLAIN_TOKENS`] in Korean.
const PLAIN_KOREAN: [&str; 10] = [
    "디자인",
    "색상",
    "컬러",
    "테마",
    "스타일",
    "글꼴",
    "최대",
    "최소",
    "입력",
    "출력",
];
/// Particles that may follow a name.
const PARTICLES: [&str; 8] = ["을", "를", "은", "는", "이", "가", "도", "좀"];
/// Words between a name and the request for it.
const FILLERS: [&str; 5] = ["여기에", "아래에", "다시", "직접", "좀"];
/// Starts of a request for what was just named.
const REQUESTS: [&str; 13] = [
    "알려",
    "적어",
    "써",
    "붙여",
    "보내",
    "넣어",
    "말해",
    "주세요",
    "무엇",
    "뭐",
    "뭔",
    "뭘",
    "어떻게 되",
];
/// Nouns that ask only together with one of [`ENDINGS`]: "입력하세요" does,
/// "입력 화면" does not.
const ACTIONS: [&str; 6] = ["입력", "제공", "공유", "전달", "작성", "기입"];
const ENDINGS: [&str; 11] = [
    "하세",
    "하십",
    "하시",
    "해 주",
    "해주",
    "해요",
    "해야 합",
    "해야 해",
    "바랍",
    "부탁",
    "란",
];

/// Whether `text`, a title, ID, or placeholder, asks for a credential.
pub(super) fn named(text: &str) -> bool {
    let text = text.to_lowercase();
    if hangul(&text) {
        korean(&text, true)
    } else {
        english(&text)
    }
}

/// Whether a sentence of `text` asks the user for a credential.
pub(super) fn asked(text: &str) -> bool {
    text.to_lowercase()
        .split(['.', '!', '?', '\n'])
        .any(|sentence| request(sentence) || (hangul(sentence) && korean(sentence, false)))
}

/// Whether `text`, a note on a question, asks for a credential or is only
/// the name of one.
pub(super) fn described(text: &str) -> bool {
    let short = text.split_whitespace().count() <= SHORT
        && !text.contains("또는")
        && !text.contains("혹은")
        && !words(&text.to_lowercase())
            .iter()
            .any(|word| CHANGES.contains(word));
    (short && named(text)) || asked(text)
}

fn hangul(text: &str) -> bool {
    text.contains(|c: char| matches!(c, '가'..='힣'))
}

/// Whether the Korean `text` names a credential and goes on to ask for it,
/// or, as a `label`, ends there.
fn korean(text: &str, label: bool) -> bool {
    text.char_indices()
        .map(|(at, _)| at)
        .chain([text.len()])
        .any(|at| requested(&text[at..], label) && ends_with_name(&text[..at]))
}

/// Whether the lower-case `sentence` asks for a credential in English:
/// "paste your API key", "what is your password", "I need your token".
fn request(sentence: &str) -> bool {
    // Each word, and whether a clause starts with it.
    let words: Vec<(&str, bool)> = sentence
        .split([',', ';', ':', '(', ')'])
        .flat_map(|clause| {
            clause
                .split(|c: char| !c.is_alphanumeric())
                .filter(|word| !word.is_empty())
                .enumerate()
                .map(|(index, word)| (word, index == 0))
        })
        .collect();
    let plain: Vec<&str> = words.iter().map(|(word, _)| *word).collect();
    if plain
        .first()
        .is_some_and(|word| matches!(*word, "should" | "does" | "how" | "why" | "when"))
    {
        return false;
    }
    (0..plain.len()).any(|at| {
        let from = words[..=at]
            .iter()
            .rposition(|(_, starts)| *starts)
            .unwrap_or(0);
        let before = &plain[from..at];
        let rest = &plain[at + 1..];
        let next = rest.first().copied().unwrap_or_default();
        let told = VERBS.contains(&plain[at])
            && next != "of"
            && (before.is_empty()
                || before.contains(&"you")
                || before.contains(&"please")
                || before.last().is_some_and(|word| LEADS.contains(word)));
        let what = plain[at] == "what" && matches!(next, "is" | "are" | "s");
        let need = matches!(plain[at], "need" | "needs" | "require" | "requires");
        if !(told || what || need) || before.iter().any(|word| NEGATIONS.contains(word)) {
            return false;
        }
        (1..=rest.len().min(REACH)).any(|end| {
            let object = &rest[..end];
            let ends = words.get(at + 1 + end).is_none_or(|(word, starts)| {
                *starts || CONNECTORS.contains(word) || AFTER.contains(word)
            });
            let yours = object.contains(&"your");
            ends && (yours || !(need || object.contains(&"what")))
                && (yours || !what || object.contains(&"the"))
                && !object.iter().any(|word| OTHERS.contains(word))
                && !object
                    .windows(2)
                    .any(|pair| ABOUT.contains(&pair[0]) && matches!(pair[1], "of" | "for"))
                // The longest name has four words.
                && phrase(&object[end.saturating_sub(4)..])
        })
    })
}

fn english(text: &str) -> bool {
    let words = words(text);
    if words
        .first()
        .is_some_and(|word| matches!(*word, "how" | "why" | "when"))
    {
        return false;
    }
    let head = words
        .iter()
        .position(|word| CONNECTORS.contains(word))
        .map_or(&words[..], |at| &words[..at]);
    if head.len() < words.len() && head.last().is_some_and(|word| ABOUT.contains(word)) {
        return false;
    }
    phrase(&words) || phrase(head)
}

fn words(text: &str) -> Vec<&str> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect()
}

/// Whether the last of `words`, in lower case, name a credential, one or
/// several.
fn phrase(words: &[&str]) -> bool {
    let Some((last, before)) = words.split_last() else {
        return false;
    };
    let last = last.strip_suffix('s').unwrap_or(last);
    if last == "token"
        && before
            .last()
            .is_some_and(|word| PLAIN_TOKENS.contains(word))
    {
        return false;
    }
    let joined = |between: &str| {
        let mut words = before.to_vec();
        words.push(last);
        words.join(between)
    };
    // The guard's labels for these codes have a hyphen.
    let spoken = joined(" ")
        .replace("one time", "one-time")
        .replace("sign in", "sign-in");
    CODES.iter().any(|code| {
        spoken
            .strip_suffix(code)
            .is_some_and(|before| before.is_empty() || before.ends_with(' '))
    }) || guard::check(&format!("{}={PROBE}", joined("_"))).is_err()
        || guard::check(&format!("{spoken}: {PROBE}")).is_err()
}

/// Whether the Korean text `head` ends with the name of a credential, in
/// Korean or English, also as "토큰 값".
fn ends_with_name(head: &str) -> bool {
    let head = head.trim_end();
    let head = head.strip_suffix('값').unwrap_or(head);
    let compact: String = head
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '_'))
        .collect();
    let plain = ["토큰", "token", "tokens"].iter().any(|token| {
        compact
            .strip_suffix(token)
            .is_some_and(|before| PLAIN_KOREAN.iter().any(|word| before.ends_with(word)))
    });
    if plain {
        return false;
    }
    if let Some(before) = compact.strip_suffix("토큰") {
        // "design 토큰"
        return !PLAIN_TOKENS.iter().any(|word| before.ends_with(word));
    }
    let latin = head.rsplit(|c: char| !c.is_ascii()).next().unwrap_or(head);
    KOREAN.iter().any(|name| compact.ends_with(name)) || phrase(&words(latin))
}

/// Whether `rest`, the text after a name, asks for what was named or, after
/// a `label`, is over.
fn requested(rest: &str, label: bool) -> bool {
    let asks = |rest: &str| {
        let mut rest = rest.trim_start();
        while let Some(after) = FILLERS.iter().find_map(|word| rest.strip_prefix(word)) {
            rest = after.trim_start();
        }
        (label && over(rest))
            || (REQUESTS.iter().any(|word| rest.starts_with(word)) && !turned(rest))
            || ACTIONS
                .iter()
                .find_map(|word| rest.strip_prefix(word))
                .map(str::trim_start)
                .is_some_and(|rest| {
                    (label && over(rest)) || ENDINGS.iter().any(|word| rest.starts_with(word))
                })
    };
    asks(rest)
        || PARTICLES
            .iter()
            .find_map(|particle| rest.strip_prefix(particle))
            // "토큰 이름" has no particle.
            .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric) && asks(rest))
}

/// Whether the verb `rest` starts with asks for nothing: it describes a
/// noun ("보내는 방법") or is negated ("알려 주지 마세요").
fn turned(rest: &str) -> bool {
    let words: Vec<&str> = rest.split_whitespace().take(3).collect();
    words
        .first()
        .is_some_and(|word| word.ends_with(['는', '진']))
        || words
            .windows(2)
            .any(|pair| pair[0].ends_with('지') && pair[1].starts_with(['마', '말']))
}

/// Whether a phrase ends where `rest` starts.
fn over(rest: &str) -> bool {
    rest.chars()
        .next()
        .is_none_or(|c| "?!.,:;/()[]\"'".contains(c))
}
