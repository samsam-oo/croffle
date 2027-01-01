//! Prompts and answers without a running turn; only the nodes to choose from
//! need a database. Gallery lookup and bot scope are covered by integration tests.

use serde_json::json;

use super::*;
use crate::config::ApprovalMode;
use crate::testing::Database;
use crate::testing::Workspace as AppState;

/// Shaped like a credential, but none.
const SECRET: &str = concat!("gh", "p_0123456789abcdefghijABCDEFGHIJ012345");

/// The stored prompt of `body`, for one that needs nothing of the engine.
fn stored(body: &Value) -> Result<Value, Fault> {
    Prompt::parse(decode(&body.to_string())?)?.finish()
}

/// Resolves real-gallery metadata without needing an active database turn.
fn illustrated(body: Value, galleries: &[(i64, i32)]) -> Result<Value, Fault> {
    let mut prompt = Prompt::parse(decode(&body.to_string())?)?;
    for question in &mut prompt.questions {
        question.galleries(galleries)?;
    }
    prompt.finish()
}

/// A prompt with these questions, each titled by its ID unless it has a
/// title.
fn asking(mut questions: Value) -> Value {
    for question in questions.as_array_mut().expect("questions") {
        if question.get("title").is_none() {
            question["title"] = question["id"].clone();
        }
    }
    json!({ "title": "Setup", "questions": questions })
}

/// The stored form of one question.
fn one(question: Value) -> Result<Value, Fault> {
    stored(&asking(json!([question]))).map(|prompt| prompt["questions"][0].clone())
}

/// `extra` laid over a question `q` of type `kind`, with options where the
/// type needs them.
fn question(kind: &str, extra: Value) -> Value {
    let mut question = json!({ "id": "q", "type": kind });
    if matches!(kind, "single_select" | "multi_select" | "ranking") {
        question["options"] = json!([
            { "id": "a", "label": "Alpha" },
            { "id": "b", "label": "Beta" },
            { "id": "c", "label": "Gamma" },
        ]);
    }
    for (name, value) in extra.as_object().expect("fields") {
        question[name] = value.clone();
    }
    question
}

fn value(value: Value) -> Value {
    json!({ "state": "answered", "value": value })
}

/// What the only question, `question`, makes of `answer`.
fn answer(question: Value, answer: Value) -> Result<String, Fault> {
    let prompt = stored(&asking(json!([question]))).expect("a prompt");
    validate(&prompt, &json!({ "q": answer }))
}

#[test]
fn a_prompt_is_stored_with_its_defaults() {
    let prompt = stored(&json!({
        "title": "  Setup ", "description": " ", "timeout_seconds": null,
        "questions": [
            { "id": "note", "type": "text", "title": "Note", "required": false,
              "allow_delegate": false },
            { "id": "level", "type": "slider", "title": "Level",
              "validation": { "min": 0, "max": 10 } },
            question("multi_select", json!({ "title": "Which", "required": false,
                                             "validation": { "min_selected": 0 } })),
            { "id": "tint", "type": "color", "title": "Tint", "default": "#AABBCC" },
        ],
    }))
    .expect("a prompt");
    assert_eq!(prompt["title"], "Setup");
    assert_eq!(prompt["presentation"], "form");
    assert!(prompt.get("timeout_seconds").is_none());
    assert!(prompt.get("description").is_none());
    let questions = &prompt["questions"];
    assert_eq!(
        questions[0],
        json!({ "id": "note", "type": "text", "title": "Note", "required": false,
                "allow_skip": true, "validation": { "max_length": 500 } })
    );
    assert_eq!(questions[1]["required"], json!(true));
    assert_eq!(questions[1]["validation"]["step"].as_f64(), Some(1.0));
    assert_eq!(
        questions[2]["validation"],
        json!({ "min_selected": 1, "max_selected": 3 })
    );
    assert_eq!(questions[3]["default"], json!("#aabbcc"));
    // Reading it back changes nothing.
    let again = Prompt::deserialize(&prompt).expect("a stored prompt");
    assert_eq!(serde_json::to_value(again).expect("JSON"), prompt);
}

#[test]
fn a_field_must_fit_its_type() {
    for bad in [
        question("text", json!({ "options": [] })),
        question("text", json!({ "allow_other": true })),
        question("text", json!({ "validation": { "min": 1 } })),
        question(
            "text",
            json!({ "validation": { "min_length": 9, "max_length": 3 } }),
        ),
        question("text", json!({ "validation": { "max_length": 1001 } })),
        question("boolean", json!({ "unit": "GB" })),
        question("date", json!({ "placeholder": "soon" })),
        question("multi_select", json!({ "screen": true })),
        question("multi_select", json!({ "take_control": true })),
        question("boolean", json!({ "take_control": true })),
        question("single_select", json!({ "take_control": "true" })),
        question("single_select", json!({ "take_control": 1 })),
        question(
            "single_select",
            json!({ "take_control": true, "screen": true }),
        ),
        question("single_select", json!({ "entity": "bot" })),
        question("single_select", json!({ "image_cursor": "1" })),
        question("entity_select", json!({})),
        question(
            "entity_select",
            json!({ "entity": "bot", "options": [
            { "id": "1", "label": "One" }, { "id": "2", "label": "Two" }] }),
        ),
        question("ranking", json!({ "recommended": "a" })),
        question(
            "multi_select",
            json!({ "validation": { "max_selected": 4 } }),
        ),
        question(
            "multi_select",
            json!({ "validation": { "min_selected": 0 } }),
        ),
        question("slider", json!({ "validation": { "min": 0 } })),
        question("slider", json!({ "validation": { "min": 5, "max": 5 } })),
        question(
            "slider",
            json!({ "validation": { "min": 0, "max": 1e6, "step": 1 } }),
        ),
        question("number", json!({ "validation": { "step": 0 } })),
        question("number", json!({ "validation": { "min": 2, "max": 1 } })),
        question("text", json!({ "recommendation_reason": "Shorter" })),
        question("text", json!({ "id": "constructor" })),
        question("text", json!({ "id": "-a" })),
        question("text", json!({ "id": "a".repeat(65) })),
        question("text", json!({ "title": "two\nlines" })),
        question("text", json!({ "title": "safe\u{202e}txt" })),
        question("text", json!({ "html": "<b>x</b>" })),
    ] {
        assert_eq!(one(bad.clone()), Err(Fault::Invalid), "{bad}");
    }
}

