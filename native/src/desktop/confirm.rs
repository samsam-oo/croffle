//! What the app itself asks before the page can have it start, change or
//! remove the node.
//!
//! The engine's page only proposes: over plain HTTP, someone on the network
//! can change it. The question in the app's own window says all that is
//! allowed by it. Only the names of bots come from the engine; they are
//! cleaned and quoted.

use std::borrow::Cow;
use std::collections::HashMap;

use super::question::{Detail, Question, clean};
use crate::language::{korean, text};
use crate::managed::{Apply, Bot};

/// Every scope and its name on the page, in English and Korean.
const SCOPES: [(u32, &str, &str); 5] = [
    (SHELL, "Shell", "셸"),
    (FILES, "Files", "파일"),
    (SCREEN, "Screen", "화면"),
    (8, "Browser", "브라우저"),
    (MCP, "MCP", "MCP"),
];
const SHELL: u32 = 1;
const FILES: u32 = 2;
const SCREEN: u32 = 4;
const MCP: u32 = 16;

/// More bots than these are only counted.
const NAMED_BOTS: usize = 8;

fn restarts() -> &'static str {
    text(
        "The node restarts, which ends its current work.",
        "노드가 다시 시작되면서 진행 중인 작업이 중단돼요.",
    )
}

/// Ends every question about starting the node.
fn starts_with_app() -> &'static str {
    if cfg!(windows) {
        text(
            "The node starts again with Croffle until you choose “Stop node”. \
             If you enable Start at login, this includes signing in to Windows.",
            "“노드 중지”를 선택할 때까지 Croffle과 함께 노드도 다시 시작돼요. 로그인 시 시작을 \
             켜면 Windows에 로그인할 때도 시작돼요.",
        )
    } else {
        text(
            "The node also starts whenever you open Croffle, until you choose “Stop node”.",
            "“노드 중지”를 선택할 때까지 Croffle을 열 때마다 노드도 시작돼요.",
        )
    }
}

/// Who may use this computer for what.
pub(super) struct Access<'a> {
    pub origin: &'a str,
    pub scopes: u32,
    /// `None` for every bot, also later ones.
    pub bot_ids: Option<&'a [i64]>,
    /// The app's own snapshot, in the order shown in Settings.
    pub bots: &'a [Bot],
}

/// Asks to share this computer as `access` says. `running` when that
/// restarts the node.
pub(super) fn allow(access: &Access<'_>, running: bool) -> Question {
    let mut paragraphs = vec![warning(access.scopes)];
    if running {
        paragraphs.push(restarts().into());
    }
    paragraphs.push(starts_with_app().into());
    Question {
        title: text(
            "Allow bots to use this computer?",
            "봇이 이 컴퓨터를 쓰도록 허용할까요?",
        ),
        accept: Some(if running {
            text("Allow and restart", "허용하고 다시 시작")
        } else {
            text("Allow and start", "허용하고 시작")
        }),
        details: details(text("Permissions", "권한"), access, None),
        paragraphs,
    }
}

/// `access` is the local limit after the edit. When it differs from the
/// server grant, show both and warn about everything allowed locally.
pub(super) fn apply(access: &Access<'_>, granted: u32, action: Apply, running: bool) -> Question {
    let effect = match action {
        Apply::Bots if running => text(
            "Only bot access changes. The node keeps running.",
            "봇의 접근 권한만 바뀌어요. 노드는 계속 실행돼요.",
        ),
        Apply::Bots | Apply::Save => text(
            "This saves the changes without starting the node.",
            "변경 사항만 저장하고 노드는 시작하지 않아요.",
        ),
        Apply::Reconnect => text(
            "The node may reconnect to the server, briefly interrupting access.",
            "노드가 서버에 다시 연결되면서 접근이 잠시 끊길 수 있어요.",
        ),
        Apply::Restart => restarts(),
    };
    let (details, paragraphs) = if access.scopes == granted {
        (
            details(text("Permissions", "권한"), access, None),
            vec![effect.into(), warning(access.scopes)],
        )
    } else {
        (
            details(text("Allowed here", "여기서 허용"), access, Some(granted)),
            vec![
                effect.into(),
                text(
                    "Only permissions allowed in both places apply. The server can change its grant \
                     later without asking here.",
                    "양쪽에서 모두 허용한 권한만 적용돼요. 서버는 허용한 권한을 나중에 여기서 묻지 \
                     않고 바꿀 수 있어요.",
                )
                .into(),
                warning(access.scopes),
            ],
        )
    };
    Question {
        title: text(
            "Change access to this computer?",
            "이 컴퓨터의 접근 권한을 바꿀까요?",
        ),
        accept: Some(text("Apply changes", "변경 적용")),
        details,
        paragraphs,
    }
}

