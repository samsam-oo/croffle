//! Folders for the loose chats the helper model left out, found on this
//! engine by the words their titles share.
//!
//! Only whole words count, ignoring case: no filler or request words, no
//! words of one syllable or under [`MIN_LETTERS`] letters except acronyms
//! (CI, DB), none next to a digit (dates, counts, IDs), and no web addresses
//! or mentions. A Korean word counts without its particle, an English plural
//! as its singular. Many Korean nouns end like a particle, though (고양이,
//! 제주도), so an ending that could belong to the noun is cut only when
//! another title word shows the rest to be a word of its own. Likewise 은
//! and 는 also end verbs (어울리는), so they alone show a noun only after a
//! syllable that ends no verb. A Korean compound (제주여행) counts as its
//! parts when the titles have them as words of their own.
//!
//! The chats of a folder all share the same words, never just a chain of
//! pairs. Titles sharing several words come first, wherever the words stand
//! and whoever else has one of them; a single shared word counts only for
//! titles that are mainly about it.

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use super::{CATCH_ALLS, Folders, Group, Loose, MIN_FILED};

/// Fewest letters of a word that is not Korean.
const MIN_LETTERS: usize = 3;
/// Most characters of a word; longer ones are generated.
const MAX_LETTERS: usize = 24;
/// Most words of a title that is mainly about each of them.
const FOCUSED: usize = 4;
/// How many words at its start a longer title is mainly about.
const LEADING: usize = 2;
/// Most shared words a folder title is made of.
const TITLE_WORDS: usize = 3;

/// Words that say nothing about a chat's subject: function words, requests,
/// greetings, and dates.
const FILLER: &str = "\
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

/// What a word ending says about the rest of the word, its stem.
#[derive(Clone, Copy)]
enum Ending {
    /// Always a particle.
    Particle,
    /// A particle or the end of the noun.
    Unsure,
    /// Never the end of a noun, but the stem need not be one either.
    Verbal,
}

/// Korean endings, each before the shorter ones it ends in, and whether the
/// syllable before must (`Some(true)`) or must not end in a consonant.
const ENDINGS: [(&str, Option<bool>, Ending); 34] = [
    ("해주세요", None, Ending::Verbal),
    ("해줘", None, Ending::Verbal),
    ("하기", None, Ending::Verbal),
    ("하는", None, Ending::Verbal),
    ("하고", None, Ending::Verbal),
    ("해서", None, Ending::Verbal),
    ("해", None, Ending::Unsure),
    ("에서는", None, Ending::Particle),
    ("에서도", None, Ending::Particle),
    ("에서의", None, Ending::Particle),
    ("에서", None, Ending::Particle),
    ("에게", None, Ending::Particle),
    ("에는", None, Ending::Particle),
    ("에도", None, Ending::Particle),
    ("에", None, Ending::Particle),
    ("으로는", Some(true), Ending::Particle),
    ("으로", Some(true), Ending::Particle),
    ("까지", None, Ending::Particle),
    ("부터", None, Ending::Particle),
    ("한테", None, Ending::Particle),
    ("보다", None, Ending::Particle),
    ("처럼", None, Ending::Particle),
    ("을", Some(true), Ending::Particle),
    ("를", None, Ending::Particle),
    ("은", Some(true), Ending::Verbal),
    ("는", None, Ending::Verbal),
    ("이", Some(true), Ending::Unsure),
    ("가", Some(false), Ending::Unsure),
    ("과", Some(true), Ending::Unsure),
    ("와", Some(false), Ending::Unsure),
    ("로", None, Ending::Unsure),
    ("도", None, Ending::Unsure),
    ("만", None, Ending::Unsure),
    ("의", None, Ending::Unsure),
];

/// Endings of Korean verbs and sentences that leave no noun.
const PREDICATES: [&str; 22] = [
    "줘", "까", "니다", "세요", "어요", "아요", "해요", "에요", "예요", "나요", "네요", "까요",
    "는지", "는데", "은데", "하면", "되면", "하다", "한다", "했다", "있어", "없어",
];