#[test]
fn a_choice_can_hand_a_step_in_the_browser_to_the_user() {
    let of = |extra: Value| one(question("single_select", extra)).expect("a question");
    assert_eq!(
        of(json!({ "take_control": true }))["take_control"],
        json!(true)
    );
    // Turned off, it is no part of the card, and leaves `screen` alone.
    let off = of(json!({ "take_control": false, "screen": true }));
    assert_eq!(
        (off.get("take_control"), &off["screen"]),
        (None, &json!(true))
    );
}

#[test]
fn options_are_distinct_and_carry_only_what_their_question_shows() {
    let of = |kind: &str, options: Value| one(question(kind, json!({ "options": options })));
    let (a, b) = (
        json!({ "id": "a", "label": "Alpha" }),
        json!({ "id": "b", "label": "Beta" }),
    );
    let details = |rows: Value| json!({ "id": "a", "label": "Alpha", "details": rows });
    assert!(of("single_select", json!([a, b])).is_ok());
    assert!(
        of(
            "single_select",
            json!([details(json!({ "Price": "10 EUR" })), b])
        )
        .is_ok()
    );
    for (kind, options) in [
        ("single_select", json!([a])),
        ("single_select", json!([a, { "id": "a", "label": "Other" }])),
        (
            "single_select",
            json!([a, { "id": "b", "label": " Alpha " }]),
        ),
        (
            "ranking",
            json!([a, { "id": "b", "label": "Beta", "image": 0 }]),
        ),
        (
            "single_select",
            json!([details(json!({ "Price": "1", " Price": "2" })), b]),
        ),
        ("ranking", json!([details(json!({ "Price": "1" })), b])),
        ("image_select", json!([a, b])),
        (
            "single_select",
            (0..31)
                .map(|n| json!({ "id": n.to_string(), "label": format!("Option {n}") }))
                .collect(),
        ),
    ] {
        assert_eq!(of(kind, options.clone()), Err(Fault::Invalid), "{options}");
    }
}

#[test]
fn a_presentation_needs_questions_it_can_show() {
    let of = |presentation: &str, questions: Value| {
        let mut prompt = asking(questions);
        prompt["presentation"] = json!(presentation);
        stored(&prompt).map(drop)
    };
    let pick = question("single_select", json!({}));
    let second = question("boolean", json!({ "id": "r" }));
    let mut compared = pick.clone();
    compared["options"][0]["details"] = json!({ "Price": "10 EUR" });
    assert_eq!(of("quick_reply", json!([pick])), Ok(()));
    assert_eq!(of("quick_reply", json!([second])), Ok(()));
    assert_eq!(of("comparison", json!([compared, second])), Ok(()));
    assert_eq!(of("wizard", json!([pick, second])), Ok(()));
    let text = question("text", json!({}));
    assert_eq!(of("quick_reply", json!([text])), Err(Fault::Invalid));
    assert_eq!(
        of("quick_reply", json!([pick, second])),
        Err(Fault::Invalid)
    );
    assert_eq!(of("comparison", json!([pick])), Err(Fault::Invalid));
}

#[test]
fn only_a_question_its_titles_tell_in_full_is_answered_without_the_card() {
    let of = |prompt: &Value| quick(&stored(prompt).expect("a prompt").to_string());
    let alone = |kind: &str, extra: Value| of(&asking(json!([question(kind, extra)])));
    // The card's own title is "Setup", the question's is another one.
    for (kind, extra, mode) in [
        ("text", json!({}), Quick::Text),
        ("textarea", json!({ "required": false }), Quick::Text),
        (
            "text",
            json!({ "placeholder": "Seoul", "validation": { "min_length": 1, "max_length": 120 } }),
            Quick::Text,
        ),
        ("boolean", json!({}), Quick::Boolean),
        (
            "single_select",
            json!({ "allow_delegate": true }),
            Quick::Choice,
        ),
    ] {
        assert_eq!(alone(kind, extra.clone()), Some(mode), "{kind} {extra}");
    }
    let presented = |presentation: &str, question: Value| {
        let mut prompt = asking(json!([question]));
        prompt["presentation"] = json!(presentation);
        of(&prompt)
    };
    let pick = question("single_select", json!({}));
    let confirm = question("boolean", json!({}));
    assert_eq!(presented("quick_reply", pick.clone()), Some(Quick::Choice));
    assert_eq!(
        presented("quick_reply", confirm.clone()),
        Some(Quick::Boolean)
    );
    for presentation in ["choice_card", "review", "wizard"] {
        assert_eq!(presented(presentation, pick.clone()), None);
    }

    let options = |count: usize| -> Value {
        (0..count)
            .map(|n| json!({ "id": n.to_string(), "label": format!("Option {n}") }))
            .collect()
    };
    assert_eq!(
        alone("single_select", json!({ "options": options(5) })),
        Some(Quick::Choice)
    );
    for (kind, extra) in [
        ("text", json!({ "description": "Only the first line" })),
        ("text", json!({ "reason": "The page needs it" })),
        ("text", json!({ "default": "Seoul" })),
        ("text", json!({ "validation": { "min_length": 2 } })),
        ("textarea", json!({ "validation": { "max_length": 119 } })),
        (
            "boolean",
            json!({ "default": true, "recommendation_reason": "Safer" }),
        ),
        ("single_select", json!({ "recommended": "a" })),
        ("single_select", json!({ "screen": true })),
        ("single_select", json!({ "take_control": true })),
        ("single_select", json!({ "allow_other": true })),
        ("single_select", json!({ "options": options(6) })),
        (
            "single_select",
            json!({ "options": [
                { "id": "a", "label": "Alpha", "description": "Deletes the old one" },
                { "id": "b", "label": "Beta" },
            ] }),
        ),
        (
            "single_select",
            json!({ "options": [
                { "id": "a", "label": "Alpha", "details": { "Price": "10 EUR" } },
                { "id": "b", "label": "Beta" },
            ] }),
        ),
        ("multi_select", json!({})),
        ("ranking", json!({})),
        ("number", json!({})),
        ("date", json!({})),
        ("file", json!({})),
        ("photo", json!({})),
        ("text", json!({ "images": [{ "image": 0 }] })),
        (
            "single_select",
            json!({ "options": [
                { "id": "a", "label": "Alpha", "image": 0 },
                { "id": "b", "label": "Beta" },
            ] }),
        ),
        ("location", json!({})),
    ] {
        assert_eq!(alone(kind, extra.clone()), None, "{kind} {extra}");
    }

    let second = question("text", json!({ "id": "r" }));
    assert_eq!(of(&asking(json!([confirm, second]))), None);
    let mut described = asking(json!([confirm]));
    described["description"] = json!("This cannot be undone.");
    assert_eq!(of(&described), None);
    // Nothing is offered for a prompt of another shape.
    for other in [
        r#"{"questions":[{"title":"Which color?"}]}"#,
        "[]",
        "not JSON",
    ] {
        assert_eq!(quick(other), None, "{other}");
    }
}