/// Asks to share again what was allowed before. The scopes of `access` are
/// those allowed on this computer, whatever the engine grants of them now: it
/// can grant the rest while the node runs.
pub(super) fn start(access: &Access<'_>) -> Question {
    Question {
        title: text(
            "Start the node on this computer?",
            "이 컴퓨터에서 노드를 시작할까요?",
        ),
        accept: Some(text("Start node", "노드 시작")),
        details: details(
            text("Allowed on this computer", "이 컴퓨터에서 허용"),
            access,
            None,
        ),
        paragraphs: vec![
            warning(access.scopes),
            text(
                "Not all of this may be available now. The server decides which of these \
                 permissions and which bots apply, and can change that later without asking here.",
                "이 중 일부는 지금 쓰지 못할 수 있어요. 이 가운데 어떤 권한과 봇을 적용할지는 \
                 서버가 정하고, 나중에 여기서 묻지 않고 바꿀 수 있어요.",
            )
            .into(),
            starts_with_app().into(),
        ],
    }
}

/// Asks to remove what an unfinished setup left on the engine at `origin`.
pub(super) fn remove(origin: &str) -> Question {
    Question {
        title: text(
            "Remove the unfinished node?",
            "설정이 끝나지 않은 노드를 제거할까요?",
        ),
        accept: Some(text("Remove node", "노드 제거")),
        details: vec![Detail::server(origin)],
        paragraphs: vec![
            text(
                "The setup did not finish. This removes what it left on the server. \
                 No files are deleted.",
                "설정이 끝나지 않았어요. 설정하면서 서버에 남은 것을 제거해요. 파일은 삭제하지 \
                 않아요.",
            )
            .into(),
        ],
    }
}

fn details(label: &'static str, access: &Access<'_>, grant: Option<u32>) -> Vec<Detail> {
    let bots = match access.bot_ids {
        None => text(
            "All bots, including new ones",
            "새로 만드는 봇을 포함한 모든 봇",
        )
        .to_owned(),
        Some([]) => text("None right now", "지금은 없음").to_owned(),
        Some(ids) => {
            let mut bots = bot_labels(access.bots, &ids[..ids.len().min(NAMED_BOTS)]);
            if ids.len() > NAMED_BOTS {
                let more = ids.len() - NAMED_BOTS;
                bots.push(if korean() {
                    format!("그 외 {more}개")
                } else {
                    format!("and {more} more")
                });
            }
            bots.join(", ")
        }
    };
    let server = Detail::server(access.origin);
    let permissions = Detail {
        label,
        value: names(access.scopes),
    };
    let bots = Detail {
        label: text("Bots", "봇"),
        value: bots,
    };
    match grant {
        None => vec![server, permissions, bots],
        Some(scopes) => {
            let grant = Detail {
                label: text("Granted by server", "서버에서 허용"),
                value: names(scopes),
            };
            vec![server, permissions, grant, bots]
        }
    }
}

fn warning(scopes: u32) -> Cow<'static, str> {
    // Commands and MCP servers run as the user, and so does what is clicked.
    let unlimited = scopes & (SHELL | SCREEN | MCP);
    if unlimited != 0 {
        let screen = if cfg!(windows) && scopes & SCREEN != 0 {
            text(
                " On Windows, sharing the primary display and allowing keyboard and mouse control \
                 requires your approval here each time. Stop node ends sharing. Screen has no \
                 built-in AI control on Windows.",
                " Windows에서 주 디스플레이를 공유하고 키보드와 마우스 조작을 허용하려면 매번 \
                 여기서 승인해야 해요. 노드를 중지하면 공유도 끝나요. Windows의 화면 권한에는 \
                 AI가 조작하는 기능이 내장되어 있지 않아요.",
            )
        } else {
            ""
        };
        let names = names(unlimited);
        if korean() {
            format!(
                "이 권한을 허용하면 내 연결된 기기와 봇이 이 컴퓨터에서 나와 똑같은 자격으로 \
                 행동할 수 있어요. {names} 권한으로는 홈 폴더뿐 아니라 내 계정이 접근할 수 있는 \
                 모든 것에 접근할 수 있어요. 봇은 승인 설정이 “수동”일 때만 먼저 물어봐요.{screen}"
            )
        } else {
            format!(
                "With these permissions, bots and your paired devices can act as you on this \
                 computer. {names} can reach everything your account can, not only your home \
                 folder. Bots do not ask first unless their approvals are Manual.{screen}"
            )
        }
        .into()
    } else if scopes & FILES != 0 {
        text(
            "With Files, bots and your paired devices can read and change files in your home \
             folder. Bots do not ask first unless their approvals are Manual.",
            "파일 권한을 허용하면 내 연결된 기기와 봇이 홈 폴더의 파일을 읽고 바꿀 수 있어요. 봇은 \
             승인 설정이 “수동”일 때만 먼저 물어봐요.",
        )
        .into()
    } else {
        text(
            "With Browser, bots and your paired devices can use a browser on this computer. \
             Bots do not ask first unless their approvals are Manual.",
            "브라우저 권한을 허용하면 내 연결된 기기와 봇이 이 컴퓨터에서 브라우저를 쓸 수 있어요. \
             봇은 승인 설정이 “수동”일 때만 먼저 물어봐요.",
        )
        .into()
    }
}

