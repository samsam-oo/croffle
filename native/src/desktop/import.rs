//! Local bot reads are independent of any managed node or its access settings.

use std::path::Path;

use tauri::{AppHandle, Manager, State};

use super::question::{Detail, Question};
use super::{Desktop, bot_files};
use crate::language::text;
use crate::{EngineCaller, FORBIDDEN, INVALID, MAIN, UNAVAILABLE};

pub(crate) const PERMISSIONS: [&str; 3] = [
    "allow-discover-local-bots",
    "allow-discover-local-openmausbots",
    "allow-load-local-bot",
];

pub(crate) const MARKER: &str = "document.documentElement.dataset.croffleBotImport = 'true';";

fn visible(app: &AppHandle) -> Result<(), &'static str> {
    app.get_webview_window(MAIN)
        .is_some_and(|window| window.is_visible().unwrap_or(false))
        .then_some(())
        .ok_or(FORBIDDEN)
}

impl Desktop {
    /// A change of key or server invalidates even a read already in flight.
    async fn read_bot<T: Send + 'static>(
        &self,
        app: AppHandle,
        caller: &EngineCaller,
        epoch: u64,
        read: impl FnOnce(&Path) -> Result<T, &'static str> + Send + 'static,
    ) -> Result<T, &'static str> {
        let _held = self.consent.hold(epoch).await.ok_or(FORBIDDEN)?;
        visible(&app)?;
        self.check_request(caller, epoch)?;
        let home = app.path().home_dir().map_err(|_| UNAVAILABLE)?;
        let result = tauri::async_runtime::spawn_blocking(move || read(&home))
            .await
            .map_err(|_| UNAVAILABLE)?;
        visible(&app)?;
        self.check_request(caller, epoch)?;
        result
    }
}

/// Only installation IDs, never home paths, filenames or file contents.
#[derive(serde::Serialize)]
#[serde(transparent)]
pub(crate) struct DetectedBots(Vec<bot_files::Bot>);

#[tauri::command]
pub(crate) async fn discover_local_bots(
    caller: EngineCaller,
    app: AppHandle,
    desktop: State<'_, Desktop>,
) -> Result<DetectedBots, &'static str> {
    let epoch = desktop.consent.epoch();
    desktop
        .read_bot(app, &caller, epoch, bot_files::discover)
        .await
        .map(DetectedBots)
}

/// Only import folders and display names, as with [`DetectedBots`].
#[derive(serde::Serialize)]
#[serde(transparent)]
pub(crate) struct DetectedOpenMausBots(Vec<bot_files::OpenMausBot>);

#[tauri::command]
pub(crate) async fn discover_local_openmausbots(
    caller: EngineCaller,
    app: AppHandle,
    desktop: State<'_, Desktop>,
) -> Result<DetectedOpenMausBots, &'static str> {
    let epoch = desktop.consent.epoch();
    desktop
        .read_bot(app, &caller, epoch, bot_files::discover_openmausbots)
        .await
        .map(DetectedOpenMausBots)
}

#[tauri::command]
pub(crate) async fn load_local_bot(
    caller: EngineCaller,
    request: tauri::ipc::Request<'_>,
    app: AppHandle,
    desktop: State<'_, Desktop>,
    bot: String,
    history: bool,
) -> Result<tauri::ipc::Response, &'static str> {
    // Tauri retries failed protocol requests over postMessage, which would
    // ask twice and expand the binary reply to a JSON array. This header
    // distinguishes the standard transports, not the caller's authority.
    if !request.headers().contains_key("tauri-callback") {
        return Err(UNAVAILABLE);
    }
    let bot = bot_files::Selected::parse(&bot).ok_or(INVALID)?;
    let history = history && bot.has_history();
    let epoch = desktop.consent.epoch();
    let (bot, label) = desktop
        .read_bot(app.clone(), &caller, epoch, move |home| {
            let label = bot.label(home)?;
            Ok((bot, label))
        })
        .await?;
    let review = question(caller.0.engine().origin.as_str(), label, history);
    desktop.ask(&app, &caller, epoch, review).await?;
    desktop
        .read_bot(app, &caller, epoch, move |home| bot.load(home, history))
        .await
        .map(tauri::ipc::Response::new)
}

fn question(origin: &str, bot: String, history: bool) -> Question {
    let scope = if history {
        text(
            "Include chat history, which can expose private messages, tool results and \
             the entire Hermes chat database when present.",
            "채팅 기록도 포함돼요. 비공개 메시지와 도구 결과, 그리고 Hermes 채팅 데이터베이스가 \
             있으면 그 전체가 드러날 수 있어요.",
        )
    } else {
        text(
            "Chat history files are not included.",
            "채팅 기록 파일은 포함되지 않아요.",
        )
    };
    Question {
        title: text(
            "Load this bot from your computer?",
            "내 컴퓨터에서 이 봇을 불러올까요?",
        ),
        accept: Some(text("Load bot", "봇 불러오기")),
        details: vec![
            Detail::server(origin),
            Detail {
                label: text("Bot", "봇"),
                value: bot,
            },
        ],
        paragraphs: vec![
            text(
                "This server’s page will get the bot’s files, including instructions, memories \
                 and skills. They may contain secrets. The page can send them to the server \
                 before you review them.",
                "이 서버의 페이지가 지침, 기억, 스킬을 포함한 봇의 파일을 받아요. 파일에 비밀 \
                 정보가 들어 있을 수 있어요. 내용을 검토하기 전에 페이지가 파일을 서버로 보낼 \
                 수도 있어요.",
            )
            .into(),
            scope.into(),
            text("This allows one load only.", "한 번만 불러오도록 허용해요.").into(),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_import_discloses_the_destination_and_history_scope() {
        const ORIGIN: &str = "https://engine.example.com";
        let basic = question(ORIGIN, "Hermes".to_owned(), false);
        let chats = question(ORIGIN, "Hermes".to_owned(), true);
        for review in [&basic, &chats] {
            assert_eq!(review.details[0], Detail::server(ORIGIN));
            assert_eq!(review.details[1].value, "Hermes");
            assert!(review.paragraphs.iter().any(|p| p.contains("secrets")));
        }
        assert!(basic.paragraphs.iter().any(|p| p.contains("not included")));
        assert!(chats.paragraphs.iter().any(|p| p.contains("database")));
        #[cfg(target_os = "linux")]
        {
            let text = chats.description();
            assert!(text.contains(ORIGIN));
            assert!(text.contains("Bot: Hermes"));
            assert!(text.contains("secrets"));
            assert!(text.contains("database"));
            assert!(!basic.description().contains("database"));
        }
    }
}