#[test]
fn no_prompt_holds_or_asks_for_a_credential() {
    let titled = |kind: &str, title: &str| one(question(kind, json!({ "title": title })));
    for title in [
        "Password",
        "What is your API key?",
        "Enter the GitHub token for the server",
        "Device code",
        "Paste the pairing code",
    ] {
        assert_eq!(titled("text", title), Err(Fault::Invalid), "{title}");
    }
    assert_eq!(
        one(question(
            "textarea",
            json!({ "title": "Settings", "id": "api_key" })
        )),
        Err(Fault::Invalid)
    );
    for title in ["What should the page say?", "Which city?", "비고"] {
        assert!(titled("text", title).is_ok(), "{title}");
    }
    // Picking a way to sign in gives nothing away.
    assert!(titled("single_select", "Password or token?").is_ok());
    assert_eq!(titled("boolean", SECRET), Err(Fault::Invalid));
    // Also when an escape hides it from a look at the raw text.
    let body = asking(json!([question(
        "boolean",
        json!({ "description": SECRET })
    )]))
    .to_string()
    .replace("ghp_", "gh\\u0070_");
    assert!(matches!(decode(&body), Err(Fault::Invalid)));
}

#[test]
fn a_credential_is_recognized_by_its_english_or_korean_name() {
    let titled = |kind: &str, title: &str| one(question(kind, json!({ "title": title })));
    for title in [
        "Access tokens",
        "Personal access token for GitHub",
        "Security code",
        "비밀번호",
        "비밀번호를 입력하세요",
        "서버 비밀번호가 무엇인가요?",
        "비밀번호 (서버용)",
        "보안 코드를 알려주세요",
        "복구 코드 입력",
        "API 키",
        "GitHub API 키를 여기에 붙여 넣어 주세요",
        "액세스 토큰 값을 입력해 주세요",
        "Slack access token을 입력하세요",
    ] {
        assert_eq!(titled("text", title), Err(Fault::Invalid), "{title}");
    }
    // Names of other things, and questions about credentials.
    for title in [
        "Design token",
        "Name of the design token",
        "Name of the token",
        "How should users reset their password?",
        "디자인 토큰을 입력하세요",
        "디자인 token 이름",
        "토큰 이름",
        "비밀번호 재설정 안내 문구",
        "비밀번호 입력 화면의 제목",
        "API 키 발급 절차",
        "암호화 방식은 무엇인가요?",
    ] {
        assert!(titled("text", title).is_ok(), "{title}");
    }
    let hinted = question(
        "textarea",
        json!({ "placeholder": "비밀번호를 입력하세요" }),
    );
    assert_eq!(one(hinted), Err(Fault::Invalid));
    // A PIN can be typed as a number; tokens are counted.
    assert_eq!(titled("number", "핀번호"), Err(Fault::Invalid));
    assert!(titled("number", "토큰").is_ok());
    assert!(titled("number", "Tokens").is_ok());
}

#[test]
fn a_one_time_code_may_be_asked_for_but_no_other_code_and_nothing_beside_it() {
    let asks = |text: &str| {
        [
            one(question("text", json!({ "title": text }))).map(drop),
            one(question(
                "text",
                json!({ "title": "Value", "description": text }),
            ))
            .map(drop),
        ]
    };
    for text in [
        "One-time code",
        "One-time code for example.com",
        "one time codes",
        "OTP",
        "What is your OTP?",
        "Verification code",
        "Enter the verification code from the text message",
        "Login code",
        "Sign-in code",
        "Sign in code",
        "Authentication code",
        "Paste your 2FA code here",
        "인증번호",
        "인증 번호를 알려주세요",
        "example.com 인증번호 입력",
        "인증 코드를 입력하세요",
        "확인 코드",
        "로그인 코드가 무엇인가요?",
        "일회용 코드를 여기에 적어 주세요",
        "OTP를 입력하세요",
        "OTP 코드를 입력해 주세요",
        "비밀번호는 이미 입력했습니다. 문자로 받은 인증번호를 알려 주세요.",
        "The saved login filled the password. Enter the code from the text message.",
    ] {
        assert_eq!(asks(text), [Ok(()), Ok(())], "{text}");
    }
    assert!(one(question("number", json!({ "title": "인증번호" }))).is_ok());
    for id in ["otp", "code", "verification_code"] {
        assert!(one(question("text", json!({ "id": id }))).is_ok(), "{id}");
    }

    for text in [
        "Enter your passcode",
        "PIN",
        "Enter your 4-digit PIN",
        "What is the PIN code?",
        "Security code",
        "Enter the CVC",
        "Device code",
        "User code",
        "Authorization code",
        "Pairing code",
        "One-time device code",
        "Recovery code",
        "Enter one of your backup codes",
        "Login token",
        "One-time password",
        "OTP secret",
        "OTP secret key",
        "Paste the OTP seed",
        "Enter the seed for the OTP",
        "Authenticator setup key",
        "보안 코드",
        "카드의 보안코드를 입력하세요",
        "페어링 코드",
        "복구 코드를 알려주세요",
        "OTP 시크릿을 입력하세요",
        "OTP 시드",
        "OTP 비밀 키",
        "Enter your password/OTP",
        "Enter your password, email, and verification code",
        "Enter your OTP and password for example.com",
        "비밀번호와 인증번호를 입력하세요",
        "비밀번호, 이메일, 인증번호를 입력하세요",
        "비밀번호를 입력하고 인증번호를 입력하세요",
        "인증번호와 비밀번호를 입력하세요",
        "비밀번호 / OTP",
    ] {
        let refused = Err(Fault::Invalid);
        assert_eq!(asks(text), [refused, refused], "{text}");
    }
    for title in [
        "Password and one-time code",
        "Password / one-time code",
        "Password, email, verification code",
        "Verification code and password for example.com",
        "Password (and OTP)",
    ] {
        let named = one(question("text", json!({ "title": title })));
        assert_eq!(named, Err(Fault::Invalid), "{title}");
    }
    for id in ["password_otp", "otp_secret", "otp_seed"] {
        let named = one(question("text", json!({ "id": id, "title": "Value" })));
        assert_eq!(named, Err(Fault::Invalid), "{id}");
    }
}

