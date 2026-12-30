//! The standalone Linux shell has a fixed engine, no tray or managed node.
//! Ask locally in a modal GTK dialog owned by the main window.

mod bot_files;
mod consent;
pub(crate) mod import;
pub(crate) mod link;
mod question;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gtk::prelude::*;
use gtk::{ButtonsType, DialogFlags, MessageDialog, MessageType, ResponseType};
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};
use tokio::sync::{Mutex, oneshot};

use crate::{EngineCaller, FORBIDDEN, MAIN, UNAVAILABLE, language};
use question::Question;

const CANCELLED: &str = "cancelled";

pub(crate) struct Desktop {
    consent: consent::Consent,
    prompt: Mutex<()>,
    closed: AtomicBool,
}

impl Desktop {
    pub(crate) fn new() -> Self {
        Self {
            consent: consent::Consent::new(),
            prompt: Mutex::default(),
            closed: AtomicBool::new(false),
        }
    }

    fn visible(&self) -> Result<(), &'static str> {
        if self.closed.load(Ordering::Relaxed) {
            Err(FORBIDDEN)
        } else {
            Ok(())
        }
    }

    async fn ask(
        &self,
        app: &AppHandle,
        caller: &EngineCaller,
        epoch: u64,
        question: Question,
    ) -> Result<(), &'static str> {
        let _pending = self.prompt.try_lock().map_err(|_| CANCELLED)?;
        let window = app.get_webview_window(MAIN).ok_or(UNAVAILABLE)?;
        let accept = question.accept.ok_or(FORBIDDEN)?;
        let text = question.description();
        let (mut answer, reply) = oneshot::channel();
        self.check_request(caller, epoch)?;
        app.run_on_main_thread(move || {
            let Ok(parent) = window.gtk_window() else {
                return;
            };
            gtk::glib::MainContext::default().spawn_local(async move {
                if answer.is_closed() || !parent.is_visible() {
                    return;
                }
                let dialog = MessageDialog::new(
                    Some(&parent),
                    DialogFlags::MODAL | DialogFlags::DESTROY_WITH_PARENT,
                    MessageType::Question,
                    ButtonsType::None,
                    question.title,
                );
                dialog.set_secondary_text(Some(&text));
                let cancel =
                    dialog.add_button(language::text("Cancel", "취소"), ResponseType::Cancel);
                dialog.add_button(accept, ResponseType::Accept);
                dialog.set_default_response(ResponseType::Cancel);
                cancel.grab_focus();
                // Revocation drops the receiver, dismissing even an unanswered prompt.
                let accepted = tokio::select! {
                    response = dialog.run_future() => response == ResponseType::Accept,
                    () = answer.closed() => false,
                };
                dialog.close();
                let _ = answer.send(accepted);
            });
        })
        .map_err(|_| UNAVAILABLE)?;
        let accepted = tokio::select! {
            () = self.consent.revoked(epoch) => return Err(FORBIDDEN),
            result = tokio::time::timeout(Duration::from_secs(600), reply) => {
                result.map_err(|_| UNAVAILABLE)?.map_err(|_| UNAVAILABLE)?
            }
        };
        self.check_request(caller, epoch)?;
        accepted.then_some(()).ok_or(CANCELLED)
    }
}

pub(crate) fn revoke(app: &AppHandle) {
    app.state::<Desktop>().consent.revoke();
}

pub(crate) async fn change_key<T>(app: &AppHandle, change: impl Future<Output = T>) -> T {
    let desktop = app.state::<Desktop>();
    desktop.consent.change(|| revoke(app), change).await
}

pub(crate) fn on_event(app: &AppHandle, event: &RunEvent) {
    if let RunEvent::WindowEvent {
        label,
        event: WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed,
        ..
    } = event
        && label == MAIN
    {
        app.state::<Desktop>().closed.store(true, Ordering::Relaxed);
        revoke(app);
    }
}
