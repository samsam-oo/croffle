//! Desktop confirmations live in a separate webview, never in the engine's
//! page. Its label is also the single-use request id. It is not a secret:
//! both commands check the requesting webview, window, page and local grant.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::ipc::{CapabilityBuilder, CommandArg, CommandItem, InvokeError};
use tauri::utils::acl::ExecutionContext;
use tauri::webview::{NewWindowResponse, PermissionResponse};
use tauri::{AppHandle, Manager, Runtime, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tokio::sync::oneshot;
use tokio::time::timeout;

use super::confirm::Question;
use super::{CANCELLED, Desktop, lock};
use crate::{Caller, EngineCaller, FORBIDDEN, MAIN, granted_through};

const PAGE: &str = if cfg!(windows) {
    "http://tauri.localhost/node.html"
} else {
    "tauri://localhost/node.html"
};

/// WebKit need not report a failed load; the local script has to check in.
const LOAD_TIME: Duration = Duration::from_secs(12);
/// Also release a question if the page stops responding after loading.
const ANSWER_TIME: Duration = Duration::from_secs(10 * 60);

pub(crate) fn capability() -> CapabilityBuilder {
    CapabilityBuilder::new("node-prompt")
        .local(true)
        .webview("node-prompt-*")
        .permission("allow-node-prompt")
        .permission("allow-node-answer")
}

pub(crate) struct PromptCaller(String);

impl<'de, R: Runtime> CommandArg<'de, R> for PromptCaller {
    fn from_command(item: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        let webview = item.message.webview_ref();
        let window = webview.window();
        // Query the platform before locking: the UI thread can be closing a window.
        let page = webview.url().ok();
        let caller = Caller {
            webview: webview.label(),
            window: window.label(),
            page: page.as_ref(),
        };
        let granted = item.acl.as_deref().unwrap_or_default();
        let desktop = webview.state::<Desktop>();
        let pending = lock(&desktop.prompt);
        if pending.as_ref().is_some_and(|current| {
            allowed(
                &current.id,
                caller,
                granted.iter().map(|grant| &grant.context),
            )
        }) {
            Ok(Self(webview.label().to_owned()))
        } else {
            Err(InvokeError::from(FORBIDDEN))
        }
    }
}

fn allowed<'a>(
    id: &str,
    caller: Caller<'_>,
    granted: impl IntoIterator<Item = &'a ExecutionContext>,
) -> bool {
    caller.webview == id
        && caller.window == id
        && caller.page.is_some_and(|page| page.as_str() == PAGE)
        && granted_through(&ExecutionContext::Local, granted)
}

#[derive(Serialize)]
pub(crate) struct Prompt {
    id: String,
    #[serde(flatten)]
    question: Question,
}

/// Dropping this cancels both a window still loading and one waiting for a
/// click. The slot stays occupied until the answer has been collected.
pub(super) struct Pending {
    id: String,
    notice: bool,
    payload: Option<(Question, oneshot::Sender<()>)>,
    answer: Option<oneshot::Sender<bool>>,
}

impl Pending {
    fn read(&mut self, caller: PromptCaller) -> Result<Prompt, &'static str> {
        if self.id != caller.0 {
            return Err(FORBIDDEN);
        }
        let (question, ready) = self.payload.take().ok_or(FORBIDDEN)?;
        ready.send(()).map_err(|_| CANCELLED)?;
        Ok(Prompt {
            id: caller.0,
            question,
        })
    }

    fn answer(
        &mut self,
        caller: PromptCaller,
        id: &str,
        accepted: bool,
    ) -> Result<(), &'static str> {
        if self.id != caller.0 || self.id != id || self.payload.is_some() {
            return Err(FORBIDDEN);
        }
        self.answer
            .take()
            .ok_or(FORBIDDEN)?
            .send(accepted && !self.notice)
            .map_err(|_| CANCELLED)
    }
}

#[tauri::command]
pub(crate) async fn node_prompt(
    caller: PromptCaller,
    desktop: State<'_, Desktop>,
) -> Result<Prompt, &'static str> {
    lock(&desktop.prompt)
        .as_mut()
        .ok_or(FORBIDDEN)?
        .read(caller)
}