#[test]
fn no_text_around_an_open_answer_asks_for_a_credential() {
    let asks = [
        "Please paste your API key here.",
        "We deploy tonight. Enter the host, user, and password",
        "To go on, I need your access token.",
        "What is your password in the staging system?",
        "GitHub token",
        "아래에 비밀번호를 입력하세요.",
        "배포하려면 필요합니다. API 키를 알려주세요.",
    ];
    let mentions = [
        "Never enter your password here.",
        "Please do not paste an API key.",
        "The page where users enter their password.",
        "Enter the name of the token, not its value.",
        "Enter a design token.",
        "The server stores the API key.",
        "Reset password",
        "비밀번호는 입력하지 마세요.",
        "비밀번호를 알려 주지 마세요.",
        "비밀번호를 보내는 메일의 문구입니다.",
        "비밀번호 재설정 안내에 씁니다.",
    ];
    let choice = |field: &str, text: &str| {
        let mut choice = question("single_select", json!({ "allow_other": true }));
        choice["options"][0][field] = json!(text);
        choice
    };
    let card = |field: &str, text: &str, question: Value| {
        let mut prompt = asking(json!([question]));
        prompt[field] = json!(text);
        stored(&prompt).map(drop)
    };
    let open = || question("text", json!({ "title": "Value" }));
    let all = |text: &str| {
        [
            one(question("text", json!({ "description": text }))).map(drop),
            one(question("textarea", json!({ "reason": text }))).map(drop),
            one(question(
                "single_select",
                json!({ "allow_other": true, "description": text }),
            ))
            .map(drop),
            card("title", text, open()),
            card("description", text, open()),
        ]
    };
    for text in asks {
        for outcome in all(text) {
            assert_eq!(outcome, Err(Fault::Invalid), "{text}");
        }
    }
    for text in mentions {
        for outcome in all(text) {
            assert_eq!(outcome, Ok(()), "{text}");
        }
    }
    for field in ["label", "description"] {
        let refused = one(choice(field, "Paste your API key"));
        assert_eq!(refused, Err(Fault::Invalid), "{field}");
        // An option may be a way to sign in.
        assert!(one(choice(field, "API key")).is_ok(), "{field}");
    }
    // Without anything to type, nothing can be given away.
    let closed = question("boolean", json!({ "title": "Ready?" }));
    assert_eq!(card("description", asks[0], closed), Ok(()));
}

#[test]
fn a_repeated_key_or_too_large_a_request_is_refused() {
    let twice = r#"{"title":"A","questions":[{"id":"q","id":"r","type":"text","title":"T"}]}"#;
    assert!(matches!(decode(twice), Err(Fault::Invalid)));
    let large = " ".repeat(MAX_BODY + 1);
    assert!(matches!(decode(&large), Err(Fault::Limited)));
}

#[test]
fn a_default_is_a_possible_answer() {
    for (kind, good, bad) in [
        ("single_select", json!("a"), json!("z")),
        ("multi_select", json!(["a", "c"]), json!(["a", "a"])),
        ("ranking", json!(["c", "a", "b"]), json!(["c", "a"])),
        ("boolean", json!(false), json!("no")),
        ("text", json!("two\nlines"), json!("  ")),
        ("textarea", json!("two\nlines"), json!("  ")),
        ("number", json!(-2.5), json!("2")),
        ("date", json!("2028-02-29"), json!("2027-02-29")),
        ("time", json!("23:59"), json!("24:00")),
        (
            "datetime",
            json!("2027-01-31T09:30"),
            json!("2027-01-31T09:30Z"),
        ),
        (
            "date_range",
            json!({ "start": "2027-01-01", "end": "2027-01-01" }),
            json!({ "start": "2027-01-02", "end": "2027-01-01" }),
        ),
        ("color", json!("#00ff7F"), json!("red")),
        ("location", json!("Seoul Station"), json!(7)),
    ] {
        let of = |value: &Value| one(question(kind, json!({ "default": value })));
        assert!(of(&good).is_ok(), "{kind}: {good}");
        assert_eq!(of(&bad), Err(Fault::Invalid), "{kind}: {bad}");
    }
    let file = json!({ "default": { "name": "a.txt", "content": "a" } });
    assert_eq!(one(question("file", file)), Err(Fault::Invalid));
    for extra in [
        json!({ "default": ["00000000000000000000000000000000"] }),
        json!({ "default": { "image_start": 0, "image_count": 1 } }),
        json!({ "default": "A picture" }),
    ] {
        assert_eq!(one(question("photo", extra)), Err(Fault::Invalid));
    }
}

#[test]
fn a_condition_names_an_earlier_question_and_an_answer_it_can_have() {
    let of = |first: Value, equals: Value| {
        stored(&asking(json!([
            first,
            { "id": "then", "type": "text",
              "visible_when": { "question": "q", "equals": equals } },
        ])))
        .map(drop)
    };
    assert_eq!(of(question("multi_select", json!({})), json!("b")), Ok(()));
    assert_eq!(of(question("boolean", json!({})), json!(false)), Ok(()));
    for (kind, equals) in [
        ("multi_select", json!("z")),
        ("multi_select", json!(["b"])),
        ("boolean", json!("true")),
        ("ranking", json!("a")),
        ("file", json!("a.txt")),
        ("photo", json!(1)),
    ] {
        let refused = of(question(kind, json!({})), equals.clone());
        assert_eq!(refused, Err(Fault::Invalid), "{kind}: {equals}");
    }
    let bounded = question("number", json!({ "validation": { "max": 5 } }));
    assert_eq!(of(bounded, json!(6)), Err(Fault::Invalid));
    // Not itself, and not one that comes later.
    for id in ["first", "second"] {
        let prompt = asking(json!([
            { "id": "first", "type": "boolean", "visible_when": { "question": id, "equals": true } },
            { "id": "second", "type": "boolean" },
        ]));
        assert_eq!(stored(&prompt), Err(Fault::Invalid), "{id}");
    }
}

