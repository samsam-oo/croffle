//! Windows tray shortcuts. Capture the session on the click, not later when
//! a task happens to run. No engine page supplies or approves the review.

use tauri::{AppHandle, Manager as _};
use tokio::sync::watch;

use super::{CANCELLED, Desktop, menu, refresh_menu, session, show, show_node, start_question};
use crate::language::text;
use crate::shell::Session;

pub(super) fn start(app: &AppHandle) {
    let desktop = app.state::<Desktop>();
    let Some(session) = session(app) else {
        show(app);
        return;
    };
    if !matches!(desktop.state(), "stopped" | "error") {
        show_node(app);
        return;
    }
    if desktop.tray_start.receiver_count() != 0 {
        return;
    }
    let epoch = desktop.consent.epoch();
    let mut cancelled = desktop.tray_start.subscribe();
    show(app);
    refresh_menu(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let desktop = app.state::<Desktop>();
        let result = review(&app, &desktop, &session, epoch, &mut cancelled).await;
        if !matches!(result, Ok(()) | Err(CANCELLED | "stopped"))
            && current(&desktop, &session, epoch, &cancelled)
        {
            // Missing setup, a changed grant or folder, or an unavailable
            // server: only Settings can explain or change the configuration.
            show_node(&app);
        }
        drop(cancelled);
        refresh_menu(&app);
    });
}

fn current(
    desktop: &Desktop,
    session: &Session,
    epoch: u64,
    cancelled: &watch::Receiver<()>,
) -> bool {
    matches!(cancelled.has_changed(), Ok(false))
        && desktop.consent.epoch() == epoch
        && session.is_open()
        && desktop.visible().is_ok()
}

async fn review(
    app: &AppHandle,
    desktop: &Desktop,
    session: &Session,
    epoch: u64,
    cancelled: &mut watch::Receiver<()>,
) -> Result<(), &'static str> {
    let shown = tokio::select! {
        biased;
        _ = cancelled.changed() => return Err(CANCELLED),
        result = desktop.manager.snapshot(session) => result?,
    };
    if !shown.can_start() {
        return Err(crate::FORBIDDEN);
    }
    desktop
        .present(app, start_question(&shown), || {
            current(desktop, session, epoch, cancelled)
                .then_some(())
                .ok_or(CANCELLED)
        })
        .await?;
    desktop
        .run(epoch, desktop.manager.start_from_tray(session, &shown))
        .await
}

pub(super) fn stop(app: &AppHandle) {
    let desktop = app.state::<Desktop>();
    let Some(session) = session(app) else {
        return;
    };
    // Ignore an old menu item after a server change or a completed stop.
    if !menu::running(desktop.state()) && desktop.tray_start.receiver_count() == 0 {
        return;
    }
    desktop.cancel_question();
    let save = desktop.manager.stop_by_user(&session);
    tauri::async_runtime::spawn(async move {
        if save.await.is_err() {
            rfd::AsyncMessageDialog::new()
                .set_title(text(
                    "Croffle couldn’t save Stop node",
                    "노드 중지를 저장하지 못했어요",
                ))
                .set_description(text(
                    "The node stopped, but it may start again when Croffle opens, \
                     including at Windows login. Check Windows Credential Manager.",
                    "노드는 중지됐지만, Windows에 로그인할 때를 포함해 Croffle이 열리면 다시 \
                     시작될 수 있어요. Windows 자격 증명 관리자를 확인해 주세요.",
                ))
                .set_level(rfd::MessageLevel::Warning)
                .show()
                .await;
        }
    });
}
