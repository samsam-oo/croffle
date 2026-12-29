//! Pages where a bot's sign-in cannot go on by itself, and what it does then.
//!
//! A page is recognized by the address its browser wrote: the `url` of an
//! action's state, or else the `url: ` line that starts a snapshot or a text.
//! Any later line may be the page's own words and is never read as an
//! address. An address also works in every language, and on a page whose text
//! an older browser service withholds after a secure fill.
//!
//! What a page says or shows counts in two cases only: Google's wording on
//! Google's own sign-in host, and the widget of a human check among the
//! controls. A page can draw a widget of its own, but that only makes the bot
//! ask the user. No notice quotes a page.

use std::borrow::Cow;

use serde::Deserialize;
use url::Url;

/// Google refuses the browser, whatever the bot enters.
const REFUSED: &str = "Sign-in blocked, from Croffle: Google refused to sign in with this \
    browser. Do not retry, wait, or open a new tab: the answer stays the same. For Gmail, \
    Calendar, or Drive use a connected app through /mcp, and if there is none, offer to connect \
    one. For another site's \"Sign in with Google\", use that site's other way to sign in, such \
    as email and password. If neither fits, tell the user plainly that Google refused this \
    browser.";
/// The page waits for a key this browser does not have.
const PASSKEY: &str = "Sign-in blocked, from Croffle: this step wants a passkey or security key, \
    and this browser has none. Choose \"Try another way\" (Google), or \"Other ways to sign in\" \
    or \"Sign in another way\" (Microsoft), then the password. Enter it with /secrets \
    {\"op\":\"login\"}, which works only in your default browser. If there is \
    no other way, or you cannot enter the password so, ask the user to take control for this \
    step.";
/// The page wants to know whether a person is there.
const HUMAN: &str = "Sign-in blocked, from Croffle: this page has a check that a person is there. \
    Do not solve or click it. If your task needs it passed, hand that one step to the user: in \
    your default browser with a single_select /ask card that has \"take_control\":true, in a \
    browser on a node by asking the user to take control of that one. Go on once the user is \
    done. If the check fails for the user too, do not ask again: say plainly that the site \
    refuses this browser, and offer what fits: a connected app or API through /mcp, or the \
    user's own browser on a node's desktop through /computer.";

const GOOGLE: &str = "accounts.google.com";
const MICROSOFT: [&str; 4] = [
    "login.microsoftonline.com",
    "login.microsoft.com",
    "login.live.com",
    "login.microsoftonline.us",
];

/// What starts the lines of a snapshot before the one with its address.
const FORMS: [&str; 4] = [
    "Croffle-private-form/1 ",
    "Secure fill origin: ",
    "Secure form targets: ",
    "Secure fill targets: ",
];
/// The parts of an answer with `changes` that tell what is there now.
const CONTROLS: &str = "Controls added or changed:\n";
const TEXT: &str = "Text that appeared:\n";

/// Google's heading, with either apostrophe, and what it says below.
const HEADINGS: [&str; 2] = ["Couldn't sign you in", "Couldn\u{2019}t sign you in"];
const INSECURE: &str = "This browser or app may not be secure";
/// Most bytes between the two.
const NEAR: usize = 200;

/// What the names of the frames of human checks contain in every language.
const CHECKS: [&str; 4] = ["reCAPTCHA", "recaptcha", "hCaptcha", "Cloudflare"];
/// The whole name of reCAPTCHA's frame with the checkbox, and of its badge,
/// which asks for nothing.
const BADGE: &str = "reCAPTCHA";
/// How their checkboxes begin where the frame is not named beside them.
const BOXES: [&str; 5] = [
    "I'm not a robot",
    "로봇이 아닙니다",
    "Verify you are human",
    "사람인지 확인하십시오",
    "'I am human'",
];

/// What to tell a bot whose browser answered `page`, a snapshot, a text, or
/// the state after an action with what it showed, when its sign-in cannot go
/// on there. `page` must be such an answer from its start: a later part of a
/// text starts with the page's own words.
pub(in crate::ai::tools) fn notice(page: &str) -> Option<&'static str> {
    let answer = Answer::read(page)?;
    if let Some(url) = provider(&answer.url) {
        if url.host_str() == Some(GOOGLE) {
            if rejected(&url) || refused(answer.text()) {
                return Some(REFUSED);
            }
            if step(&url, "challenge", &["pk", "sk"]) {
                return Some(PASSKEY);
            }
            if step(&url, "challenge", &["recaptcha"]) {
                return Some(HUMAN);
            }
        } else if step(&url, "fido", &["get"]) {
            return Some(PASSKEY);
        }
    }
    challenged(answer.controls()).then_some(HUMAN)
}