#[test]
fn exactly_the_visible_questions_are_answered() {
    let prompt = stored(&asking(json!([
        { "id": "ship", "type": "boolean", "allow_delegate": true },
        { "id": "count", "type": "number", "visible_when": { "question": "ship", "equals": true } },
        { "id": "why", "type": "text", "required": false,
          "visible_when": { "question": "count", "equals": 2 } },
    ])))
    .expect("a prompt");
    let (yes, no) = (value(json!(true)), value(json!(false)));
    let skipped = json!({ "state": "skipped" });
    for answers in [
        json!({ "ship": no }),
        json!({ "ship": { "state": "delegated" } }),
        json!({ "ship": yes, "count": value(json!(1)) }),
        // The same number, written differently.
        json!({ "ship": yes, "count": value(json!(2.0)), "why": skipped }),
    ] {
        assert!(validate(&prompt, &answers).is_ok(), "{answers}");
    }
    for answers in [
        json!({}),
        json!([]),
        json!({ "ship": yes }),
        json!({ "ship": yes, "count": skipped }),
        json!({ "ship": no, "count": value(json!(2)) }),
        // Hidden with the question it depends on.
        json!({ "ship": no, "why": skipped }),
        json!({ "ship": yes, "count": value(json!(2)) }),
        json!({ "ship": no, "other": yes }),
    ] {
        assert_eq!(
            validate(&prompt, &answers),
            Err(Fault::Invalid),
            "{answers}"
        );
    }
}

#[test]
fn an_answer_has_the_one_form_of_its_question() {
    let choice = || question("single_select", json!({ "allow_other": true }));
    let option = json!({ "state": "answered", "option": "a" });
    assert_eq!(answer(choice(), option.clone()), Ok("q: Alpha".to_owned()));
    let other = |text: &str| json!({ "state": "answered", "other": text });
    assert_eq!(answer(choice(), other("Delta")), Ok("q: Delta".to_owned()));
    assert_eq!(
        answer(question("single_select", json!({})), other("Delta")),
        Err(Fault::Invalid)
    );
    for bad in [
        other(" "),
        other(&"x".repeat(501)),
        other(SECRET),
        value(json!("a")),
        json!({ "state": "answered", "options": ["a"] }),
        json!({ "state": "answered", "option": null }),
        json!({ "state": "answered", "option": "a", "other": "b" }),
        json!({ "state": "skipped" }),
        json!({ "state": "delegated" }),
        json!({ "state": "approved" }),
        json!("a"),
    ] {
        assert_eq!(answer(choice(), bad.clone()), Err(Fault::Invalid), "{bad}");
    }
    assert_eq!(
        answer(question("text", json!({})), option),
        Err(Fault::Invalid)
    );
}

#[test]
fn values_stay_within_their_bounds() {
    let decimal = || {
        question(
            "number",
            json!({ "validation": { "min": 0.1, "max": 1, "step": 0.1 } }),
        )
    };
    let short = || {
        question(
            "text",
            json!({ "validation": { "min_length": 2, "max_length": 3 } }),
        )
    };
    for (question, good) in [
        (decimal(), json!(0.3)),
        (decimal(), json!(1)),
        (question("number", json!({})), json!(0.123)),
        // Characters, not bytes.
        (short(), json!("한국어")),
        (question("textarea", json!({})), json!("a\r\n\tb")),
        (question("time", json!({})), json!("08:05:09")),
    ] {
        assert!(answer(question, value(good.clone())).is_ok(), "{good}");
    }
    for (question, bad) in [
        (decimal(), json!(0.35)),
        (decimal(), json!(0)),
        (decimal(), json!(1.1)),
        (short(), json!("a")),
        (short(), json!("abcd")),
        (question("text", json!({})), json!("a\u{200b}b")),
        (question("time", json!({})), json!("8:05")),
        (question("date", json!({})), json!("0000-01-01")),
        (question("date", json!({})), json!("2027-13-01")),
        (question("color", json!({})), json!("#12345")),
        (
            question("date_range", json!({})),
            json!({ "start": "2027-01-01", "end": "2027-01-02", "zone": "UTC" }),
        ),
    ] {
        assert_eq!(
            answer(question, value(bad.clone())),
            Err(Fault::Invalid),
            "{bad}"
        );
    }
}

#[test]
fn multiline_defaults_obey_the_same_bounds_and_guards() {
    for kind in ["text", "textarea"] {
        let with_default = |text: &str| {
            question(
                kind,
                json!({ "validation": { "min_length": 3, "max_length": 5 }, "default": text }),
            )
        };
        for good in ["가\n👍", "가\r\n👍", "가\u{2028}👍\u{2029}나"] {
            let prompt = one(with_default(good)).expect("a multiline default");
            assert_eq!(prompt["default"], good, "line breaks are never rewritten");
        }
        for bad in ["가\n", "가\n👍\n나나", "\n \n", "a\n\0b", "a\n\u{202e}b"] {
            assert_eq!(one(with_default(bad)), Err(Fault::Invalid), "{bad:?}");
        }
        let secret = format!("first line\n{SECRET}");
        assert_eq!(
            one(question(kind, json!({ "default": secret }))),
            Err(Fault::Invalid)
        );
    }
    assert_eq!(
        one(question("location", json!({ "default": "Seoul\nStation" }))),
        Err(Fault::Invalid)
    );
}

