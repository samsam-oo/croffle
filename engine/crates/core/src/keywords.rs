//! Vocabulary shared by local chat and document matching.

use std::collections::HashSet;
use std::sync::LazyLock;

/// Most [`terms`] of one message.
pub const MAX_TERMS: usize = 8;

/// Korean particles dropped from the end of a word, longest first.
pub const PARTICLES: [&str; 21] = [
    "에서", "으로", "에게", "까지", "부터", "처럼", "보다", "하고", "을", "를", "이", "가", "은",
    "는", "의", "에", "로", "와", "과", "도", "만",
];

/// Words that say nothing about a chat's subject: function words, requests,
/// greetings, and dates.
pub const FILLER: &str = "\
    about after all also and any are because before but can chat chats could did does doesn doing \
    don for from get give had has have hello her hey him his how into isn its let make making \
    may more most much need new not now off one onto our out over please she should some tell \
    than thank thanks that the their them then there these they this those too under use using \
    very want was were what when where which who why will with won would you your \
    am best better good ii iv ok pm \
    add answer build change check create error explain find fix help idea issue list look message \
    note plan problem project question run send set show start stop summary test text thing try \
    update work write \
    today tomorrow yesterday week month year monday tuesday wednesday thursday friday saturday \
    sunday january february march april june july august september october november december \
    그거 그건 그것 그게 그냥 그래 그럼 그리고 근데 같이 거기 계속 나의 내가 네가 누가 누구 다시 다음 \
    대한 대해 때문 많이 말해 모두 모든 무슨 무엇 뭐가 뭔가 뭔지 빨리 아니 아직 어디 어떤 어떻게 언제 \
    얼마 여기 우리 위한 위해 이거 이건 이것 이게 이런 이랑 이번 이제 이해 일단 저거 저건 저것 저게 \
    저기 전체 정도 정말 제가 제일 조금 지난 지금 진짜 가장 통해 하나 하지만 함께 혹시 새로운 \
    뭐야 뭐지 이야기 \
    가능 감사 개선 검토 결과 경우 계획 공유 관련 내용 답변 대화 도움 만들기 메모 목록 문의 문제 방법 \
    변경 보여 부탁 비교 사용 삭제 생각 생성 설명 소개 수정 시작 실행 아이디어 안내 안녕 알려 오류 완료 \
    요약 요청 이유 작성 작업 적용 정리 준비 질문 채팅 처리 처음 추가 추천 테스트 프로젝트 확인 \
    그제 내일 모레 어제 오늘 오전 오후 요즘 월요일 화요일 수요일 목요일 금요일 토요일 일요일 \
    작년 올해 내년";

/// More words that say nothing in a message to a bot: talk about the
/// conversation itself, and bare verbs.
const TALK: &str = "\
    again anything back called conversation conversations decide decided earlier else \
    ever everything first here history import imported just know last like memory \
    mentioned messages name named names often old past previous previously recall remind \
    remember said say something still talk talked time told used yes \
    그때 나중 네 이전 예전 지난번 저번 전에 저번에 과거 정한 나눈 있었던 말한 말해줘 찾아줘 해줘 줘요 \
    거야 거지 건지 되나 되지 될까 돼요 맞나 맞아 맞지 없어 없지 이름 있나 있는 있던 있어 있어요 있지 \
    가기 받는 있을 자주 좋아 좋은 하기 하는 하던 하더라 하지 해서";

/// Korean stems of the same kind, whatever ending follows.
const STEMS: [&str; 16] = [
    "기억",
    "알려",
    "안녕",
    "고마워",
    "괜찮",
    "누구",
    "뭐",
    "뭘",
    "무엇",
    "어느",
    "어디",
    "어때",
    "어떤",
    "언제",
    "얼마",
    "했",
];

/// What a message is about: its distinct content words in lower case, at
/// most [`MAX_TERMS`], without filler and Korean particles. A code such as
/// `KR-77-3105` or `v2.3.1` stays one term, punctuation included; all other
/// terms are letters and digits only.
pub fn terms(input: &str) -> Vec<String> {
    let mut terms = Vec::new();
    for run in input.split(|c: char| !c.is_alphanumeric() && !joins(c)) {
        let run = run.trim_matches(joins);
        if let Some(code) = code(run) {
            add(&mut terms, code.to_ascii_lowercase());
        } else {
            for word in run.split(joins) {
                if let Some(word) = content(word) {
                    add(&mut terms, word);
                }
            }
        }
        if terms.len() >= MAX_TERMS {
            terms.truncate(MAX_TERMS);
            break;
        }
    }
    terms
}