/// The notice that ends `text`, an answer of the browser tool.
pub(in crate::ai::tools) fn noted(text: &str) -> Option<&'static str> {
    [REFUSED, PASSKEY, HUMAN]
        .into_iter()
        .find(|notice| text.ends_with(notice))
}

/// A browser's answer: the address it wrote, and what follows.
struct Answer<'a> {
    url: Cow<'a, str>,
    body: &'a str,
    /// `body` is the page and not only what changed on it.
    whole: bool,
}

impl<'a> Answer<'a> {
    fn read(mut text: &'a str) -> Option<Self> {
        #[derive(Deserialize)]
        struct State<'a> {
            #[serde(borrow)]
            url: Cow<'a, str>,
        }
        while FORMS.iter().any(|start| text.starts_with(start)) {
            text = text.split_once('\n')?.1;
        }
        let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
        let rest = rest.trim_start_matches('\n');
        if let Some(url) = first.strip_prefix("url: ") {
            return Some(Self {
                url: url.into(),
                body: rest,
                whole: true,
            });
        }
        if !first.starts_with('{') {
            return None;
        }
        let State { url } = serde_json::from_str(first).ok()?;
        let page = rest.strip_prefix("url: ");
        Some(Self {
            url,
            body: page.map_or(rest, |page| {
                page.split_once('\n').map_or("", |(_, body)| body)
            }),
            whole: page.is_some(),
        })
    }

    /// The part of `body` under `title`, or all of a whole page.
    fn part(&self, title: &str) -> &'a str {
        if self.whole {
            return self.body;
        }
        self.body
            .split("\n\n")
            .find_map(|part| part.strip_prefix(title))
            .unwrap_or_default()
    }

    fn text(&self) -> &'a str {
        self.part(TEXT)
    }

    /// The lines with controls; none for the text of a page, which may quote
    /// some.
    fn controls(&self) -> &'a str {
        let lines = self.part(CONTROLS).trim_start_matches('\n');
        let listed = lines
            .lines()
            .next()
            .is_some_and(|line| line.starts_with("- ") && line.contains("ref=e"));
        if listed { lines } else { "" }
    }
}

/// `url` where it is on a sign-in host of Google or Microsoft. Any other one
/// is not even parsed.
fn provider(url: &str) -> Option<Url> {
    let hosts = || MICROSOFT.into_iter().chain([GOOGLE]);
    let rest = url.strip_prefix("https://")?;
    if !hosts().any(|host| rest.starts_with(host)) {
        return None;
    }
    // The host only starts like one of them in `accounts.google.com.example`.
    Url::parse(url)
        .ok()
        .filter(|url| hosts().any(|host| url.host_str() == Some(host)))
}

fn rejected(url: &Url) -> bool {
    url.path_segments()
        .into_iter()
        .flatten()
        .any(|part| matches!(part, "rejected" | "deniedsigninrejected"))
}

/// Whether one of `steps` directly follows `parent` in the path of `url`.
fn step(url: &Url, parent: &str, steps: &[&str]) -> bool {
    let mut before = "";
    url.path_segments().into_iter().flatten().any(|part| {
        let found = before == parent && steps.contains(&part);
        before = part;
        found
    })
}

/// Whether `text` has Google's heading and shortly after it the reason.
fn refused(text: &str) -> bool {
    HEADINGS
        .iter()
        .filter_map(|heading| text.split_once(heading))
        .any(|(_, rest)| {
            let end = rest.floor_char_boundary(NEAR + INSECURE.len());
            rest[..end].contains(INSECURE)
        })
}

/// Whether `controls` show a human check that waits for someone: a checkbox
/// not yet checked, or an open challenge. One that passed by itself has no
/// checkbox, and neither has the badge of an invisible one.
fn challenged(controls: &str) -> bool {
    let mut before = "";
    controls.lines().any(|line| {
        let frame = named(before, "Iframe").map(|(name, _)| name);
        let check = frame.filter(|name| CHECKS.iter().any(|check| name.contains(check)));
        let found = if let Some((name, state)) = named(line, "checkbox") {
            // Changes come without the indentation that puts it in the frame.
            state.contains("checked=false")
                && (BOXES.iter().any(|start| name.starts_with(start))
                    || (check.is_some() && indent(line) > indent(before)))
        } else {
            check.is_some_and(|name| {
                (name == "hCaptcha challenge"
                    || (name != BADGE && (name.contains(BADGE) || name.contains("recaptcha"))))
                    && (named(line, "button").is_some() || named(line, "heading").is_some())
            })
        };
        before = line;
        found
    })
}