#[test]
fn multiline_answers_keep_limits_controls_and_one_summary_line() {
    for kind in ["text", "textarea"] {
        let prompt = || {
            question(
                kind,
                json!({ "validation": { "min_length": 3, "max_length": 5 } }),
            )
        };
        assert_eq!(
            answer(prompt(), value(json!("가\n👍"))),
            Ok("q: 가 👍".to_owned())
        );
        assert!(answer(prompt(), value(json!("가\r\n👍"))).is_ok());
        assert!(answer(prompt(), value(json!("가\u{2028}👍\u{2029}나"))).is_ok());
        for bad in [
            "a\n",
            "가\n👍\n나나",
            "\n \n",
            "a\n\0b",
            "a\n\u{202e}b",
            SECRET,
        ] {
            assert_eq!(
                answer(prompt(), value(json!(bad))),
                Err(Fault::Invalid),
                "{kind}: {bad:?}"
            );
        }
        let with_secret = format!("first line\n{SECRET}");
        assert_eq!(
            answer(question(kind, json!({})), value(json!(with_secret))),
            Err(Fault::Invalid)
        );
    }
    let choice = || question("single_select", json!({ "allow_other": true }));
    let other = |text: &str| json!({ "state": "answered", "other": text });
    let at_limit = format!("{}\n👍", "가".repeat(498));
    assert!(answer(choice(), other(&at_limit)).is_ok());
    assert_eq!(
        answer(choice(), other(&format!("{at_limit}나"))),
        Err(Fault::Invalid)
    );
    for bad in ["\n \n", "a\n\0b", "a\n\u{202e}b", SECRET] {
        assert_eq!(answer(choice(), other(bad)), Err(Fault::Invalid), "{bad:?}");
    }
    // Newlines in an answer never create apparent extra questions.
    assert_eq!(
        answer(choice(), other("First\nOther question: yes\r\nlast")),
        Ok("q: First Other question: yes last".to_owned())
    );
    for (kind, default, most) in [("text", 500, 1000), ("textarea", 4000, 8000)] {
        let at_limit = format!("{}\n👍", "가".repeat(default - 2));
        assert!(answer(question(kind, json!({})), value(json!(at_limit))).is_ok());
        assert_eq!(
            answer(
                question(kind, json!({})),
                value(json!(format!("{at_limit}나")))
            ),
            Err(Fault::Invalid)
        );
        let explicit = || question(kind, json!({ "validation": { "max_length": most } }));
        let longest = format!("{}\n👍", "가".repeat(most - 2));
        assert!(answer(explicit(), value(json!(longest))).is_ok());
        assert_eq!(
            answer(explicit(), value(json!(format!("{longest}나")))),
            Err(Fault::Invalid)
        );
    }
    for bad in ["Seoul\nStation", "Seoul\rStation", "Seoul\u{2028}Station"] {
        assert_eq!(
            answer(question("location", json!({})), value(json!(bad))),
            Err(Fault::Invalid)
        );
    }
}

#[test]
fn a_file_is_named_but_never_quoted() {
    let file = |name: &str, content: &str| {
        answer(
            question("file", json!({})),
            value(json!({ "name": name, "content": content })),
        )
    };
    assert_eq!(
        file("guests.csv", "name\nsentinel\n"),
        Ok("q: guests.csv (file)".to_owned())
    );
    assert!(file("full.txt", &"x".repeat(16 * 1024)).is_ok());
    let secret = format!("a\n{SECRET}\n");
    let large = "x".repeat(16 * 1024 + 1);
    for (name, content) in [
        ("../a.txt", "a"),
        ("a\\b.txt", "a"),
        ("..", "a"),
        ("", "a"),
        ("a.txt", ""),
        ("a.txt", "a\0b"),
        ("a.txt", large.as_str()),
        ("a.txt", secret.as_str()),
    ] {
        assert_eq!(file(name, content), Err(Fault::Invalid), "{name:?}");
    }
}

#[test]
fn a_summary_says_in_words_what_was_chosen() {
    let prompt = stored(&asking(json!([
        question("multi_select", json!({ "title": "Where" })),
        question("ranking", json!({ "id": "order", "title": "Order" })),
        { "id": "size", "type": "number", "title": "Size", "unit": "GB" },
        { "id": "days", "type": "date_range", "title": "Days" },
        { "id": "live", "type": "boolean", "title": "Live" },
        { "id": "text", "type": "textarea", "title": "Text" },
        { "id": "tint", "type": "color", "title": "Tint", "allow_delegate": true },
    ])))
    .expect("a prompt");
    let summary = validate(
        &prompt,
        &json!({
            "q": { "state": "answered", "options": ["c", "a"] },
            "order": { "state": "answered", "options": ["b", "c", "a"] },
            "size": value(json!(5)),
            "days": value(json!({ "start": "2027-01-01", "end": "2027-01-03" })),
            "live": value(json!(false)),
            "text": value(json!("one\n\n two")),
            "tint": { "state": "delegated" },
        }),
    );
    assert_eq!(
        summary.expect("a summary"),
        "Where: Gamma, Alpha\nOrder: Beta > Gamma > Alpha\nSize: 5 GB\n\
         Days: 2027-01-01 to 2027-01-03\nLive: No\nText: one two\nTint: Left to the bot"
    );
}

#[test]
fn a_long_summary_keeps_a_line_for_every_question() {
    let questions: Vec<Value> = (0..12)
        .map(|n| {
            json!({ "id": format!("q{n}"), "type": "textarea",
                    "title": format!("{n} {}", "질문".repeat(100)) })
        })
        .collect();
    let answers: serde_json::Map<String, Value> = (0..12)
        .map(|n| (format!("q{n}"), value(json!("답변".repeat(100)))))
        .collect();
    let prompt = stored(&asking(json!(questions))).expect("a prompt");
    let summary = validate(&prompt, &Value::Object(answers)).expect("a summary");
    assert!(summary.len() <= 1024, "{}", summary.len());
    let lines: Vec<&str> = summary.lines().collect();
    assert_eq!(lines.len(), 12, "{summary}");
    for (n, line) in lines.iter().enumerate() {
        assert!(line.starts_with(&format!("{n} 질문")), "{line}");
        assert!(line.contains("…: 답변") && line.ends_with('…'), "{line}");
    }
}

#[test]
fn pictures_are_within_the_gallery_they_are_bound_to() {
    let prompt = asking(json!([{ "id": "look", "type": "image_select", "options": [
        { "id": "a", "label": "Left", "image": 0 }, { "id": "b", "label": "Right", "image": 1 },
    ] }]));
    let mut prompt = Prompt::parse(decode(&prompt.to_string()).expect("fields")).expect("a prompt");
    assert_eq!(
        prompt.questions[0].galleries(&[(7, 1)]),
        Err(Fault::Invalid)
    );
    assert_eq!(prompt.questions[0].galleries(&[(7, 2)]), Ok(()));
    let shown = prompt.finish().expect("a prompt");
    assert_eq!(shown["questions"][0]["image_cursor"], json!("7"));
    assert_eq!(shown["questions"][0]["options"][0]["image_cursor"], "7");
    assert_eq!(shown["questions"][0]["options"][1]["image_cursor"], "7");
}