fn names(scopes: u32) -> String {
    let names: Vec<&str> = SCOPES
        .iter()
        .filter(|(scope, ..)| scopes & scope != 0)
        .map(|&(_, english, in_korean)| text(english, in_korean))
        .collect();
    names.join(", ")
}

/// Match Settings' numbering across the whole roster, including unselected
/// bots. Keep the app's numbers outside the quoted, shortened names.
fn bot_labels(bots: &[Bot], ids: &[i64]) -> Vec<String> {
    let mut counts = HashMap::new();
    for bot in bots {
        *counts.entry(bot.name.as_str()).or_insert(0) += 1;
    }
    ids.iter()
        .map(|id| {
            let Some((index, bot)) = bots.iter().enumerate().find(|(_, bot)| bot.id == *id) else {
                return text("Unknown bot", "알 수 없는 봇").to_owned();
            };
            let name = bot.name.as_str();
            let label = clean(name);
            if counts[name] == 1 {
                return label;
            }
            let mut number = 0;
            for _ in bots[..=index].iter().filter(|other| other.name == name) {
                number += 1;
                while counts.contains_key(format!("{name} ({number})").as_str()) {
                    number += 1;
                }
            }
            format!("{label} ({number})")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: &str = "https://engine.example.com";

    fn question(scopes: u32, bot_ids: Option<&[i64]>, name: &'static str) -> Question {
        let bots: Vec<_> = bot_ids
            .unwrap_or_default()
            .iter()
            .map(|&id| Bot {
                id,
                name: name.to_owned(),
            })
            .collect();
        let access = Access {
            origin: ORIGIN,
            scopes,
            bot_ids,
            bots: &bots,
        };
        allow(&access, false)
    }

    #[test]
    fn the_question_names_everything_that_is_allowed() {
        let all = question(31, None, "");
        assert_eq!(all.details[0], Detail::server(ORIGIN));
        assert_eq!(all.details[1].label, "Permissions");
        assert_eq!(all.details[1].value, "Shell, Files, Screen, Browser, MCP");
        assert_eq!(all.details[2].label, "Bots");
        assert_eq!(all.details[2].value, "All bots, including new ones");
        assert!(
            all.paragraphs[0].contains("Shell, Screen, MCP can reach everything your account can")
        );

        let files = question(2, Some(&[3]), "Ada");
        assert_eq!(files.details[1].value, "Files");
        assert_eq!(files.details[2].value, "“Ada”");
        assert!(files.paragraphs[0].contains("change files in your home folder"));
        assert!(!files.paragraphs[0].contains("act as you"));
    }

    #[test]
    fn in_korean_the_question_names_everything_that_is_allowed_too() {
        crate::language::in_korean(|| {
            let ids: Vec<i64> = (1..=10).collect();
            let all = question(31, Some(&ids), "Ada");
            assert_eq!(all.details[0].value, ORIGIN);
            assert_eq!(all.details[1].value, "셸, 파일, 화면, 브라우저, MCP");
            assert!(all.details[2].value.ends_with("“Ada” (8), 그 외 2개"));
            for part in ["셸, 화면, MCP 권한", "내 연결된 기기와 봇", "“수동”"] {
                assert!(all.paragraphs[0].contains(part), "{part}");
            }
            let files = question(FILES, None, "");
            assert!(files.details[2].value.contains("새로 만드는 봇"));
            assert!(files.paragraphs[0].contains("홈 폴더의 파일을 읽고 바꿀"));
            assert!(!files.paragraphs[0].contains("똑같은 자격"));
        });
    }

    #[test]
    fn starting_again_names_what_is_allowed_here_even_if_nothing_is_granted() {
        let access = Access {
            origin: ORIGIN,
            scopes: 3,
            bot_ids: Some(&[]),
            bots: &[],
        };
        let question = start(&access);
        assert_eq!(question.details[1].label, "Allowed on this computer");
        assert_eq!(question.details[1].value, "Shell, Files");
        assert_eq!(question.details[2].value, "None right now");
        assert!(question.paragraphs[1].contains("Not all of this may be available now."));
    }

    #[test]
    fn every_question_about_starting_says_that_the_node_starts_with_the_app() {
        let access = Access {
            origin: ORIGIN,
            scopes: 2,
            bot_ids: None,
            bots: &[],
        };
        for question in [allow(&access, false), allow(&access, true), start(&access)] {
            assert_eq!(
                question.paragraphs.last().expect("warning"),
                starts_with_app()
            );
        }
    }

    #[test]
    fn changing_bots_shows_both_limits_but_warns_about_the_local_one() {
        let bots = [Bot {
            id: 8192,
            name: "Ada\n\u{202e}”".to_owned(),
        }];
        let mut access = Access {
            origin: ORIGIN,
            scopes: SHELL | FILES,
            bot_ids: Some(&[8192]),
            bots: &bots,
        };
        let review = apply(&access, FILES, Apply::Bots, true);
        assert_eq!(review.details[0], Detail::server(ORIGIN));
        assert_eq!(review.details[1].value, "Shell, Files");
        assert_eq!(review.details[2].value, "Files");
        assert_eq!(review.details[3].value, "“Ada”");
        let text = review.paragraphs.join(" ");
        assert!(text.contains("keeps running"));
        assert!(text.contains("Shell can reach everything"));
        assert!(!text.contains("restart"));
        assert!(!text.contains("reconnect"));

        access.scopes = FILES;
        let review = apply(&access, SHELL | FILES, Apply::Bots, false);
        assert_eq!(review.details[1].value, "Files");
        assert_eq!(review.details[2].value, "Shell, Files");
        let text = review.paragraphs.join(" ");
        assert!(text.contains("without starting"));
        assert!(text.contains("home folder"));
        assert!(!text.contains("act as you"));
    }

    #[test]
    fn changing_access_warns_only_about_the_interruption_it_needs() {
        let access = Access {
            origin: ORIGIN,
            scopes: FILES,
            bot_ids: None,
            bots: &[],
        };
        for action in [Apply::Save, Apply::Reconnect, Apply::Restart] {
            let review = apply(&access, FILES, action, action != Apply::Save);
            assert_eq!(review.accept, Some("Apply changes"));
            let text = review.paragraphs.join(" ");
            assert!(!text.contains(starts_with_app()));
            assert_eq!(text.contains("without starting"), action == Apply::Save);
            assert_eq!(text.contains("reconnect"), action == Apply::Reconnect);
            assert_eq!(text.contains("restart"), action == Apply::Restart);
            assert_eq!(
                text.contains("ends its current work"),
                action == Apply::Restart
            );
        }
    }

    #[test]
    fn bots_that_are_not_named_are_counted() {
        let ids: Vec<i64> = (1..=10).collect();
        let question = question(2, Some(&ids), "Ada");
        let bots = &question.details[2].value;
        assert_eq!(bots.matches("“Ada”").count(), NAMED_BOTS);
        assert!(bots.ends_with("“Ada” (8), and 2 more"));
    }

    #[test]
    fn review_uses_roster_numbers_even_for_a_subset_and_never_falls_back_to_ids() {
        let bots = [(8192, "Ada"), (47, "Ada (1)"), (328, "Ada")].map(|(id, name)| Bot {
            id,
            name: name.to_owned(),
        });
        let access = Access {
            origin: ORIGIN,
            scopes: 2,
            bot_ids: Some(&[328, 9421]),
            bots: &bots,
        };
        assert_eq!(start(&access).details[2].value, "“Ada” (3), Unknown bot");
    }

    #[test]
    fn duplicate_names_are_numbered_in_roster_not_grant_order() {
        let bots = [815, 503].map(|id| Bot {
            id,
            name: "Ada".to_owned(),
        });
        assert_eq!(bot_labels(&bots, &[503, 815]), ["“Ada” (2)", "“Ada” (1)"]);
    }
}
