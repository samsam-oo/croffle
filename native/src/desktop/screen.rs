//! What macOS has to allow before this computer's screen can be used, and the
//! ways for the user to allow it.
//!
//! There is one holder, croffle. The live view needs Screen Recording, taking
//! over needs Accessibility, and bots need both: the node is the app's child
//! and runs the Cua Driver inside the app as its own child, so macOS asks for
//! and lists croffle for all of them. Only in a build without that driver do
//! bots use Cua Driver as an app of its own with its own permissions, which
//! only the node looks at.
//!
//! The page can look at any time, and nothing appears then. macOS asks, and
//! that separate app opens, only after the user agreed in a dialog of this
//! app. The page names one of a few fixed actions, never an address or a
//! program. The user alone turns a permission on, in System Settings.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use url::Url;

use super::question::{Detail, Question};
use super::{Desktop, UNSUPPORTED};
use crate::macos::Permission;
use crate::managed::{Driver, DriverStep};
use crate::{EngineCaller, FORBIDDEN, UNAVAILABLE, open_page};

/// Marks the page as shown in an app that has the command here.
pub(crate) const MARKER: &str = "document.documentElement.dataset.croffleScreenSetup = 'true';";

const RECORDING_SETTINGS: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";
const ACCESSIBILITY_SETTINGS: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
/// Cua's own page on installing Cua Driver.
const INSTALL_PAGE: &str = "https://cua.ai/docs/cua-driver/quickstart";

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Action {
    Status,
    Recording,
    Accessibility,
    Driver,
    Install,
}

#[derive(Debug, Serialize)]
pub(crate) struct ScreenSetup {
    /// Whether macOS lets this app record the screen. Can stay `false` after
    /// the user allowed it, until the app is opened again.
    recording: bool,
    /// Whether macOS lets this app control the computer.
    accessibility: bool,
    /// [`Driver::Included`] works only with both of the above.
    driver: Driver,
}

/// Does `action`, and says what is allowed after it. Only the user's own
/// steps in System Settings change that, so they may still be to come.
#[tauri::command]
pub(crate) async fn computer_screen_setup(
    caller: EngineCaller,
    app: AppHandle,
    desktop: State<'_, Desktop>,
    action: Action,
) -> Result<ScreenSetup, &'static str> {
    if !desktop.supported {
        return Err(UNSUPPORTED);
    }
    if !matches!(action, Action::Status) {
        desktop.visible()?;
    }
    let mut driver = None;
    match action {
        Action::Status => {}
        Action::Recording => {
            allow(&caller, &app, &desktop, Permission::ScreenRecording).await?;
        }
        Action::Accessibility => {
            allow(&caller, &app, &desktop, Permission::Accessibility).await?;
        }
        Action::Driver => {
            let epoch = desktop.consent.epoch();
            let mut state = desktop.manager.driver(DriverStep::Status).await;
            // The driver inside this app has nothing of its own to open.
            if matches!(state, Driver::Available | Driver::NeedsPermissions) {
                let question = driver_question(caller.0.engine().origin.as_str());
                desktop.ask(&app, &caller, epoch, question).await?;
                let _held = desktop.consent.hold(epoch).await.ok_or(FORBIDDEN)?;
                caller.answer(Ok::<_, &'static str>(()))?;
                state = desktop.manager.driver(DriverStep::Driver).await;
            }
            driver = Some(state);
        }
        Action::Install => open(&app, INSTALL_PAGE).await?,
    }
    let driver = async {
        match driver {
            Some(driver) => driver,
            None => desktop.manager.driver(DriverStep::Status).await,
        }
    };
    let (recording, accessibility, driver) = tokio::join!(
        granted(Permission::ScreenRecording, false),
        granted(Permission::Accessibility, false),
        driver
    );
    caller.answer(Ok(ScreenSetup {
        recording: recording?,
        accessibility: accessibility?,
        driver,
    }))
}

/// Has macOS ask for `permission` and opens its place in System Settings,
/// once the user agreed. macOS itself asks only the first time.
async fn allow(
    caller: &EngineCaller,
    app: &AppHandle,
    desktop: &Desktop,
    permission: Permission,
) -> Result<(), &'static str> {
    let epoch = desktop.consent.epoch();
    if granted(permission, false).await? {
        return Ok(());
    }
    let origin = caller.0.engine().origin.as_str();
    let (question, settings) = match permission {
        Permission::ScreenRecording => (recording_question(origin), RECORDING_SETTINGS),
        Permission::Accessibility => (accessibility_question(origin), ACCESSIBILITY_SETTINGS),
    };
    desktop.ask(app, caller, epoch, question).await?;
    let _held = desktop.consent.hold(epoch).await.ok_or(FORBIDDEN)?;
    caller.answer(Ok::<_, &'static str>(()))?;
    // The request can return before the grant takes effect. Check again
    // without prompting before sending the user to System Settings.
    if granted(permission, true).await? || granted(permission, false).await? {
        return Ok(());
    }
    if desktop.consent.epoch() != epoch {
        return Err(FORBIDDEN);
    }
    caller.answer(Ok::<_, &'static str>(()))?;
    open(app, settings).await
}

/// Whether macOS allows `permission`, which it asks the user for only with
/// `ask`. Does not wait for their answer.
async fn granted(permission: Permission, ask: bool) -> Result<bool, &'static str> {
    // Off the async workers: another process of the system answers.
    tauri::async_runtime::spawn_blocking(move || permission.granted(ask))
        .await
        .map_err(|_| UNAVAILABLE)
}

async fn open(app: &AppHandle, page: &str) -> Result<(), &'static str> {
    let page = Url::parse(page).map_err(|_| UNAVAILABLE)?;
    if open_page(app.clone(), page, None).await {
        Ok(())
    } else {
        Err(UNAVAILABLE)
    }
}

fn recording_question(origin: &str) -> Question {
    Question {
        title: "Let croffle show this screen?",
        accept: Some("Continue"),
        details: vec![Detail::server(origin)],
        paragraphs: vec![
            "System Settings opens. Turn on croffle under Screen & System Audio Recording.".into(),
            "While the node runs, whoever may use Screen can then watch this screen live, and \
             commands that bots run through Shell can capture it."
                .into(),
            "Bots that may use Screen can see it too. Their Computer Use also needs Accessibility."
                .into(),
        ],
    }
}

fn accessibility_question(origin: &str) -> Question {
    Question {
        title: "Let croffle control this computer?",
        accept: Some("Continue"),
        details: vec![Detail::server(origin)],
        paragraphs: vec![
            "System Settings opens. Turn on croffle under Accessibility.".into(),
            "While the node runs, whoever may use Screen can then take over the pointer and \
             keyboard, and commands that bots run through Shell can control other apps."
                .into(),
            "Bots that may use Screen can control this computer too. Their Computer Use also \
             needs Screen Recording."
                .into(),
        ],
    }
}

fn driver_question(origin: &str) -> Question {
    Question {
        title: "Open Cua Driver to allow Computer Use?",
        accept: Some("Open Cua Driver"),
        details: vec![Detail::server(origin)],
        paragraphs: vec![
            "Cua Driver, a separate app by Cua AI, opens and asks for Accessibility and Screen \
             Recording. Turn on CuaDriver for both in System Settings. It then takes one test \
             screenshot, which croffle does not get, and stays open in the background."
                .into(),
            "Bots that may use Screen can then see and control this computer through it.".into(),
        ],
    }
}