#[test]
fn questions_and_choices_show_pictures_from_several_galleries() {
    let images: Vec<Value> = (0..7)
        .map(|n| json!({ "image": n % 3, "gallery": n / 3 }))
        .collect();
    for kind in ["single_select", "multi_select"] {
        let body = asking(json!([question(
            kind,
            json!({
                "images": images,
                "options": [
                    { "id": "a", "label": "Newest", "image": 2 },
                    { "id": "b", "label": "Previous", "image": 1, "gallery": 1 },
                    { "id": "c", "label": "No picture" },
                ],
            })
        )]));
        let shown = illustrated(body, &[(90, 3), (70, 3), (50, 3)]).expect("galleries");
        let q = &shown["questions"][0];
        assert_eq!(q["images"][0]["image_cursor"], "90");
        assert_eq!(q["images"][3]["image_cursor"], "70");
        assert_eq!(q["images"][6]["image_cursor"], "50");
        assert_eq!(q["options"][0]["image_cursor"], "90");
        assert_eq!(q["options"][1]["image_cursor"], "70");
        assert!(q["options"][2].get("image_cursor").is_none());
        assert!(q.get("image_cursor").is_none());
        let picked = if kind == "single_select" {
            json!({ "state": "answered", "option": "b" })
        } else {
            json!({ "state": "answered", "options": ["b"] })
        };
        assert_eq!(
            validate(&shown, &json!({ "q": picked })),
            Ok("q: Previous".to_owned())
        );
    }
}

#[test]
fn mixed_image_select_never_names_a_single_misleading_gallery() {
    let body = |images: Value, previous: u32| {
        asking(json!([{
            "id": "q", "type": "image_select", "images": images,
            "options": [
                { "id": "a", "label": "First", "image": 0, "gallery": 1 },
                { "id": "b", "label": "Second", "image": 1, "gallery": previous },
            ],
        }]))
    };
    let galleries = [(90, 2), (70, 2)];
    let mixed = illustrated(body(json!([]), 0), &galleries).expect("mixed galleries");
    let q = &mixed["questions"][0];
    assert!(q.get("image_cursor").is_none());
    assert_eq!(q["options"][0]["image_cursor"], "70");
    assert_eq!(q["options"][1]["image_cursor"], "90");
    let single = illustrated(body(json!([{ "image": 0, "gallery": 1 }]), 1), &galleries)
        .expect("one previous gallery");
    assert_eq!(single["questions"][0]["image_cursor"], "70");
    let mixed = illustrated(body(json!([{ "image": 0 }]), 1), &galleries).expect("mixed header");
    assert_eq!(mixed["questions"][0]["image_cursor"], "70");
    assert_eq!(mixed["questions"][0]["images"][0]["image_cursor"], "90");
}

#[test]
fn picture_fields_are_checked_and_cursors_cannot_be_supplied() {
    for bad in [
        question(
            "text",
            json!({ "images": [{ "image": 0, "image_cursor": "7" }] }),
        ),
        question("text", json!({ "images": [{ "image": -1 }] })),
        question("text", json!({ "images": [{ "image": 0.5 }] })),
        question("text", json!({ "images": [{ "image": 0, "gallery": -1 }] })),
        question(
            "text",
            json!({ "images": [{ "image": 0, "gallery": "1" }] }),
        ),
        question(
            "text",
            json!({ "images": [{ "image": 0, "url": "https://example.com" }] }),
        ),
        question("text", json!({ "images": [{ "gallery": 1 }] })),
        question("text", json!({ "images": [0] })),
        question(
            "single_select",
            json!({ "options": [
            { "id": "a", "label": "Alpha", "gallery": 1 },
            { "id": "b", "label": "Beta" },
        ] }),
        ),
        question(
            "single_select",
            json!({ "options": [
            { "id": "a", "label": "Alpha", "image": 0, "image_cursor": "7" },
            { "id": "b", "label": "Beta" },
        ] }),
        ),
    ] {
        assert_eq!(
            stored(&asking(json!([bad.clone()]))),
            Err(Fault::Invalid),
            "{bad}"
        );
    }
    for extra in [
        json!({ "images": [{ "image": 2 }] }),
        json!({ "images": [{ "image": 0, "gallery": 2 }] }),
        json!({ "options": [
            { "id": "a", "label": "Alpha", "image": 2 },
            { "id": "b", "label": "Beta" },
        ] }),
        json!({ "options": [
            { "id": "a", "label": "Alpha", "image": 0, "gallery": 2 },
            { "id": "b", "label": "Beta" },
        ] }),
    ] {
        let body = asking(json!([question("single_select", extra)]));
        assert_eq!(illustrated(body, &[(90, 2), (70, 1)]), Err(Fault::Invalid));
    }
    let body = asking(json!([question(
        "text",
        json!({ "images": [{ "image": 0 }] })
    )]));
    assert_eq!(illustrated(body, &[]), Err(Fault::Invalid));
}

#[test]
fn photo_questions_take_only_non_sensitive_photo_answers() {
    for extra in [
        json!({ "title": "Password" }),
        json!({ "title": "복구 코드 입력" }),
        json!({ "description": "Paste your API key here" }),
        json!({ "allow_other": true }),
        json!({ "placeholder": "Choose" }),
        json!({ "validation": { "max_selected": 6 } }),
        json!({ "recommended": "a" }),
    ] {
        assert_eq!(
            one(question("photo", extra.clone())),
            Err(Fault::Invalid),
            "{extra}"
        );
    }
    let mut card = asking(json!([question("photo", json!({}))]));
    card["description"] = json!("Paste your API key here");
    assert_eq!(stored(&card), Err(Fault::Invalid));
    let photos = |ids: Value| json!({ "state": "answered", "image_ids": ids });
    assert_eq!(
        answer(
            question("photo", json!({})),
            photos(json!(["00000000000000000000000000000000"]))
        ),
        Ok("q: 1 photo".to_owned())
    );
    for bad in [
        photos(json!([])),
        photos(json!([
            "00000000000000000000000000000000",
            "00000000000000000000000000000000"
        ])),
        photos(json!(["ABCDEF00000000000000000000000000"])),
        photos(json!(["0000000000000000000000000000000"])),
        photos(json!(["0000000000000000000000000000000g"])),
        photos(json!([0])),
        photos(json!("00000000000000000000000000000000")),
        value(json!(["00000000000000000000000000000000"])),
        json!({ "state": "answered", "image_start": 0, "image_count": 1 }),
        json!({ "state": "answered", "image_ids": ["00000000000000000000000000000000"], "value": "" }),
        json!({ "state": "skipped", "image_ids": ["00000000000000000000000000000000"] }),
    ] {
        assert_eq!(
            answer(question("photo", json!({})), bad.clone()),
            Err(Fault::Invalid),
            "{bad}"
        );
    }
    assert_eq!(
        answer(
            question("text", json!({})),
            photos(json!(["00000000000000000000000000000000"]))
        ),
        Err(Fault::Invalid)
    );
}

