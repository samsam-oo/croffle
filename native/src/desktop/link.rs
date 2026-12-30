//! What the app itself asks before a link opens another app.

use tauri::{AppHandle, Manager as _};
use url::Url;

use super::Desktop;
use super::question::{Detail, Question};
use crate::EngineCaller;
use crate::language::text;

/// The rest of a longer address is left out of the question.
const SHOWN: usize = 200;

/// Whether the user agrees to open `link` in the app registered for it. One
/// question at a time: another link is not opened meanwhile.
pub(crate) async fn confirm(app: &AppHandle, caller: &EngineCaller, link: &Url) -> bool {
    ask(app, caller, question(link)).await
}

/// Says that nothing opened a link. Linux has no such notice.
pub(crate) async fn report_failure(app: &AppHandle, caller: &EngineCaller) {
    let notice = Question {
        title: text("Couldn’t open the link", "링크를 열지 못했어요"),
        accept: None,
        details: Vec::new(),
        paragraphs: vec![
            text(
                "No app on this computer opened it.",
                "이 컴퓨터에 이 링크를 여는 앱이 없어요.",
            )
            .into(),
        ],
    };
    ask(app, caller, notice).await;
}

async fn ask(app: &AppHandle, caller: &EngineCaller, question: Question) -> bool {
    let desktop = app.state::<Desktop>();
    let epoch = desktop.consent.epoch();
    desktop.ask(app, caller, epoch, question).await.is_ok()
}

/// A checked link is ASCII without spaces, so nothing in it hides or passes
/// for the app's own text.
fn question(link: &Url) -> Question {
    let address = link.as_str();
    let value = match address.get(..SHOWN) {
        Some(start) if start.len() < address.len() => format!("{start}…"),
        _ => address.to_owned(),
    };
    Question {
        title: text("Open another app?", "다른 앱을 열까요?"),
        accept: Some(text("Open", "열기")),
        details: vec![
            Detail {
                label: text("Link type", "링크 종류"),
                value: link.scheme().to_owned(),
            },
            Detail {
                label: text("Address", "주소"),
                value,
            },
        ],
        paragraphs: vec![
            text(
                "This link opens in another app and can tell it what to do. Cancel if you \
                 don’t trust where it came from.",
                "이 링크는 다른 앱에서 열리고, 그 앱에 할 일을 지시할 수 있어요. 어디서 온 \
                 링크인지 믿을 수 없으면 취소해 주세요.",
            )
            .into(),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_question_names_the_scheme_and_where_the_link_leads() {
        let link = Url::parse("slack://channel?team=T1").expect("link");
        let short = question(&link);
        assert_eq!(short.details[0].value, "slack");
        assert_eq!(short.details[1].value, "slack://channel?team=T1");

        let link = Url::parse(&format!("foo:{}", "a".repeat(SHOWN))).expect("link");
        let long = question(&link);
        assert_eq!(
            long.details[1].value,
            format!("foo:{}…", "a".repeat(SHOWN - 4))
        );
    }
}