/// Grammatical suffixes accepted as forms of one piece of recall evidence.
const RECALL_SUFFIXES: &[&str] = &[
    "에서는",
    "에서도",
    "에는",
    "에도",
    "으로는",
    "으로",
    "에서",
    "에게",
    "까지",
    "부터",
    "처럼",
    "보다",
    "하고",
    "한테",
    "이랑",
    "이의",
    "이고",
    "이고요",
    "이다",
    "입니다",
    "이며",
    "이라",
    "이어서",
    "이라서",
    "이라면",
    "인",
    "를",
    "을",
    "이",
    "가",
    "은",
    "는",
    "의",
    "에",
    "로",
    "와",
    "과",
    "도",
    "만",
    "할",
    "하는",
    "하기",
    "한다",
    "했다",
    "합니다",
    "해요",
    "해서",
    "하며",
    "인가요",
    "인가",
    "이야",
    "이지",
    "야",
];

/// Conservative vocabulary for unsolicited recall. Requests are not subject
/// evidence, and grammatical variants of one word never count twice.
pub fn recall_terms(input: &str) -> Vec<String> {
    let mut kept: Vec<String> = terms(input)
        .into_iter()
        .filter(|term| {
            // A single letter followed by a Korean particle (C로, A는)
            // is no stronger evidence than that letter on its own.
            !request(term)
                && !(term.as_bytes()[0].is_ascii_alphabetic() && PARTICLES.contains(&&term[1..]))
        })
        .map(|term| {
            if term.chars().all(hangul)
                && let Some(stem) = ["하기", "하는", "할", "인가요", "인가", "이야", "이지", "야"]
                    .iter()
                    .find_map(|&ending| term.strip_suffix(ending))
                && stem.chars().count() >= 2
            {
                return stem.to_owned();
            }
            term
        })
        .collect();
    // Keep the shorter shared form, irrespective of query order. The list
    // has at most MAX_TERMS entries, so no extra vocabulary/index is needed.
    for at in (0..kept.len()).rev() {
        if kept.iter().enumerate().any(|(other, term)| {
            (term.len() < kept[at].len() || (term == &kept[at] && other < at))
                && form_of(term, &kept[at])
        }) {
            kept.remove(at);
        }
    }
    kept
}

fn request(term: &str) -> bool {
    matches!(term, "주세요" | "해주세요" | "해줄래")
        || [
            "부탁", "도와", "설명", "추천", "보여", "진행", "요약", "알려", "말해",
        ]
        .iter()
        .any(|&root| {
            term.strip_prefix(root).is_some_and(|ending| {
                [
                    "해",
                    "해줘",
                    "해주세요",
                    "해줄래",
                    "해줘요",
                    "줘",
                    "주세요",
                    "줄래",
                    "줘요",
                ]
                .contains(&ending)
            })
        })
}

/// Whether `word` is just `base` with an accepted grammatical suffix.
fn form_of(base: &str, word: &str) -> bool {
    word.strip_prefix(base).is_some_and(|ending| {
        ending.is_empty()
            || RECALL_SUFFIXES.contains(&ending)
            || (base.is_ascii() && !recall_identifier(base) && matches!(ending, "s" | "es"))
    })
}

/// Whether automatic discovery can possibly meet its evidence threshold.
pub fn recallable(terms: &[String]) -> bool {
    terms.len() >= 2 || terms.iter().any(|term| recall_identifier(term))
}

/// A bounded SQL regular expression for a whole content word or identifier.
/// Only a finite list of Korean grammatical suffixes is accepted, never an
/// arbitrary prefix/suffix inside another word. English plurals are accepted.
pub fn recall_pattern(term: &str) -> String {
    let mut literal = String::new();
    for c in term.chars() {
        if c.is_alphanumeric() {
            literal.push(c);
        } else if !literal.ends_with(" +") {
            literal.push_str(" +");
        }
    }
    let plural = if term.is_ascii() && !recall_identifier(term) {
        "s|es|"
    } else {
        ""
    };
    static SUFFIXES: LazyLock<String> = LazyLock::new(|| RECALL_SUFFIXES.join("|"));
    format!("(^| ){literal}({plural}{})?( |$)", SUFFIXES.as_str())
}