#[test]
fn photo_ranges_follow_prompt_order_and_leave_non_answers_unchanged() {
    let prompt = stored(&asking(json!([
        { "id": "z", "type": "photo" },
        { "id": "a", "type": "photo" },
        { "id": "skip", "type": "photo", "required": false },
        { "id": "decide", "type": "photo", "allow_delegate": true },
        { "id": "shown", "type": "boolean" },
        { "id": "hidden", "type": "photo", "visible_when": { "question": "shown", "equals": true } },
    ]))).expect("photo prompt");
    let id = |n| format!("{n:032x}");
    let mut answers = json!({
        "a": { "state": "answered", "image_ids": [id(3), id(4), id(5), id(6)] },
        "z": { "state": "answered", "image_ids": [id(1), id(2)] },
        "skip": { "state": "skipped" },
        "decide": { "state": "delegated" },
        "shown": { "state": "answered", "value": false },
    });
    assert!(validate(&prompt, &answers).is_ok());
    assert_eq!(
        take_photos(&prompt, &mut answers),
        Ok((1..=6).map(id).collect())
    );
    assert_eq!(
        answers,
        json!({
            "z": { "state": "answered", "image_start": 0, "image_count": 2 },
            "a": { "state": "answered", "image_start": 2, "image_count": 4 },
            "skip": { "state": "skipped" },
            "decide": { "state": "delegated" },
            "shown": { "state": "answered", "value": false },
        })
    );
}

#[test]
fn photo_upload_ids_are_distinct_and_limited_across_the_entire_card() {
    let prompt = stored(&asking(json!([
        { "id": "a", "type": "photo" }, { "id": "b", "type": "photo" },
    ])))
    .expect("photo prompt");
    let ids = |first, last| {
        (first..=last)
            .map(|n| format!("{n:032x}"))
            .collect::<Vec<_>>()
    };
    for (a, b) in [
        (ids(1, 6), ids(7, 7)),
        (ids(1, 2), ids(2, 3)),
        (ids(1, 7), ids(8, 8)),
    ] {
        let mut answers = json!({
            "a": { "state": "answered", "image_ids": a },
            "b": { "state": "answered", "image_ids": b },
        });
        assert_eq!(validate(&prompt, &answers), Err(Fault::Invalid));
        let unchanged = answers.clone();
        assert_eq!(take_photos(&prompt, &mut answers), Err(Fault::Invalid));
        assert_eq!(answers, unchanged);
    }
    let prompt = stored(&asking(json!([
        { "id": "a", "type": "photo", "required": false },
        { "id": "b", "type": "photo", "allow_delegate": true },
    ])))
    .expect("optional photos");
    let mut answers = json!({ "a": { "state": "skipped" }, "b": { "state": "delegated" } });
    let unchanged = answers.clone();
    assert!(validate(&prompt, &answers).is_ok());
    assert_eq!(take_photos(&prompt, &mut answers), Ok(Vec::new()));
    assert_eq!(answers, unchanged);
}

#[test]
fn offered_names_can_be_told_apart_and_shown() {
    let named = |id: i64, name: &str| (id, Some(name.to_owned()), None);
    let rows = [
        named(1, "Helper"),
        named(2, "Helper"),
        named(3, "Writer"),
        named(4, "gpj.\u{202e}exe"),
        named(5, SECRET),
        (6, None, None),
    ];
    let labels: Vec<String> = offered(Entity::Bot, &rows)
        .expect("options")
        .into_iter()
        .map(|option| option.label)
        .collect();
    assert_eq!(
        labels,
        [
            "Helper (ID 1)",
            "Helper (ID 2)",
            "Writer",
            "Bot 4",
            "Bot 5",
            "Bot 6"
        ]
    );
    assert!(matches!(
        offered(Entity::Node, &[]),
        Err(Fault::Unavailable)
    ));
    let many: Vec<Row> = (0..=100).map(|id| (id, None, None)).collect();
    assert!(matches!(offered(Entity::Node, &many), Err(Fault::Limited)));
}

/// Only nodes the bot may use are offered: approved, and open to it.
#[tokio::test]
async fn nodes_to_choose_from_are_those_open_to_the_bot() {
    let database = Database::create().await;
    let state = AppState::new(database.pool.clone());
    let device = database.pair().await;
    let session = state.chat.create(device, "Bot").await.expect("add a bot");
    let bot = state.chat.session_bot(device, session).await.expect("bot");
    let mut nodes = Vec::new();
    for (key, name, scopes, bots) in [
        (1u8, "Desk", 1, None),
        (2, "Closed", 1, Some(Vec::<i64>::new())),
        (3, "Pending", 0, None),
        (4, "Lab", 1, Some(vec![bot])),
    ] {
        let node: i64 = sqlx::query_scalar(
            "INSERT INTO croffle.devices (kind, key_hash, name) VALUES ('node', $1, $2) \
             RETURNING id",
        )
        .bind(vec![key; 32])
        .bind(name)
        .fetch_one(&database.pool)
        .await
        .expect("add a node");
        if scopes != 0 {
            sqlx::query(
                "INSERT INTO croffle.node_grants (node_id, scopes, granted_by, bot_ids) \
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(node)
            .bind(scopes)
            .bind(device)
            .bind(bots)
            .execute(&database.pool)
            .await
            .expect("approve the node");
        }
        nodes.push(node.to_string());
    }
    let context = Context {
        pool: &state.pool,
        ai: &state.ai,
        events: &state.events,
        nodes: &state.nodes,
        channels: &state.channels,
        device,
        session,
        bot,
        turn: 0,
        approval_mode: ApprovalMode::Auto,
        question_cursor: None,
        reaction_room: None,
        calls: None,
        call: None,
    };
    let ask = |recommended: &str| {
        asking(
            json!([{ "id": "where", "type": "entity_select", "entity": "node",
                        "recommended": recommended }]),
        )
    };
    let fields = decode(&ask(&nodes[3]).to_string()).expect("fields");
    let prompt = prepare(&context, fields).await.expect("a prompt");
    assert_eq!(
        prompt["questions"][0]["options"],
        json!([
            { "id": nodes[0], "label": "Desk", "description": "Offline" },
            { "id": nodes[3], "label": "Lab", "description": "Offline" },
        ])
    );
    let fields = decode(&ask(&nodes[1]).to_string()).expect("fields");
    let closed = prepare(&context, fields).await;
    assert_eq!(closed, Err(Fault::Invalid));
    drop(state);
    database.drop().await;
}