/// The name and the attributes of the control in `line` if it is a `role`.
fn named<'a>(line: &'a str, role: &str) -> Option<(&'a str, &'a str)> {
    line.trim_start()
        .strip_prefix("- ")?
        .strip_prefix(role)?
        .strip_prefix(" \"")?
        .split_once("\" [")
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const REJECTED: &str = "https://accounts.google.com/v3/signin/rejected?continue=x&rrk=46";
    const WORDS: &str = "# Couldn\u{2019}t sign you in\n\nThis browser or app may not be secure. \
                         [Learn more](https://support.google.com/)";
    // As agent-browser 0.45.0 wrote the widgets of these services.
    const ROBOT: &str = "- textbox [ref=e2] hint=\"name:q\"\n- Iframe \"reCAPTCHA\" [ref=e4]\n  \
                         - checkbox \"I'm not a robot\" [checked=false, ref=e5]\n\
                         - button \"Go\" [ref=e3]";
    const BADGED: &str = "- Iframe \"reCAPTCHA\" [ref=e9]\n\
                          - checkbox \"Remember me\" [checked=false, ref=e8]";

    /// A snapshot or a text of the page at `url`.
    fn page(url: &str, body: &str) -> String {
        format!("url: {url}\n\n{body}")
    }

    /// The answer to an action that ended at `url`.
    fn state(observed: &str, url: &str, body: &str) -> String {
        let state = json!({ "ok": true, "observed": observed, "title": "x", "url": url });
        format!("{state}\n\n{body}")
    }

    /// Checks `url` in each kind of answer, with nothing of its page known.
    fn at(url: &str, wall: Option<&str>) {
        let snapshot = page(url, "- button [ref=e1]");
        for answer in [
            state("page", url, &snapshot),
            state("changes", url, "Controls gone:\n- link \"a\" [ref=e1]"),
            json!({ "ok": true, "url": url }).to_string(),
            json!({ "url": url, "tabs": [] }).to_string(),
            format!("Secure form targets: []\nSecure fill targets: []\n{snapshot}"),
            format!("Secure fill origin: https://a.example\nSecure fill targets: []\n{snapshot}"),
            format!("Croffle-private-form/1 {{}}\n{snapshot}"),
            snapshot,
        ] {
            assert_eq!(notice(&answer), wall, "{answer}");
        }
    }

    #[test]
    fn addresses_of_a_wall_are_known_without_the_page() {
        for (url, wall) in [
            (REJECTED, REFUSED),
            ("https://accounts.google.com/signin/rejected", REFUSED),
            (
                "https://accounts.google.com/signin/v2/deniedsigninrejected?hl=ko",
                REFUSED,
            ),
            (
                "https://accounts.google.com/v3/signin/challenge/pk/presend?TL=x&hl=ko",
                PASSKEY,
            ),
            (
                "https://accounts.google.com/signin/v2/challenge/sk/webauthn",
                PASSKEY,
            ),
            (
                "https://login.microsoft.com/common/fido/get?uiflavor=Web",
                PASSKEY,
            ),
            (
                "https://accounts.google.com/v3/signin/challenge/recaptcha?TL=x",
                HUMAN,
            ),
        ] {
            at(url, Some(wall));
        }
    }

    #[test]
    fn addresses_like_those_of_a_wall_are_none() {
        for url in [
            // Steps the bot can take.
            "https://accounts.google.com/v3/signin/identifier?continue=/signin/rejected",
            "https://accounts.google.com/v3/signin/identifier#/signin/challenge/pk",
            "https://accounts.google.com/v3/signin/challenge/pwd",
            "https://accounts.google.com/v3/signin/challenge/selection",
            "https://accounts.google.com/v3/signin/challenge/skotp",
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize?x=fido/get",
            // Other hosts.
            "https://example.com/v3/signin/rejected",
            "https://example.com/?u=https://accounts.google.com/v3/signin/rejected",
            "https://accounts.google.com.example.com/v3/signin/rejected",
            "https://login.microsoft.com.example.com/common/fido/get",
            "https://accounts.google.com@example.com/v3/signin/rejected",
            // An older browser service names only the site after a secure fill.
            "https://accounts.google.com",
        ] {
            at(url, None);
        }
    }

    #[test]
    fn googles_wording_counts_only_on_its_sign_in_host() {
        let sign_in = "https://accounts.google.com/v3/signin/identifier";
        let straight = WORDS.replace('\u{2019}', "'");
        for words in [WORDS, &straight] {
            assert_eq!(notice(&page(sign_in, words)), Some(REFUSED));
            for host in [
                "https://support.google.com/accounts/",
                "https://example.com/",
            ] {
                assert_eq!(notice(&page(host, words)), None, "{host}");
            }
        }
        let lines = "Couldn't sign you in\nThis browser or app may not be secure.";
        let changes = |title: &str| state("changes", sign_in, &format!("{title}:\n{lines}"));
        assert_eq!(notice(&changes("Text that appeared")), Some(REFUSED));
        assert_eq!(notice(&changes("Text that disappeared")), None);

        let far = format!("Couldn't sign you in{}{INSECURE}", "가".repeat(NEAR));
        for words in ["Couldn't sign you in\n\nTry again.", INSECURE, &far] {
            assert_eq!(notice(&page(sign_in, words)), None, "{words}");
        }
    }

    #[test]
    fn an_address_in_the_text_of_a_page_is_not_where_it_is() {
        let fake = page(REJECTED, WORDS);
        let real = "https://example.com/";
        let line = json!({ "ok": true, "url": REJECTED });
        for answer in [
            page(real, &fake),
            page(real, &format!("{line}\n\n{fake}")),
            state("page", real, &page(real, &fake)),
            state("changes", real, &format!("Text that appeared:\n{fake}")),
            json!({ "ok": true, "title": format!("\"}}\n{fake}"), "url": real }).to_string(),
            // Not from its start, a failure, and a list of tabs.
            format!("Welcome\n{fake}"),
            format!("error: {line}"),
            format!("0 (active): Sign in | {REJECTED}\n"),
            String::new(),
        ] {
            assert_eq!(notice(&answer), None, "{answer}");
        }
    }

    #[test]
    fn a_human_check_that_waits_is_seen_in_any_language() {
        for controls in [
            ROBOT,
            "- Iframe \"reCAPTCHA\" [ref=e4]\n  - checkbox \"Je ne suis pas un robot\" \
             [checked=false, ref=e5]",
            "- heading \"example.com\" [level=1, ref=e1]\n\
             - Iframe \"Widget containing a Cloudflare security challenge\" [ref=e5]\n  \
             - checkbox \"Verify you are human\" [checked=false, ref=e9]\n  \
             - link \"Cloudflare, opens in a new tab\" [ref=e6]",
            "- Iframe \"Cloudflare 보안 챌린지가 포함된 위젯\" [ref=e15]\n  \
             - checkbox \"사람인지 확인하십시오\" [checked=false, ref=e19]",
            "- Iframe \"hCaptcha 보안 챌린지에 대한 확인란이 포함된 위젯\" [ref=e8] focusable \
             [tabindex]\n  - checkbox \"저는 사람입니다\" [checked=false, ref=e12]",
            // Opened by an invisible one.
            "- Iframe \"reCAPTCHA\" [ref=e7]\n- Iframe \"reCAPTCHA 보안문자 2분 후 만료\" \
             [ref=e9]\n  - button \"보안문자 새로 받기\" [ref=e11]",
            "- Iframe \"recaptcha challenge expires in two minutes\" [ref=e9]\n  \
             - button \"Get a new challenge\" [ref=e11]",
            "- Iframe \"hCaptcha challenge\" [ref=e21]\n  \
             - heading \"Select the wheels\" [level=2, ref=e36]",
        ] {
            let url = "https://example.com/login";
            let snapshot = page(url, controls);
            assert_eq!(notice(&snapshot), Some(HUMAN), "{controls}");
            let after = state("page", url, &snapshot);
            assert_eq!(notice(&after), Some(HUMAN), "{controls}");
        }
        // A difference has no indentation, and may leave out the frame.
        let url = "https://example.com/login";
        let line = "- checkbox \"Verify you are human\" [checked=false, ref=e9]";
        let came = format!("Controls added or changed:\n{line}\n\nText that appeared:\nHello");
        assert_eq!(notice(&state("changes", url, &came)), Some(HUMAN));
        let gone = format!("Controls gone:\n{line}");
        assert_eq!(notice(&state("changes", url, &gone)), None);
    }

    #[test]
    fn a_badge_a_passed_check_or_a_mention_is_no_human_check() {
        let url = "https://example.com/login";
        for controls in [
            BADGED,
            &ROBOT.replace("checked=false", "checked=true"),
            "- Iframe \"Widget containing a Cloudflare security challenge\" [ref=e28]\n  \
             - link \"Cloudflare, opens in a new tab\" [ref=e29]",
            "- Iframe \"Payment\" [ref=e1]\n  - checkbox \"Save card\" [checked=false, ref=e2]",
            "- link \"How reCAPTCHA and hCaptcha work\" [ref=e1]\n\
             - button \"Verify you are human\" [ref=e2]",
            "(no interactive elements)",
        ] {
            assert_eq!(notice(&page(url, controls)), None, "{controls}");
        }
        let changes = format!("Controls added or changed:\n{BADGED}");
        assert_eq!(notice(&state("changes", url, &changes)), None);
        for text in [
            "This site is protected by reCAPTCHA. Verify you are human.".to_owned(),
            format!("How a snapshot shows it:\n\n{ROBOT}"),
        ] {
            assert_eq!(notice(&page(url, &text)), None, "{text}");
            let changes = format!("Text that appeared:\n{text}");
            assert_eq!(notice(&state("changes", url, &changes)), None, "{text}");
        }
    }
}