/// Syllables that end many Korean nouns, but hardly any stem of a verb or
/// an adjective that 은 or 는 follows.
const NOUN_ENDS: &str = "\
    거고계교규도료류마모바배버부뷰사샤세소쇼스아야어여외요위유의\
    재저제조처초카터테토트파포표프해호화회효휴\
    학국북육족력약책험임램업갑급봇넷켓";

/// A word as it stands in a title.
struct Word<'a> {
    shown: &'a str,
    /// `shown` in lower case.
    key: Cow<'a, str>,
    /// The length of the stem in bytes, the same in `shown` and `key`.
    stem: Option<(usize, Ending)>,
}

/// A word that titles are compared by.
struct Term<'w> {
    key: &'w str,
    shown: &'w str,
}

/// A chat without a folder and its distinct terms in title order.
struct Topic<'a, 'w> {
    chat: &'a Loose,
    terms: Vec<Term<'w>>,
}

impl Topic<'_, '_> {
    fn has(&self, key: &str) -> bool {
        self.terms.iter().any(|term| term.key == key)
    }

    fn is_about(&self, key: &str) -> bool {
        self.terms.len() <= FOCUSED || self.terms[..LEADING].iter().any(|term| term.key == key)
    }
}

/// Adds to `groups` folders for those of `chats` in none of them yet. The
/// chats' titles have passed [`crate::chat::tree::checked`]. Resolve shared
/// words just like a title from the helper, never guessing between branches.
pub(super) fn supplement<'a>(
    chats: impl IntoIterator<Item = &'a Loose>,
    folders: &'a Folders,
    groups: &mut Vec<Group<'a>>,
) {
    let filed: HashSet<i64> = groups
        .iter()
        .flat_map(|group| group.chats.iter().map(|(id, _)| *id))
        .collect();
    let filler: HashSet<&str> = FILLER.split_whitespace().chain(CATCH_ALLS).collect();
    let titles: Vec<(&Loose, Vec<Word<'_>>)> = chats
        .into_iter()
        .filter(|(id, title)| !filed.contains(id) && !title.starts_with('/'))
        .map(|chat| (chat, words(&chat.1, &filler, |_| true)))
        .collect();
    let forms = forms(titles.iter().flat_map(|(_, words)| words));
    let mut free: Vec<Topic<'_, '_>> = titles
        .iter()
        .map(|&(chat, ref words)| Topic {
            chat,
            terms: terms(words, &forms),
        })
        .collect();
    let known: HashSet<&str> = free
        .iter()
        .flat_map(|topic| &topic.terms)
        .map(|term| term.key)
        .collect();
    for topic in &mut free {
        for term in std::mem::take(&mut topic.terms) {
            add_parts(&mut topic.terms, term, &known, &filler);
        }
    }
    for several in [true, false] {
        while let Some((title, chats)) = strongest(&free, several) {
            free.retain(|topic| !chats.iter().any(|(id, _)| *id == topic.chat.0));
            if let Ok(Some(destination)) = folders.named(&title) {
                groups.push(Group { destination, chats });
            }
        }
    }
}

/// The most telling words of a chat's messages or a folder's saved titles.
/// As in the title matcher, different forms of a word can back one another
/// up. Repeating a word in one message, however, gives it no extra weight.
/// Prefer a name or acronym at equal frequency, then the first occurrence.
pub(super) fn keywords<'a>(texts: impl Iterator<Item = &'a str>, limit: usize) -> Vec<String> {
    static SKIP: LazyLock<HashSet<&str>> = LazyLock::new(|| {
        FILLER
            .split_whitespace()
            .chain(CATCH_ALLS)
            .chain(
                "again already anything done else enough everything fine first fixed \
                 going got great here just keep know last like next okay only really right \
                 see something still sure take think time understand well yes yet \
                 간단히 그러면 그래서 그런 나는 너무 맞아 먼저 뭔데 알겠어 이렇게 해줘"
                    .split_whitespace(),
            )
            .collect()
    });

    let inputs: Vec<_> = texts
        .map(|text| {
            words(text, &SKIP, |part| {
                // Bare addresses, file paths and assignments are not topic words.
                !part.contains(['/', '\\', '=']) && !part.trim_end_matches('.').contains('.')
            })
        })
        .collect();
    let forms = forms(inputs.iter().flatten());
    let mut scores = HashMap::new();
    for input in &inputs {
        for term in terms(input, &forms) {
            let first = scores.len();
            let (count, shown, _) = scores.entry(term.key).or_insert((0, term.shown, first));
            *count += 1;
            if !shown.contains(char::is_uppercase) && term.shown.contains(char::is_uppercase) {
                *shown = term.shown;
            }
        }
    }
    let mut ranked = Vec::with_capacity(limit.min(scores.len()));
    for (count, shown, first) in scores.into_values() {
        let rank = (
            Reverse(count),
            !shown.contains(char::is_uppercase),
            first,
            shown,
        );
        let at = ranked.partition_point(|other| *other < rank);
        if at < limit {
            if ranked.len() == limit {
                ranked.pop();
            }
            ranked.insert(at, rank);
        }
    }
    ranked
        .into_iter()
        .map(|(_, _, _, shown)| shown.to_owned())
        .collect()
}

