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
use crate::language::text;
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
        title: text(
            "Let Croffle show this screen?",
            "Croffle이 이 화면을 보여 주도록 허용할까요?",
        ),
        accept: Some(text("Continue", "계속")),
        details: vec![Detail::server(origin)],
        paragraphs: vec![
            text(
                "System Settings opens. Turn on Croffle under Screen & System Audio Recording.",
                "시스템 설정이 열려요. “화면 및 시스템 오디오 기록”에서 Croffle을 켜 주세요.",
            )
            .into(),
            text(
                "While the node runs, whoever may use Screen can then watch this screen live, and \
                 commands that bots run through Shell can capture it.",
                "그러면 노드가 실행되는 동안 화면 권한이 있는 누구나 이 화면을 실시간으로 볼 수 \
                 있고, 봇이 셸로 실행하는 명령이 화면을 캡처할 수 있어요.",
            )
            .into(),
            text(
                "Bots that may use Screen can see it too. Their Computer Use also needs \
                 Accessibility.",
                "화면 권한이 있는 봇도 화면을 볼 수 있어요. 봇의 컴퓨터 사용에는 손쉬운 사용 권한도 \
                 필요해요.",
            )
            .into(),
        ],
    }
}

fn accessibility_question(origin: &str) -> Question {
    Question {
        title: text(
            "Let Croffle control this computer?",
            "Croffle이 이 컴퓨터를 조작하도록 허용할까요?",
        ),
        accept: Some(text("Continue", "계속")),
        details: vec![Detail::server(origin)],
        paragraphs: vec![
            text(
                "System Settings opens. Turn on Croffle under Accessibility.",
                "시스템 설정이 열려요. “손쉬운 사용”에서 Croffle을 켜 주세요.",
            )
            .into(),
            text(
                "While the node runs, whoever may use Screen can then take over the pointer and \
                 keyboard, and commands that bots run through Shell can control other apps.",
                "그러면 노드가 실행되는 동안 화면 권한이 있는 누구나 포인터와 키보드를 넘겨받아 \
                 조작할 수 있고, 봇이 셸로 실행하는 명령이 다른 앱을 조작할 수 있어요.",
            )
            .into(),
            text(
                "Bots that may use Screen can control this computer too. Their Computer Use also \
                 needs Screen Recording.",
                "화면 권한이 있는 봇도 이 컴퓨터를 조작할 수 있어요. 봇의 컴퓨터 사용에는 화면 \
                 기록 권한도 필요해요.",
            )
            .into(),
        ],
    }
}

fn driver_question(origin: &str) -> Question {
    Question {
        title: text(
            "Open Cua Driver to allow Computer Use?",
            "Cua Driver를 열어 컴퓨터 사용을 허용할까요?",
        ),
        accept: Some(text("Open Cua Driver", "Cua Driver 열기")),
        details: vec![Detail::server(origin)],
        paragraphs: vec![
            text(
                "Cua Driver, a separate app by Cua AI, opens and asks for Accessibility and Screen \
                 Recording. Turn on CuaDriver for both in System Settings. It then takes one test \
                 screenshot, which Croffle does not get, and stays open in the background.",
                "Cua AI가 만든 별도의 앱인 Cua Driver가 열리고 손쉬운 사용과 화면 기록 권한을 \
                 요청해요. 시스템 설정의 두 항목에서 모두 CuaDriver를 켜 주세요. 그러면 시험 \
                 삼아 스크린샷을 한 장 찍고 백그라운드에 계속 열려 있어요. 이 스크린샷은 \
                 Croffle에 전달되지 않아요.",
            )
            .into(),
            text(
                "Bots that may use Screen can then see and control this computer through it.",
                "그러면 화면 권한이 있는 봇이 이 앱으로 이 컴퓨터를 보고 조작할 수 있어요.",
            )
            .into(),
        ],
    }
}