#[tauri::command]
pub(crate) async fn node_answer(
    caller: PromptCaller,
    desktop: State<'_, Desktop>,
    id: String,
    accepted: bool,
) -> Result<(), &'static str> {
    lock(&desktop.prompt)
        .as_mut()
        .ok_or(FORBIDDEN)?
        .answer(caller, &id, accepted)
}

/// A late event from an old window cannot dismiss its successor.
pub(crate) fn dismiss(app: &AppHandle, label: &str) {
    let desktop = app.state::<Desktop>();
    if label == MAIN {
        desktop.cancel_question();
    } else {
        lock(&desktop.prompt).take_if(|current| current.id == label);
    }
}

impl Desktop {
    pub(super) fn cancel_question(&self) {
        let mut prompt = lock(&self.prompt);
        #[cfg(any(windows, test))]
        self.tray_start.send_replace(());
        prompt.take_if(|current| !current.notice);
    }

    pub(super) fn dismiss_notice(&self) {
        lock(&self.prompt).take_if(|current| current.notice);
    }

    pub(super) async fn ask(
        &self,
        app: &AppHandle,
        caller: &EngineCaller,
        epoch: u64,
        question: Question,
    ) -> Result<(), &'static str> {
        let valid = || {
            self.visible()?;
            if self.consent.epoch() != epoch {
                return Err(FORBIDDEN);
            }
            caller.answer(Ok(()))
        };
        self.present(app, question, valid).await
    }

    pub(super) async fn notice(&self, app: &AppHandle, question: Question) {
        let hidden = || {
            self.hidden
                .load(Ordering::Relaxed)
                .then_some(())
                .ok_or(CANCELLED)
        };
        let _ = self.present(app, question, hidden).await;
    }

    pub(super) async fn present(
        &self,
        app: &AppHandle,
        question: Question,
        valid: impl Fn() -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let notice = question.accept.is_none();
        let title = if question.details.is_empty() {
            "croffle"
        } else {
            "croffle — Node"
        };
        let (id, loaded, reply) = {
            let mut pending = lock(&self.prompt);
            // Check inside the lock, so invalidation either precedes this
            // check or sees the newly registered request and cancels it.
            valid()?;
            if pending.is_some() {
                return Err(CANCELLED);
            }
            let id = format!("node-prompt-{}", NEXT.fetch_add(1, Ordering::Relaxed));
            let (ready, loaded) = oneshot::channel();
            let (answer, reply) = oneshot::channel();
            *pending = Some(Pending {
                id: id.clone(),
                notice,
                payload: Some((question, ready)),
                answer: Some(answer),
            });
            (id, loaded, reply)
        };
        let result = interact(app, &id, title, notice, loaded, reply).await;
        dismiss(app, &id);
        result?;
        valid()
    }
}

/// Destroy on all paths, including a build that finishes after the deadline.
struct Dialog(WebviewWindow);

impl Drop for Dialog {
    fn drop(&mut self) {
        let _ = self.0.destroy();
    }
}

async fn interact(
    app: &AppHandle,
    id: &str,
    title: &'static str,
    notice: bool,
    loaded: oneshot::Receiver<()>,
    mut reply: oneshot::Receiver<bool>,
) -> Result<(), &'static str> {
    let app = app.clone();
    let label = id.to_owned();
    let load = async {
        // WebView2 can deadlock when built inside a command or event handler
        // on the UI thread. This applies to the first tray notice too.
        let window =
            tauri::async_runtime::spawn_blocking(move || build(&app, label, title, notice))
                .await
                .map_err(|_| CANCELLED)?
                .map_err(|_| CANCELLED)?;
        loaded.await.map_err(|_| CANCELLED)?;
        Ok::<_, &'static str>(window)
    };
    let window = timeout(LOAD_TIME, load).await.map_err(|_| CANCELLED)??;
    // A cancellation or an answer before the window could be shown is a no.
    if !matches!(reply.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
        return Err(CANCELLED);
    }
    window.0.show().map_err(|_| CANCELLED)?;
    window.0.set_focus().map_err(|_| CANCELLED)?;
    match timeout(ANSWER_TIME, reply).await {
        Ok(Ok(true)) => Ok(()),
        _ => Err(CANCELLED),
    }
}