/// All the spellings in which each stem occurs.
fn forms<'w, 'a: 'w>(
    words: impl Iterator<Item = &'w Word<'a>>,
) -> HashMap<&'w str, HashSet<&'w str>> {
    let mut forms: HashMap<&str, HashSet<&str>> = HashMap::new();
    for word in words {
        let key: &str = &word.key;
        if let Some((stem, _)) = word.stem {
            forms.entry(&key[..stem]).or_default().insert(key);
        }
        if matches!(word.stem, None | Some((_, Ending::Unsure))) {
            forms.entry(key).or_default().insert(key);
        }
    }
    forms
}

/// The words of `title` that may tell its subject.
fn words<'a>(title: &'a str, filler: &HashSet<&str>, keep: impl Fn(&str) -> bool) -> Vec<Word<'a>> {
    // All in capitals, any short word looks like an acronym.
    let shouted = !title
        .chars()
        .any(|c| c.is_lowercase() || Script::of(c) == Script::Hangul);
    title
        .split_whitespace()
        .filter(|part| !part.contains("://") && !part.contains('@') && keep(part))
        .flat_map(|part| part.split(|c: char| !c.is_alphanumeric()))
        .flat_map(runs)
        .filter_map(word)
        .filter(|word| {
            let key: &str = &word.key;
            !(shouted && key.len() < MIN_LETTERS)
                && !filler.contains(key)
                && !word
                    .stem
                    .is_some_and(|(stem, _)| filler.contains(&key[..stem]))
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Script {
    Hangul,
    Digit,
    Other,
}

impl Script {
    fn of(c: char) -> Self {
        match c {
            '가'..='힣' => Self::Hangul,
            c if c.is_numeric() => Self::Digit,
            _ => Self::Other,
        }
    }
}

/// `part` cut where Korean meets another script ("Rust로"), without digits,
/// the units after them ("3번째"), and letters mixed with them ("a1b2").
fn runs(part: &str) -> Vec<&str> {
    let mut runs = Vec::new();
    let mut rest = part;
    let mut before = None;
    while let Some(first) = rest.chars().next() {
        let script = Script::of(first);
        let end = rest
            .find(|c: char| Script::of(c) != script)
            .unwrap_or(rest.len());
        let (run, tail) = rest.split_at(end);
        let mixed = before == Some(Script::Digit)
            || script == Script::Other && tail.starts_with(char::is_numeric);
        if script != Script::Digit && !mixed {
            runs.push(run);
        }
        before = Some(script);
        rest = tail;
    }
    runs
}

/// The word `shown`, all in one script; `None` when it is too short, too
/// long, or no noun.
fn word(shown: &str) -> Option<Word<'_>> {
    let letters = shown.chars().count();
    if letters > MAX_LETTERS {
        return None;
    }
    if !shown.starts_with(|c: char| Script::of(c) == Script::Hangul) {
        let singular = shown.is_ascii() && letters > 4 && {
            let end = shown[letters - 2..].to_ascii_lowercase();
            end.ends_with('s') && !["ss", "us", "is"].contains(&end.as_str())
        };
        let acronym = letters == 2 && shown.chars().all(|c| c.is_ascii_uppercase());
        return (letters >= MIN_LETTERS || acronym).then(|| Word {
            shown,
            key: if shown.chars().any(char::is_uppercase) {
                Cow::Owned(shown.to_lowercase())
            } else {
                Cow::Borrowed(shown)
            },
            stem: singular.then_some((letters - 1, Ending::Unsure)),
        });
    }
    let found = ENDINGS.iter().find_map(|&(ending, closed, kind)| {
        let stem = shown.strip_suffix(ending)?;
        follows(stem, closed).then_some((stem, kind))
    });
    let stem = match found {
        // One syllable is no stem to go by.
        Some((stem, Ending::Unsure)) if stem.chars().count() < 2 => None,
        Some((stem, _)) if stem.chars().count() < 2 => return None,
        Some((stem, Ending::Verbal))
            if matches!(&shown[stem.len()..], "은" | "는") && ends_noun(stem) =>
        {
            Some((stem.len(), Ending::Particle))
        }
        Some((stem, kind)) => Some((stem.len(), kind)),
        None if PREDICATES.iter().any(|end| shown.ends_with(end)) => return None,
        None => None,
    };
    (letters >= 2).then_some(Word {
        shown,
        key: Cow::Borrowed(shown),
        stem,
    })
}

/// Whether the Korean `stem` ends in a consonant or not as `closed` asks.
fn follows(stem: &str, closed: Option<bool>) -> bool {
    match (closed, stem.chars().next_back()) {
        (Some(closed), Some(last)) => {
            // Every 28th syllable from the first one on has no final consonant.
            closed != (u32::from(last) - u32::from('가')).is_multiple_of(28)
        }
        _ => true,
    }
}

/// Whether the Korean `stem` before 은 or 는 can only be a noun: not a verb,
/// an adjective, or a noun with another particle.
fn ends_noun(stem: &str) -> bool {
    let Some(last) = stem.chars().next_back() else {
        return false;
    };
    if stem.ends_with("부터") || stem.ends_with("한테") || stem.ends_with("하고") {
        return false;
    }
    if NOUN_ENDS.contains(last) {
        return true;
    }
    // Final ㄴ, ㄹ, and ㅇ: verbs with ㄹ lose it here, none has ㅇ, and of
    // those with ㄴ there are only 안다 and 신다. 만 and 랑 are particles.
    let last_consonant = (u32::from(last) - u32::from('가')) % 28;
    matches!(last_consonant, 4 | 8 | 21) && !"안신만랑".contains(last)
}

/// Adds `term` to `terms` unless it is there.
fn add<'w>(terms: &mut Vec<Term<'w>>, term: Term<'w>) {
    if !terms.iter().any(|other| other.key == term.key) {
        terms.push(term);
    }
}