/// A structured ASCII identifier can stand alone; an ordinary word cannot.
pub fn recall_identifier(term: &str) -> bool {
    code(term).is_some_and(|code| code == term)
}

fn hangul(c: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&c)
}

fn add(terms: &mut Vec<String>, term: String) {
    if !terms.contains(&term) {
        terms.push(term);
    }
}

fn joins(c: char) -> bool {
    matches!(c, '-' | '.' | '_')
}

/// The code `run` starts with: ASCII letters and digits with punctuation
/// inside. What follows is a particle or an ending.
fn code(run: &str) -> Option<&str> {
    let end = run.find(|c: char| !c.is_ascii()).unwrap_or(run.len());
    let code = run[..end].trim_end_matches(joins);
    let has = |test: fn(char) -> bool| code.contains(test);
    (code.len() <= 48
        && has(joins)
        && has(|c| c.is_ascii_digit())
        && has(|c| c.is_ascii_alphabetic()))
    .then_some(code)
}

fn content(token: &str) -> Option<String> {
    static SKIP: LazyLock<HashSet<&str>> = LazyLock::new(|| {
        FILLER
            .split_whitespace()
            .chain(TALK.split_whitespace())
            .collect()
    });
    if token.is_empty() || token.len() > 96 || !token.contains(char::is_alphabetic) {
        return None;
    }
    let mut token = token.to_lowercase();
    if SKIP.contains(token.as_str()) || STEMS.iter().any(|stem| token.starts_with(stem)) {
        return None;
    }
    // A final 도 often belongs to the name itself (e.g. 제주도).
    let word = ["에서는", "에서도", "에는", "에도", "한테"]
        .into_iter()
        .chain(PARTICLES)
        .filter(|p| *p != "도")
        .find_map(|p| token.strip_suffix(p).filter(|w| w.chars().count() >= 2))
        .unwrap_or(&token);
    let length = word.chars().count();
    if SKIP.contains(word) || !(2..=48).contains(&length) || (length == 2 && word.is_ascii()) {
        return None;
    }
    let end = word.len();
    token.truncate(end);
    Some(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terms_drop_conversation_noise_but_keep_names_and_short_korean_stems() {
        for noise in [
            "안녕! 지난번에 했던 대화 기억나? 다시 알려줘",
            "Hello, can you remember what we talked about last time?",
            "그거 어디서 언제 하기로 했었지? 뭐였더라",
            "%_\\ 42 a of 가 -.- _",
        ] {
            assert!(terms(noise).is_empty(), "{noise}");
        }
        assert_eq!(
            terms("지난번 해오름 프로젝트에서 정한 색상은 뭐였어?"),
            ["해오름", "색상"]
        );
        assert_eq!(terms("제주도 제주도에서 서울에는"), ["제주도", "서울"]);
        assert_eq!(terms("ZePhYr%_ zephyr의"), ["zephyr"]);
        assert_eq!(
            terms("one two three four five six seven eight nine").len(),
            8
        );
    }

    #[test]
    fn automatic_recall_keeps_subjects_not_requests_or_single_word_stems() {
        assert!(recall_terms("내용을 알려줘 부탁해 도와줘").is_empty());
        assert_eq!(
            recall_terms("몬스테라를 분갈이할 때 펄라이트를 얼마나 섞지?"),
            ["몬스테라", "분갈이", "펄라이트", "섞지"]
        );
        assert!(recall_identifier("kr-77-3105"));
        assert!(!recall_identifier("harbor"));
        for (repeated, base) in [
            ("server servers", "server"),
            ("servers server", "server"),
            ("사료 사료인", "사료"),
            ("사료인 사료", "사료"),
        ] {
            let terms = recall_terms(repeated);
            assert_eq!(terms, [base]);
            assert!(!recallable(&terms), "{repeated}");
        }
        assert!(recallable(&recall_terms("server capacity")));
        assert!(recallable(&recall_terms("kr-77-3105")));
    }

    #[test]
    fn a_code_is_one_term_and_other_punctuation_separates() {
        assert_eq!(terms("송장 KR-77-3105는?"), ["송장", "kr-77-3105"]);
        assert_eq!(terms("펌웨어 v2.3.1이 최신이야?")[1], "v2.3.1");
        assert_eq!(
            terms("next.js well-known 끝났어.2번은 2026-12-28"),
            ["next", "well", "known", "끝났어", "2번"]
        );
    }
}