fn build(app: &AppHandle, label: String, title: &str, notice: bool) -> tauri::Result<Dialog> {
    let (width, height) = if notice {
        (420.0, 250.0)
    } else {
        (480.0, 500.0)
    };
    let first = AtomicBool::new(true);
    WebviewWindowBuilder::new(app, label, WebviewUrl::App("node.html".into()))
        .title(title)
        .inner_size(width, height)
        .min_inner_size(340.0, 240.0)
        .resizable(true)
        .center()
        .visible(false)
        .incognito(true)
        .devtools(false)
        .disable_drag_drop_handler()
        .on_navigation(move |url| url.as_str() == PAGE && first.swap(false, Ordering::Relaxed))
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_download(|_, _| false)
        .on_permission_request(|_, _| PermissionResponse::Deny)
        .build()
        .map(Dialog)
}

#[cfg(test)]
mod tests {
    use tokio::sync::oneshot::error::TryRecvError;
    use url::Url;

    use super::*;
    use crate::desktop::confirm;

    const ID: &str = "node-prompt-42";
    const OLD: &str = "node-prompt-41";

    #[test]
    fn only_the_current_local_window_can_read_or_answer() {
        let page = Url::parse(PAGE).expect("page");
        let local = ExecutionContext::Local;
        let remote = ExecutionContext::Remote {
            url: "https://engine.example.com".parse().expect("origin"),
        };
        let caller = || Caller {
            webview: ID,
            window: ID,
            page: Some(&page),
        };
        assert!(allowed(ID, caller(), [&local]));
        assert!(!allowed(ID, caller(), []));
        assert!(!allowed(ID, caller(), [&remote]));
        assert!(!allowed(ID, caller(), [&local, &remote]));
        for (webview, window) in [(MAIN, MAIN), (MAIN, ID), (ID, MAIN), (OLD, OLD)] {
            let other = Caller {
                webview,
                window,
                ..caller()
            };
            assert!(!allowed(ID, other, [&local]));
        }
        for url in [
            "https://engine.example.com/node.html",
            "tauri://localhost/index.html",
            "http://tauri.localhost/",
            "about:blank",
            &format!("{PAGE}?x"),
            &format!("{PAGE}#x"),
        ] {
            let other = Caller {
                page: Some(&Url::parse(url).expect("url")),
                ..caller()
            };
            assert!(!allowed(ID, other, [&local]), "{url}");
        }
    }

    #[test]
    fn an_answer_requires_a_read_and_belongs_to_one_window_once() {
        let (ready, mut loaded) = oneshot::channel();
        let (answer, mut reply) = oneshot::channel();
        let question = confirm::remove("https://engine.example.com");
        let mut pending = Pending {
            id: ID.into(),
            notice: false,
            payload: Some((question, ready)),
            answer: Some(answer),
        };
        let caller = || PromptCaller(ID.into());
        let old = || PromptCaller(OLD.into());
        assert_eq!(pending.answer(caller(), ID, true), Err(FORBIDDEN));
        assert!(pending.read(old()).is_err());
        let prompt = pending.read(caller()).expect("question");
        assert_eq!(loaded.try_recv(), Ok(()));
        assert!(pending.read(caller()).is_err());
        assert_eq!(pending.answer(old(), ID, true), Err(FORBIDDEN));
        assert_eq!(pending.answer(caller(), OLD, true), Err(FORBIDDEN));
        assert_eq!(reply.try_recv(), Err(TryRecvError::Empty));
        assert_eq!(pending.answer(caller(), &prompt.id, true), Ok(()));
        assert_eq!(pending.answer(caller(), &prompt.id, true), Err(FORBIDDEN));
        assert_eq!(reply.try_recv(), Ok(true));
    }

    #[test]
    fn dismissal_and_notices_never_give_consent() {
        for notice in [false, true] {
            let (answer, mut reply) = oneshot::channel();
            let mut pending = Pending {
                id: ID.into(),
                notice,
                payload: None,
                answer: Some(answer),
            };
            if notice {
                let caller = PromptCaller(ID.into());
                assert_eq!(pending.answer(caller, ID, true), Ok(()));
                assert_eq!(reply.try_recv(), Ok(false));
            } else {
                drop(pending);
                assert_eq!(reply.try_recv(), Err(TryRecvError::Closed));
            }
        }
    }
}