/// Adds `term` to `terms`, a Korean compound as its parts: a `known` term
/// before another one or before a `filler` word, which is left out. Each
/// part has at least two syllables, and nothing remains between them.
fn add_parts<'w>(
    terms: &mut Vec<Term<'w>>,
    term: Term<'w>,
    known: &HashSet<&str>,
    filler: &HashSet<&str>,
) {
    let key = term.key;
    let korean = key.starts_with(|c: char| Script::of(c) == Script::Hangul);
    // A Korean syllable takes three bytes.
    let parts = (6..=key.len().saturating_sub(6))
        .step_by(3)
        .filter(|_| korean)
        .map(|at| key.split_at(at))
        .find(|(first, rest)| {
            known.contains(first) && (known.contains(rest) || filler.contains(rest))
        });
    let Some((first, rest)) = parts else {
        add(terms, term);
        return;
    };
    for key in [first, rest] {
        if !filler.contains(key) {
            add_parts(terms, Term { key, shown: key }, known, filler);
        }
    }
}

/// The distinct terms of `words`, given the words `forms` lists for each
/// possible stem.
fn terms<'w>(words: &'w [Word<'_>], forms: &HashMap<&str, HashSet<&str>>) -> Vec<Term<'w>> {
    let attested = |key: &str| forms.get(key).is_some_and(|forms| forms.len() > 1);
    let mut terms: Vec<Term<'w>> = Vec::with_capacity(words.len());
    for word in words {
        let key: &str = &word.key;
        let (key, shown) = match word.stem {
            Some((stem, Ending::Particle)) => (&key[..stem], &word.shown[..stem]),
            Some((stem, _)) if attested(&key[..stem]) && !attested(key) => {
                (&key[..stem], &word.shown[..stem])
            }
            Some((_, Ending::Verbal)) => continue,
            _ => (key, word.shown),
        };
        add(&mut terms, Term { key, shown });
    }
    terms
}

/// The folder title and chats of the largest group in `free`, of equal ones
/// the first: chats sharing `several` words, or else mainly about one.
fn strongest<'a>(free: &[Topic<'a, '_>], several: bool) -> Option<(String, Vec<&'a Loose>)> {
    let mut holders: HashMap<&str, Vec<usize>> = HashMap::new();
    for (index, topic) in free.iter().enumerate() {
        for term in &topic.terms {
            holders.entry(term.key).or_default().push(index);
        }
    }
    let mut best = Vec::new();
    let mut found = Vec::new();
    // The fewest chats that make a group better than `best`.
    let mut fewest = MIN_FILED;
    for topic in free {
        for (at, term) in topic.terms.iter().enumerate() {
            let having = &holders[term.key];
            if having.len() < fewest {
                continue;
            }
            // Several words: the term with each later one. One: just itself.
            let others = if several {
                &topic.terms[at + 1..]
            } else {
                &topic.terms[at..=at]
            };
            for other in others {
                let having_other = &holders[other.key];
                if having_other.len() < fewest {
                    continue;
                }
                found.clear();
                found.extend(having.iter().copied().filter(|index| {
                    having_other.binary_search(index).is_ok()
                        && (several || free[*index].is_about(term.key))
                }));
                if found.len() >= fewest {
                    fewest = found.len() + 1;
                    std::mem::swap(&mut best, &mut found);
                }
            }
        }
    }
    if best.is_empty() {
        return None;
    }
    let members: Vec<&Topic<'a, '_>> = best.iter().map(|&index| &free[index]).collect();
    let title: Vec<&str> = shared(&members)
        .iter()
        .take(TITLE_WORDS)
        .map(|term| term.shown)
        .collect();
    let chats = members.iter().map(|member| member.chat).collect();
    Some((title.join(" "), chats))
}

/// The terms all `members` have, as the first one shows them.
fn shared<'t, 'w>(members: &[&'t Topic<'_, 'w>]) -> Vec<&'t Term<'w>> {
    let Some((first, others)) = members.split_first() else {
        return Vec::new();
    };
    first
        .terms
        .iter()
        .filter(|term| others.iter().all(|other| other.has(term.key)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loose(titles: &[&str]) -> Vec<Loose> {
        titles
            .iter()
            .zip(1..)
            .map(|(title, id)| (id, (*title).to_owned()))
            .collect()
    }

    /// The folders made of `titles`, as titles and chat numbers from 1.
    fn folders(titles: &[&str]) -> Vec<(String, Vec<i64>)> {
        let chats = loose(titles);
        let mut groups = Vec::new();
        let existing = super::super::folders::sample(&[], &[]);
        supplement(&chats, &existing, &mut groups);
        groups
            .into_iter()
            .map(|group| {
                let ids = group.chats.iter().map(|(id, _)| *id).collect();
                (group.destination.title().to_owned(), ids)
            })
            .collect()
    }

    fn folder(title: &str, chats: &[i64]) -> (String, Vec<i64>) {
        (title.to_owned(), chats.to_vec())
    }

    #[test]
    fn joins_a_korean_noun_with_and_without_particles() {
        for other in [
            "냉장고에 넣을 반찬",
            "냉장고에서 나는 소리",
            "냉장고를 옮기는 날",
            "냉장고가 시끄러움",
            "냉장고는 어디 제품",
            "냉장고의 수명",
        ] {
            assert_eq!(
                folders(&["냉장고", "피아노 연습", other]),
                [folder("냉장고", &[1, 3])],
                "{other}"
            );
        }
        // No title has the bare noun.
        assert_eq!(
            folders(&["거실이 추움", "거실은 넓은 편"]),
            [folder("거실", &[1, 2])]
        );
    }

    #[test]
    fn keeps_nouns_that_end_like_a_particle() {
        assert_eq!(
            folders(&["고양이 사료", "고양이 병원"]),
            [folder("고양이", &[1, 2])]
        );
        assert_eq!(
            folders(&["고양이 사료", "고양이가 아픔", "고양 맛집"]),
            [folder("고양이", &[1, 2])]
        );
        assert_eq!(
            folders(&["제주도 사진 고르기", "제주도에서 묵을 숙소"]),
            [folder("제주도", &[1, 2])]
        );
    }

    #[test]
    fn joins_a_korean_noun_with_the_same_particle_everywhere() {
        for (noun, titles) in [
            ("냉장고", ["냉장고는 시끄러움", "냉장고는 얼마나 오래 쓰나"]),
            ("제주도", ["제주도는 비쌈", "제주도는 언제 붐비나"]),
            ("여행", ["여행은 며칠이 좋을까", "여행은 누구랑 갈까"]),
            ("대학", ["대학은 언제 졸업", "대학은 휴학 중"]),
        ] {
            assert_eq!(folders(&titles), [folder(noun, &[1, 2])], "{titles:?}");
        }
        for titles in [
            ["어울리는 안경", "어울리는 신발"],
            ["다니는 학원", "다니는 회사"],
            ["맛있는 빵집", "맛있는 커피"],
            ["괜찮은 치과", "괜찮은 미용실"],
            ["내일부터는 금연", "내일부터는 운동"],
            ["올해는 금연", "올해는 저축"],
        ] {
            assert!(folders(&titles).is_empty(), "{titles:?}");
        }
    }

    #[test]
    fn joins_a_korean_compound_with_its_own_words_only() {
        assert_eq!(
            folders(&["제주여행 준비물", "제주 여행 사진"]),
            [folder("제주 여행", &[1, 2])]
        );
        assert_eq!(
            folders(&["제주여행 일정", "제주 맛집", "여행 가방"]),
            [folder("제주", &[1, 2])]
        );
        assert_eq!(
            folders(&["로그인오류 신고", "로그인 화면 디자인"]),
            [folder("로그인", &[1, 2])]
        );
        // Only a part of the word is known, or the first part is filler.
        assert!(folders(&["장기자랑 연습", "장기 이식"]).is_empty());
        assert!(folders(&["우리은행 계좌", "은행 업무"]).is_empty());
        assert!(folders(&["Carpet cleaning", "Car wash", "Pet food"]).is_empty());
    }

    #[test]
    fn joins_acronyms_but_no_other_short_words() {
        assert_eq!(
            folders(&["CI 빌드 실패", "CI에서 캐시 쓰기"]),
            [folder("CI", &[1, 2])]
        );
        assert_eq!(
            folders(&["DB backup", "Migrate the DB"]),
            [folder("DB", &[1, 2])]
        );
        for titles in [
            ["Go to Berlin", "Go to Paris"],
            ["GO TO BERLIN", "GO TO PARIS"],
            ["Dinner at 7 PM", "Dentist at 4 PM"],
        ] {
            assert!(folders(&titles).is_empty(), "{titles:?}");
        }
    }

    #[test]
    fn joins_long_titles_by_a_topic_near_the_start() {
        assert_eq!(
            folders(&[
                "Fixing Kubernetes ingress timeout after certificate rotation",
                "Upgrading Kubernetes nodes without downtime during office hours",
            ]),
            [folder("Kubernetes", &[1, 2])]
        );
        assert_eq!(
            folders(&[
                "우리집 냉장고 소음 원인 찾아서 수리 기사 부르기",
                "새벽마다 냉장고 모터 돌아가는 소리 녹음 파일 분석",
            ]),
            [folder("냉장고", &[1, 2])]
        );
    }

    #[test]
    fn unrelated_titles_do_not_hide_several_shared_words() {
        assert_eq!(
            folders(&[
                "Draft apology letter explaining delayed refund policy",
                "Customers confused about our new refund policy wording online",
                "Tax refund",
                "Privacy policy",
            ]),
            [folder("refund policy", &[1, 2])]
        );
    }

    #[test]
    fn joins_whole_words_of_other_scripts_in_any_case() {
        assert_eq!(
            folders(&["Kubernetes upgrade", "kubernetes에서 로그 보기"]),
            [folder("Kubernetes", &[1, 2])]
        );
        assert_eq!(
            folders(&["Unpaid invoices", "Invoice for the garage"]),
            [folder("invoice", &[1, 2])]
        );
        assert!(folders(&["Car wash", "Carpet cleaning"]).is_empty());
    }

    #[test]
    fn joins_nothing_by_words_without_a_subject() {
        for titles in [
            ["오", "오!"],
            ["안녕하세요", "안녕하세요!"],
            ["이거 어떻게 해요?", "저거 어떻게 해요?"],
            ["번호판 보이는 사진", "글씨 보이는 안경"],
            ["피아노 악보 추천해줘", "등산화 추천해줘"],
            ["About sourdough", "About taxes"],
            ["Best pizza in town", "Best laptop for travel"],
            ["Please help with piano", "Please help with taxes"],
            ["3월 12일 회식", "3월 14일 세차"],
            ["3번째 악보", "3번째 세탁소"],
            ["e2eprivate1a2b3c4d", "e2eprivate5a6b7c8d"],
            ["https://example.com/garden", "https://example.com/taxes"],
            ["/run docker ps", "/run docker images"],
            ["General", "general"],
            ["General settings", "General questions"],
        ] {
            assert!(folders(&titles).is_empty(), "{titles:?}");
        }
    }

    #[test]
    fn a_passing_mention_joins_nothing() {
        assert!(
            folders(&[
                "Garden",
                "Dentist appointment moved because neighbours visit our garden",
            ])
            .is_empty()
        );
    }

    #[test]
    fn prefers_chats_that_share_more_and_makes_no_chains() {
        assert_eq!(
            folders(&[
                "Berlin museum",
                "Lisbon hotel booking",
                "Berlin flight",
                "Lisbon hotel breakfast",
                "Museum hotel",
            ]),
            [folder("Lisbon hotel", &[2, 4]), folder("Berlin", &[1, 3])]
        );
    }

    #[test]
    fn a_shared_topic_cannot_choose_between_two_branches() {
        let chats = loose(&["Garden fence", "Garden pond"]);
        let existing =
            super::super::folders::sample(&[&["Home", "Garden"], &["Work", "Garden"]], &[]);
        let mut groups = Vec::new();
        supplement(&chats, &existing, &mut groups);
        assert!(groups.is_empty());
    }

    #[test]
    fn leaves_the_model_s_groups_alone() {
        let chats = loose(&["Garden fence", "Garden shed", "Garden pond", "Garden path"]);
        let mut groups = vec![Group {
            destination: super::super::Destination::New("Building".to_owned()),
            chats: vec![&chats[0], &chats[1]],
        }];
        let existing = super::super::folders::sample(&[&["Home", "GARDEN"]], &[]);
        supplement(&chats, &existing, &mut groups);
        let ids: Vec<Vec<i64>> = groups
            .iter()
            .map(|group| group.chats.iter().map(|(id, _)| *id).collect())
            .collect();
        assert_eq!(ids, [[1, 2], [3, 4]]);
        assert_eq!(groups[0].destination.title(), "Building");
        assert_eq!(groups[1].destination.title(), "GARDEN");
    }
}
