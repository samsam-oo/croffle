//! Native notifications for finished replies, questions and approval requests.
//! On Mac an opt-in can cover just local alerts, without a push token or
//! gateway.
//!
//! The gateway hands out two tokens for the phone's push token: a send token
//! for the engine, and a revoke token that never leaves this module and the
//! credential store. It does so only after a push to the phone has carried a
//! proof back here, so nobody can register a phone they do not hold. The
//! gateway keeps no list of them: both work until they expire or are revoked,
//! also when the same phone registers again, so the old pair is revoked here.
//!
//! The logic is here, apart from the platform calls ([`Phone`] and [`Mac`]),
//! so that it runs in tests on any computer.

use std::net::{IpAddr, SocketAddr};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Mutex, Notify};

use crate::origin::EngineOrigin;

#[cfg(target_vendor = "apple")]
pub(crate) mod credentials;
#[cfg(any(target_os = "android", test))]
pub(crate) mod http;

const REGISTRATIONS: &str = "/v1/notifications/registrations";
const CONFIRM: &str = "/v1/notifications/registrations/confirm";

/// Age in seconds at which a registration is renewed: 30 days.
const RENEW_AFTER: u64 = 30 * 24 * 60 * 60;

/// Age in seconds at which a registration ends, used or not: 90 days.
const LIFETIME: u64 = 90 * 24 * 60 * 60;

/// Most revoke tokens kept for later. The oldest, dropped first, is also the
/// first to expire by itself.
const MAX_RETIRED: usize = 8;

const SEND_PREFIX: &str = "s1.";
const REVOKE_PREFIX: &str = "r1.";
/// Fewest characters after the prefix of either token.
const MIN_TOKEN: usize = 64;
/// Most characters after the prefix of a send token.
const MAX_SEND: usize = 6144;
/// Most characters after the prefix of a revoke token.
const MAX_REVOKE: usize = 256;

/// What the engine page may ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    /// Asks for system permission if needed and registers afresh.
    Enable,
    /// Turns notifications off and deletes the registration.
    Disable,
    /// Returns the send token if notifications are on, renewed if needed.
    /// Never asks the user and never turns notifications on.
    Sync,
    /// Like [`Action::Sync`] for an engine without a send token, which drops
    /// one the gateway refused: if notifications are on, always registers
    /// afresh and never returns the token from before.
    Renew,
}

/// Why an action failed. Only [`Failure::code`] reaches the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The user does not allow notifications.
    Denied,
    /// The engine uses another gateway than this app, or the app has none.
    Mismatch,
    /// The network, the gateway, the push service, or the credential
    /// store did not do its part; trying again later may work.
    Unavailable,
}

impl Failure {
    /// A short, stable code for the web side.
    pub fn code(self) -> &'static str {
        match self {
            Self::Denied => "denied",
            Self::Mismatch => "mismatch",
            Self::Unavailable => "unavailable",
        }
    }
}

/// Only the native bridge chooses a platform; old records were all APNs.
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    #[default]
    Apns,
    Fcm,
}

/// The phone's address at its push service.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushToken {
    pub token: String,
    pub environment: Environment,
    #[serde(default)]
    pub platform: Platform,
}

impl PushToken {
    /// FCM tokens are opaque, not hexadecimal. There is no sandbox on FCM.
    #[cfg(any(target_os = "android", test))]
    pub(crate) fn fcm(token: String) -> Result<Self, Failure> {
        if token.is_empty() || token.len() > 4096 || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Failure::Unavailable);
        }
        Ok(Self {
            token,
            platform: Platform::Fcm,
            environment: Environment::Production,
        })
    }
}

/// Which environment issued a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Environment {
    Sandbox,
    Production,
}

/// A request to the gateway.
#[derive(Serialize)]
pub struct Request {
    pub method: &'static str,
    pub url: String,
    pub bearer: Option<String>,
    /// JSON text.
    pub body: Option<String>,
}

#[derive(Deserialize)]
pub struct Response {
    pub status: u16,
    pub body: String,
}

impl Response {
    /// The body of an answer with the status `expected`.
    fn expect(self, expected: u16) -> Result<String, Failure> {
        if self.status == expected {
            Ok(self.body)
        } else {
            Err(Failure::Unavailable)
        }
    }
}

/// Internal bridge request. Only `binding` comes from the page.
#[cfg(any(target_vendor = "apple", target_os = "android"))]
#[derive(Serialize)]
pub(crate) struct PreviewKeyArgs<'a> {
    pub origin: &'a str,
    pub binding: &'a str,
}

/// What the logic needs from the phone. Every call settles in bounded time,
/// except that `push_token` waits for the user when it asks.
pub trait Phone: Sync {
    /// The current push token. Fails with [`Failure::Denied`] without
    /// permission; may ask the user only if `ask` is set.
    fn push_token(&self, ask: bool) -> impl Future<Output = Result<PushToken, Failure>> + Send;

    /// Makes a random nonce and from now on keeps the proof that a push
    /// brings for it, and for no other nonce.
    fn expect_proof(&self) -> impl Future<Output = Result<String, Failure>> + Send;

    /// Waits for that proof, which may have arrived already.
    fn proof(&self) -> impl Future<Output = Result<String, Failure>> + Send;

    /// Sends `request` without following redirects.
    fn request(&self, request: Request) -> impl Future<Output = Result<Response, Failure>> + Send;

    /// Stops all pushes to this app on this phone, also without a network.
    fn unregister(&self) -> impl Future<Output = ()> + Send;

    /// Shares only the preview key with the notification service extension.
    fn preview_key(
        &self,
        origin: &str,
        binding: &str,
    ) -> impl Future<Output = Result<Option<String>, Failure>> + Send;

    /// Forgets the extension key, pending taps and the app icon's count.
    fn clear_preview(&self) -> impl Future<Output = Result<(), Failure>> + Send;

    /// Replaces the app icon's count without asking for permission. Zero clears it.
    fn set_unread_count(&self, count: u32) -> impl Future<Output = Result<(), Failure>> + Send;

    /// Removes and returns the oldest tap or typed response.
    fn take_open(&self) -> impl Future<Output = Result<Option<Open>, Failure>> + Send;

    /// The text last stored in the credential store. This and
    /// [`Phone::store`] do not suspend, so a cancelled action never leaves
    /// one half done.
    fn stored(&self) -> Result<Option<String>, Failure>;

    fn store(&self, text: &str) -> Result<(), Failure>;
}

/// Selects the generic wording when previews are off.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    ReplyFinished,
    AnswerNeeded,
}

/// Most bytes of a typed response, the engine's limit for a chat message.
const MAX_TEXT: usize = 16 * 1024;

/// In place of a chat: the approvals that linked channels wait for. The
/// engine never names the hidden chat behind one.
const CHANNEL_APPROVALS: &str = "0";
const INBOX: &str = "inbox";

/// Never take a URL, an origin or executable text as a tap destination.
#[derive(Deserialize, Eq, PartialEq, Serialize)]
pub struct Target {
    pub session_id: String,
    pub binding: String,
}

/// Whether `id` can name a pairing or a question.
fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Target {
    fn valid(&self) -> bool {
        valid_id(&self.binding)
            && (!self.is_chat()
                || self.session_id.len() <= 19
                    && !self.session_id.starts_with('0')
                    && self.session_id.bytes().all(|b| b.is_ascii_digit())
                    && self.session_id.parse::<i64>().is_ok())
    }

    fn is_chat(&self) -> bool {
        !matches!(self.session_id.as_str(), CHANNEL_APPROVALS | INBOX)
    }
}

/// A tap on a notification, or what the user typed or chose in it.
#[derive(Deserialize, Eq, PartialEq, Serialize)]
pub struct Open {
    #[serde(flatten)]
    pub target: Target,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response: Option<UserResponse>,
}

/// Sent by the page, never from here. Has no `Debug`, so that the user's
/// words cannot end up in a log.
#[derive(Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum UserResponse {
    Reply {
        text: String,
    },
    /// Has either `text` or `value`.
    Answer {
        request_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        value: Option<bool>,
    },
}

impl UserResponse {
    fn valid(&self) -> bool {
        fn message(text: &str) -> bool {
            text.len() <= MAX_TEXT && !text.trim().is_empty() && !text.contains('\0')
        }
        match self {
            Self::Reply { text } => message(text),
            Self::Answer {
                request_id,
                text,
                value,
            } => {
                valid_id(request_id)
                    && match (text, value) {
                        (Some(text), None) => message(text),
                        (None, Some(_)) => true,
                        _ => false,
                    }
            }
        }
    }
}

/// A question simple enough to answer without opening the chat.
#[derive(Deserialize, Serialize)]
pub struct Question {
    pub request_id: String,
    pub mode: Mode,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Text,
    Boolean,
    Choice,
}

/// An engine-formatted alert. Both text fields are absent in private mode.
#[derive(Serialize)]
pub struct Alert {
    pub kind: Kind,
    #[serde(flatten)]
    pub target: Target,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// The reply came from a schedule or check-back, not from a message.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub scheduled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<Question>,
    /// A request to approve or deny in the app, never in the alert.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub approval: bool,
}

impl Alert {
    /// Reads the arguments of `macos_notify`. Anything else the page sends
    /// is left out of the alert.
    pub fn from_page(arguments: &Value) -> Option<Self> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Arguments {
            kind: Kind,
            session_id: String,
            binding: String,
            title: Option<String>,
            body: Option<String>,
            #[serde(default)]
            scheduled: bool,
            question: Option<Question>,
            #[serde(default)]
            approval: bool,
        }
        let arguments = Arguments::deserialize(arguments).ok()?;
        Some(Self {
            kind: arguments.kind,
            target: Target {
                session_id: arguments.session_id,
                binding: arguments.binding,
            },
            title: arguments.title,
            body: arguments.body,
            scheduled: arguments.scheduled,
            question: arguments.question,
            approval: arguments.approval,
        })
    }

    fn valid(&self) -> bool {
        fn line(text: &str, limit: usize) -> bool {
            text.len() <= limit * 4
                && !text.trim().is_empty()
                && text.chars().count() <= limit
                && !text.chars().any(|c| {
                    c.is_control()
                        || matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
                })
        }
        self.target.valid()
            && match (&self.title, &self.body) {
                (Some(title), Some(body)) => line(title, 96) && line(body, 120),
                (None, None) => true,
                _ => false,
            }
            && (!self.scheduled || self.kind == Kind::ReplyFinished)
            // Nobody can answer a question that the alert does not show.
            && self.question.as_ref().is_none_or(|question| {
                self.kind == Kind::AnswerNeeded
                    && self.body.is_some()
                    && valid_id(&question.request_id)
            })
            && (!self.approval || self.kind == Kind::AnswerNeeded && self.question.is_none())
            && match self.target.session_id.as_str() {
                CHANNEL_APPROVALS => self.approval,
                INBOX => {
                    self.kind == Kind::AnswerNeeded && !self.approval && self.question.is_none()
                }
                _ => true,
            }
    }
}

/// Other local addresses are fine for ordinary alerts, but not key exchange.
fn trusted_transport(engine: &EngineOrigin) -> bool {
    let url = engine.url();
    url.scheme() == "https"
        || match url.host() {
            Some(url::Host::Domain("localhost")) => true,
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        }
}

/// A development exception, not a trusted transport. Require a literal
/// address and explicit port, without URL parsing's host or path fixups.
fn dev_http_preview(text: &str) -> Option<SocketAddr> {
    let authority = text.strip_prefix("http://")?;
    let authority = authority.strip_suffix('/').unwrap_or(authority);
    let address: SocketAddr = authority.parse().ok()?;
    let private = match address.ip() {
        IpAddr::V4(ip) => ip.is_private(),
        IpAddr::V6(ip) => ip.is_unique_local() && !authority.contains('%'),
    };
    (private && address.port() != 0).then_some(address)
}

/// Mac can also notify while the page is running, even without APNs.
pub trait Mac: Phone {
    fn permission(&self, ask: bool) -> impl Future<Output = Result<(), Failure>> + Send;
    fn present(&self, alert: Alert) -> impl Future<Output = Result<(), Failure>> + Send;
}

/// Neither the push token nor the revoke token crosses the page boundary.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Settings {
    pub send_token: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub local: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub http_preview: bool,
}

/// The entry in the credential store.
#[derive(Default, Serialize, Deserialize)]
struct Record {
    /// The engine origin that was given the send token.
    engine: String,
    /// The gateway origin that issued the tokens.
    gateway: String,
    /// Present only for a push registration.
    active: Option<Registration>,
    /// Opted in to local alerts only. Older iOS records have no such field.
    #[serde(default)]
    local: bool,
    /// The last pairing for which this opt-in supplied a key or local alert.
    binding: Option<String>,
    /// Revoke tokens of registrations still to be deleted at the gateway.
    retired: Vec<String>,
}

impl Record {
    fn enabled(&self) -> bool {
        self.local || self.active.is_some()
    }

    /// Turns notifications off, leaving the registration to be deleted.
    fn retire(&mut self) {
        self.local = false;
        if let Some(active) = self.active.take() {
            self.retired.push(active.revoke_token);
            let excess = self.retired.len().saturating_sub(MAX_RETIRED);
            self.retired.drain(..excess);
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Registration {
    push: PushToken,
    send_token: String,
    revoke_token: String,
    /// In seconds since the Unix epoch, not after the gateway's own time of
    /// issue.
    confirmed_at: u64,
}

impl Registration {
    /// Its age in seconds at `now`, or `None` if its send token must not be
    /// used any more: it expired, is of an earlier format, or was confirmed
    /// "in the future", when the clock was wrong and its age is unknown.
    fn age(&self, now: u64) -> Option<u64> {
        now.checked_sub(self.confirmed_at)
            .filter(|age| *age < LIFETIME && is_send_token(&self.send_token))
    }
}

/// The gateway's answer to a proof.
#[derive(Deserialize)]
struct Tokens {
    send_token: String,
    revoke_token: String,
}

fn is_send_token(token: &str) -> bool {
    is_token(token, SEND_PREFIX, MAX_SEND)
}

fn is_revoke_token(token: &str) -> bool {
    is_token(token, REVOKE_PREFIX, MAX_REVOKE)
}

/// Whether `token` is `prefix` and then up to `max` base64url characters.
fn is_token(token: &str, prefix: &str, max: usize) -> bool {
    token.strip_prefix(prefix).is_some_and(|rest| {
        (MIN_TOKEN..=max).contains(&rest.len())
            && rest
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    })
}

/// Reads the gateway origin compiled into the app: `https` only, without
/// path, query, or credentials.
pub fn gateway_origin(text: Option<&str>) -> Result<Option<EngineOrigin>, &'static str> {
    let Some(text) = text else {
        return Ok(None);
    };
    match EngineOrigin::parse(text) {
        Ok(origin) if origin.url().scheme() == "https" => Ok(Some(origin)),
        _ => Err("must be an https origin without path, query, or credentials"),
    }
}

/// The notifications of one device from one engine at a time through one
/// gateway.
pub struct Notifications<P> {
    phone: P,
    gateway: Option<EngineOrigin>,
    dev_http_preview: Option<SocketAddr>,
    /// Held during an action; there is one record and one expected proof.
    serial: Mutex<()>,
    /// Tells running and waiting actions that notifications are turned off.
    stopped: Notify,
    /// Disconnect must order its clear after any in-flight badge write, but
    /// cannot wait for `serial`: a gateway revocation may be in progress.
    badge_blocked: Mutex<bool>,
}

impl<P: Phone> Notifications<P> {
    pub fn new(phone: P, gateway: Option<EngineOrigin>) -> Self {
        #[cfg(all(target_os = "ios", debug_assertions))]
        let origin = option_env!("CROFFLE_DEV_HTTP_PREVIEW_ORIGIN");
        #[cfg(not(all(target_os = "ios", debug_assertions)))]
        let origin = None;
        Self {
            phone,
            gateway,
            dev_http_preview: origin.and_then(dev_http_preview),
            serial: Mutex::new(()),
            stopped: Notify::new(),
            badge_blocked: Mutex::new(false),
        }
    }

    fn http_preview(&self, engine: &EngineOrigin) -> bool {
        self.dev_http_preview.is_some_and(|address| {
            let url = engine.url();
            let host = match address.ip() {
                IpAddr::V4(ip) => url::Host::Ipv4(ip),
                IpAddr::V6(ip) => url::Host::Ipv6(ip),
            };
            url.scheme() == "http"
                && url.port_or_known_default() == Some(address.port())
                && url.host() == Some(host)
        })
    }

    /// Phones use push only. `gateway` is the one the engine sends to and
    /// is not needed to disable; the app only ever talks to its own.
    /// `now` is in seconds since the Unix epoch.
    pub async fn run(
        &self,
        engine: &EngineOrigin,
        action: Action,
        gateway: &str,
        now: u64,
    ) -> Result<Settings, Failure> {
        if action == Action::Disable {
            return self.disable(engine).await;
        }
        if self.gateway.is_none() && action != Action::Enable {
            return Ok(Settings::default());
        }
        self.unless_stopped(async {
            let record = self.load(engine).await?;
            let mut settings = self.remote(record, action, gateway, now).await?;
            settings.http_preview = settings.send_token.is_some() && self.http_preview(engine);
            Ok(settings)
        })
        .await
    }

    /// Turns off what an engine other than `engine` was given, also when
    /// `engine` itself never asks for notifications. Best effort: every later
    /// action and call does it first.
    pub async fn adopt(&self, engine: &EngineOrigin) {
        let _serial = self.serial.lock().await;
        if let Ok(mut record) = self.load(engine).await {
            // The shared key may outlive a missing registration record or a
            // failed deletion. Retry even on an unpaired launch.
            if !record.enabled() {
                let _ = self.phone.clear_preview().await;
            }
            let _ = self.revoke_retired(&mut record).await;
        }
    }

    /// Check transport independently of the page. A developer who permits
    /// one HTTP engine accepts that its page or key can be intercepted.
    pub async fn preview_key(
        &self,
        engine: &EngineOrigin,
        binding: &str,
        now: u64,
    ) -> Result<Option<String>, Failure> {
        if !valid_id(binding) || !(trusted_transport(engine) || self.http_preview(engine)) {
            return Ok(None);
        }
        self.unless_stopped(async {
            let mut record = self.load(engine).await?;
            if record.active.as_ref().and_then(|a| a.age(now)).is_none() {
                return Ok(None);
            }
            self.bind(&mut record, binding)?;
            let key = self.phone.preview_key(engine.as_str(), binding).await?;
            if key
                .as_deref()
                .is_some_and(|key| !crate::keystore::well_formed(key))
            {
                return Err(Failure::Unavailable);
            }
            Ok(key)
        })
        .await
    }

    /// Only this engine's opt-in, including a local-only Mac choice, can put
    /// a count on the icon. Clearing also works with a locked credential store.
    pub async fn set_unread_count(&self, engine: &EngineOrigin, count: u32) -> Result<(), Failure> {
        // Dropping the bridge future cannot cancel a write sent to the OS.
        // Let teardown clear the icon after that write finishes.
        let _serial = self.serial.lock().await;
        if count == 0 {
            return self.phone.set_unread_count(0).await;
        }
        if !self.load(engine).await?.enabled() {
            return Err(Failure::Denied);
        }
        let blocked = self.badge_blocked.lock().await;
        if *blocked {
            return Err(Failure::Denied);
        }
        self.phone.set_unread_count(count).await
    }

    /// Check against the native opt-in before the page sees even a chat
    /// number or the user's words. The page independently checks the current
    /// paired device. Entries of another pairing are dropped unseen; a
    /// response that no engine would take still opens its chat.
    pub async fn take_open(&self, engine: &EngineOrigin) -> Result<Option<Open>, Failure> {
        self.unless_stopped(async {
            let record = self.load(engine).await?;
            while let Some(mut open) = self.phone.take_open().await? {
                if record.enabled()
                    && record.binding.as_ref() == Some(&open.target.binding)
                    && open.target.valid()
                {
                    let chat = open.target.is_chat();
                    open.response = open.response.filter(|response| chat && response.valid());
                    return Ok(Some(open));
                }
            }
            Ok(None)
        })
        .await
    }

    fn bind(&self, record: &mut Record, binding: &str) -> Result<(), Failure> {
        if record.binding.as_deref() != Some(binding) {
            record.binding = Some(binding.to_owned());
            self.save(record)?;
        }
        Ok(())
    }

    /// Disconnect clears the key even when the gateway request to disable
    /// notifications is still in flight or the registration record is lost.
    /// No stale page can put its count back before a new opt-in.
    pub async fn disconnect(&self) -> Result<(), Failure> {
        self.stopped.notify_waiters();
        let mut blocked = self.badge_blocked.lock().await;
        *blocked = true;
        self.phone.clear_preview().await
    }

    /// A device key change must not pass an Android opt-in on to a new
    /// pairing, even if the page did not finish disabling notifications.
    /// Leave any gateway work for disable or the next adoption.
    #[cfg(any(target_os = "android", test))]
    pub(crate) async fn unpair(&self, engine: &EngineOrigin) -> Result<(), Failure> {
        self.stopped.notify_waiters();
        let _serial = self.serial.lock().await;
        let cleared = self.phone.clear_preview().await;
        let mut record = self.load(engine).await?;
        if record.enabled() {
            record.retire();
            record.binding = None;
            self.save(&record)?;
            self.phone.unregister().await;
        }
        cleared
    }

    /// Runs `work` alone, or drops it as soon as notifications are disabled.
    async fn unless_stopped<T: Default>(
        &self,
        work: impl Future<Output = Result<T, Failure>>,
    ) -> Result<T, Failure> {
        let stopped = self.stopped.notified();
        tokio::select! {
            biased;
            () = stopped => Ok(T::default()),
            result = async {
                let _serial = self.serial.lock().await;
                work.await
            } => result,
        }
    }

    async fn remote(
        &self,
        mut record: Record,
        action: Action,
        gateway: &str,
        now: u64,
    ) -> Result<Settings, Failure> {
        if action != Action::Enable && record.active.is_none() {
            let _ = self.revoke_retired(&mut record).await;
            return Ok(Settings::default());
        }
        self.check(gateway)?;
        let send_token = self.remote_token(&mut record, action, now).await?;
        if action == Action::Enable {
            *self.badge_blocked.lock().await = false;
        }
        Ok(Settings {
            send_token: Some(send_token),
            ..Settings::default()
        })
    }

    async fn remote_token(
        &self,
        record: &mut Record,
        action: Action,
        now: u64,
    ) -> Result<String, Failure> {
        let push = self.phone.push_token(action == Action::Enable).await;
        // Only sync may reuse an old token. Renew means the engine lost it
        // or the gateway refused it. Denial pauses delivery until reauthorized.
        if action == Action::Sync
            && let Some(active) = record.active.as_mut()
            && let Some(age) = active.age(now)
        {
            match &push {
                Err(Failure::Unavailable) => return Ok(std::mem::take(&mut active.send_token)),
                Ok(current) if active.push == *current => {
                    if age < RENEW_AFTER {
                        let _ = self.revoke_retired(record).await;
                        return record
                            .active
                            .take()
                            .map(|active| active.send_token)
                            .ok_or(Failure::Unavailable);
                    }
                    // The old token is valid until its replacement is saved.
                    let previous = active.send_token.clone();
                    return self.register(record, push?, now).await.or(Ok(previous));
                }
                _ => {}
            }
        }
        self.register(record, push?, now).await
    }

    /// Turns notifications off on the phone first, so that they stay off even
    /// if the gateway cannot be reached; the next action then tries again to
    /// delete the registration there.
    async fn disable(&self, engine: &EngineOrigin) -> Result<Settings, Failure> {
        self.stopped.notify_waiters();
        let _serial = self.serial.lock().await;
        let cleared = self.phone.clear_preview().await;
        self.phone.unregister().await;
        let mut record = self.load(engine).await?;
        if record.enabled() {
            record.retire();
            record.binding = None;
            if record.retired.is_empty() {
                self.save(&record)?;
            } else {
                // The gateway may still revoke even if the first write
                // fails. revoke_retired stores the final state again.
                let _ = self.save(&record);
            }
        }
        self.revoke_retired(&mut record).await?;
        cleared?;
        Ok(Settings::default())
    }

    /// Registers `push`, replacing the active registration, and returns the
    /// new send token.
    async fn register(
        &self,
        record: &mut Record,
        push: PushToken,
        now: u64,
    ) -> Result<String, Failure> {
        // Before the request: the push can arrive before its answer.
        let nonce = self.phone.expect_proof().await?;
        if !crate::keystore::well_formed(&nonce) {
            return Err(Failure::Unavailable);
        }
        let mut body = json!({
            "platform": push.platform,
            "environment": push.environment,
            "token": push.token,
            "nonce": nonce,
        });
        self.call("POST", REGISTRATIONS, None, Some(&body))
            .await?
            .expect(202)?;
        // The gateway kept no address, only a hash of all this to compare.
        let proof = self.phone.proof().await?;
        if !crate::keystore::well_formed(&proof) {
            return Err(Failure::Unavailable);
        }
        body["proof"] = proof.into();

        // Nothing is issued that a failing credential store could not keep.
        self.save(record)?;
        let answer = self
            .call("POST", CONFIRM, None, Some(&body))
            .await?
            .expect(200)?;
        let tokens: Tokens = serde_json::from_str(&answer).map_err(|_| Failure::Unavailable)?;
        if !is_send_token(&tokens.send_token) || !is_revoke_token(&tokens.revoke_token) {
            return Err(Failure::Unavailable);
        }

        record.retire();
        record.active = Some(Registration {
            push,
            send_token: tokens.send_token.clone(),
            revoke_token: tokens.revoke_token.clone(),
            confirmed_at: now,
        });
        if let Err(failure) = self.save(record) {
            // Without its revoke token it could not be turned off later.
            let _ = self.revoke(&tokens.revoke_token).await;
            return Err(failure);
        }
        let _ = self.revoke_retired(record).await;
        Ok(tokens.send_token)
    }

    /// Deletes the retired registrations at the gateway.
    async fn revoke_retired(&self, record: &mut Record) -> Result<(), Failure> {
        if record.retired.is_empty() {
            return Ok(());
        }
        // The gateway no longer has any registration of an earlier format.
        record.retired.retain(|token| is_revoke_token(token));
        for token in &record.retired {
            self.revoke(token).await?;
        }
        record.retired.clear();
        self.save(record)
    }

    async fn revoke(&self, token: &str) -> Result<(), Failure> {
        let response = self
            .call("DELETE", REGISTRATIONS, Some(token), None)
            .await?;
        // 401: the gateway has another key by now, which ended the
        // registration as well.
        if matches!(response.status, 204 | 401) {
            Ok(())
        } else {
            Err(Failure::Unavailable)
        }
    }

    /// Sends a request to the app's own gateway.
    async fn call(
        &self,
        method: &'static str,
        path: &str,
        bearer: Option<&str>,
        body: Option<&Value>,
    ) -> Result<Response, Failure> {
        let gateway = self.gateway.as_ref().ok_or(Failure::Mismatch)?;
        self.phone
            .request(Request {
                method,
                url: format!("{}{path}", gateway.as_str()),
                bearer: bearer.map(str::to_owned),
                body: body.map(Value::to_string),
            })
            .await
    }

    /// Refuses an engine that sends to another gateway: the send token would
    /// be useless there, and is none of that gateway's business.
    fn check(&self, gateway: &str) -> Result<(), Failure> {
        let same = self.gateway.as_ref().is_some_and(|own| {
            EngineOrigin::parse(gateway).is_ok_and(|origin| own.as_str() == origin.as_str())
        });
        if same { Ok(()) } else { Err(Failure::Mismatch) }
    }

    /// The stored record, as it applies to `engine` and this gateway. An
    /// unreadable one counts as none: the user can turn notifications on
    /// again, which replaces it. The registration of another engine is turned
    /// off on the phone and in the credential store before anything else
    /// happens, so that it stays off even if the gateway cannot be reached.
    async fn load(&self, engine: &EngineOrigin) -> Result<Record, Failure> {
        let gateway = self.gateway.as_ref().map_or("", EngineOrigin::as_str);
        let stored = self
            .phone
            .stored()?
            .and_then(|text| serde_json::from_str::<Record>(&text).ok());
        let changed = stored
            .as_ref()
            .is_some_and(|record| record.gateway != gateway);
        let mut record = stored.unwrap_or_default();
        let left = record.engine != engine.as_str() && record.enabled();
        engine.as_str().clone_into(&mut record.engine);
        gateway.clone_into(&mut record.gateway);
        if left || (changed && record.active.is_some()) {
            self.phone.unregister().await;
            self.phone.clear_preview().await?;
            record.retire();
            record.binding = None;
        }
        // Never hand another gateway a revoke token. A purely local choice
        // for this engine survives an app update with a different gateway.
        if changed {
            record.retired.clear();
        }
        if left || changed {
            self.save(&record)?;
        }
        Ok(record)
    }

    fn save(&self, record: &Record) -> Result<(), Failure> {
        let text = serde_json::to_string(record).map_err(|_| Failure::Unavailable)?;
        self.phone.store(&text)
    }
}

impl<P: Mac> Notifications<P> {
    pub async fn run_mac(
        &self,
        engine: &EngineOrigin,
        action: Action,
        gateway: &str,
        now: u64,
    ) -> Result<Settings, Failure> {
        if action == Action::Disable {
            return self.disable(engine).await;
        }
        self.unless_stopped(async {
            let mut record = self.load(engine).await?;
            // A local opt-in must not disclose a push token just because a
            // gateway was configured later. Only Enable can upgrade it.
            if self.gateway.is_some()
                && !gateway.is_empty()
                && (!record.local || action == Action::Enable)
            {
                return self.remote(record, action, gateway, now).await;
            }
            if action != Action::Enable && !record.enabled() {
                let _ = self.revoke_retired(&mut record).await;
                return Ok(Settings::default());
            }
            self.phone.permission(action == Action::Enable).await?;
            if !record.local {
                if record.active.is_some() {
                    self.phone.unregister().await;
                    self.phone.clear_preview().await?;
                    record.retire();
                }
                record.local = true;
                self.save(&record)?;
            }
            let _ = self.revoke_retired(&mut record).await;
            if action == Action::Enable {
                *self.badge_blocked.lock().await = false;
            }
            Ok(Settings {
                local: true,
                ..Settings::default()
            })
        })
        .await
    }

    /// The server page cannot use delivery to ask for permission or turn an
    /// old server's choice back on. Disable cancels queued alerts too.
    pub async fn notify(&self, engine: &EngineOrigin, alert: Alert) -> Result<(), Failure> {
        if !alert.valid() {
            return Err(Failure::Denied);
        }
        self.unless_stopped(async {
            let mut record = self.load(engine).await?;
            if !record.enabled() {
                return Err(Failure::Denied);
            }
            self.bind(&mut record, &alert.target.binding)?;
            self.phone.present(alert).await
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex as StdMutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use tauri::async_runtime::block_on;

    use super::*;

    const GATEWAY: &str = "https://notify.example.com";
    const NOW: u64 = 1_800_000_000;
    const DAY: u64 = 24 * 60 * 60;

    /// A phone together with the gateway it talks to.
    #[derive(Default)]
    struct FakePhone {
        state: StdMutex<State>,
        /// Lets `proof` wait forever, announcing it through `waiting`.
        push_lost: AtomicBool,
        waiting: Notify,
        revoke_pending: AtomicBool,
    }

    #[derive(Default)]
    struct State {
        denied: bool,
        unread_count: u32,
        presented: Vec<Alert>,
        preview: Option<(String, String)>,
        pending: VecDeque<Open>,
        no_push_service: bool,
        platform: Platform,
        push_token: String,
        stored: Option<String>,
        keychain_locked: bool,
        /// The keychain can be read but takes nothing new.
        keychain_full: bool,
        /// Path (and method) whose requests fail without reaching the gateway.
        unreachable: Vec<&'static str>,
        /// The gateway confirms, but its answer gets lost.
        answer_lost: bool,
        /// The gateway takes none of its earlier tokens any more.
        key_changed: bool,
        asked: usize,
        unregistered: usize,
        nonces: usize,
        nonce: String,
        proof: Option<String>,
        /// The last request for a proof.
        registration: Value,
        issued: usize,
        /// Live registrations: push token, send token, revoke token.
        live: Vec<(String, String, String)>,
        requests: Vec<String>,
    }

    fn hex(kind: char, number: usize) -> String {
        format!("{kind}{number:063x}")
    }

    /// As long as the gateway makes them at most.
    fn send_token(number: usize) -> String {
        format!("s1.{number:0>6144}")
    }

    fn revoke_token(number: usize) -> String {
        format!("r1.{number:0>256}")
    }

    impl FakePhone {
        fn state(&self) -> std::sync::MutexGuard<'_, State> {
            self.state.lock().expect("state")
        }
    }

    impl Mac for &FakePhone {
        async fn permission(&self, ask: bool) -> Result<(), Failure> {
            let mut state = self.state();
            state.asked += usize::from(ask);
            if state.denied {
                Err(Failure::Denied)
            } else {
                Ok(())
            }
        }

        async fn present(&self, alert: Alert) -> Result<(), Failure> {
            self.permission(false).await?;
            self.state().presented.push(alert);
            Ok(())
        }
    }

    impl Phone for &FakePhone {
        async fn push_token(&self, ask: bool) -> Result<PushToken, Failure> {
            let mut state = self.state();
            state.asked += usize::from(ask);
            if state.denied {
                return Err(Failure::Denied);
            }
            if state.no_push_service {
                return Err(Failure::Unavailable);
            }
            match state.platform {
                Platform::Fcm => PushToken::fcm(state.push_token.clone()),
                Platform::Apns => Ok(PushToken {
                    token: state.push_token.clone(),
                    environment: Environment::Sandbox,
                    platform: Platform::Apns,
                }),
            }
        }

        async fn expect_proof(&self) -> Result<String, Failure> {
            let mut state = self.state();
            state.nonces += 1;
            state.nonce = hex('a', state.nonces);
            state.proof = None;
            Ok(state.nonce.clone())
        }

        async fn proof(&self) -> Result<String, Failure> {
            if self.push_lost.load(Ordering::Relaxed) {
                self.waiting.notify_one();
                std::future::pending::<()>().await;
            }
            self.state().proof.clone().ok_or(Failure::Unavailable)
        }

        async fn request(&self, request: Request) -> Result<Response, Failure> {
            if request.method == "DELETE" && self.revoke_pending.load(Ordering::Relaxed) {
                return std::future::pending().await;
            }
            let mut state = self.state();
            let path = request
                .url
                .strip_prefix(GATEWAY)
                .expect("the app's own gateway")
                .to_owned();
            let name = format!("{} {path}", request.method);
            state.requests.push(name.clone());
            if state.unreachable.contains(&name.as_str()) {
                return Err(Failure::Unavailable);
            }
            let mut body: Value = request
                .body
                .map(|body| serde_json::from_str(&body).expect("JSON"))
                .unwrap_or_default();
            let (status, answer) = match name.as_str() {
                "POST /v1/notifications/registrations" => {
                    // The push overtakes the answer to this request.
                    assert_eq!(body["nonce"], state.nonce.as_str());
                    let (platform, environment) = match state.platform {
                        Platform::Apns => ("apns", "sandbox"),
                        Platform::Fcm => ("fcm", "production"),
                    };
                    assert_eq!(body["platform"], platform);
                    assert_eq!(body["environment"], environment);
                    assert_eq!(body["token"], state.push_token.as_str());
                    state.proof = Some(hex('b', state.nonces));
                    state.registration = body;
                    (202, Value::Null)
                }
                "POST /v1/notifications/registrations/confirm" => {
                    let proof = body.as_object_mut().and_then(|body| body.remove("proof"));
                    assert_eq!(proof, Some(Value::from(hex('b', state.nonces))));
                    assert_eq!(body, state.registration);
                    state.issued += 1;
                    let (send, revoke) = (send_token(state.issued), revoke_token(state.issued));
                    // Earlier registrations of the phone stay.
                    let push = state.push_token.clone();
                    state.live.push((push, send.clone(), revoke.clone()));
                    if state.answer_lost {
                        return Err(Failure::Unavailable);
                    }
                    (200, json!({ "send_token": send, "revoke_token": revoke }))
                }
                "DELETE /v1/notifications/registrations" => {
                    let bearer = request.bearer.expect("bearer");
                    assert!(is_revoke_token(&bearer), "{bearer:?}");
                    if state.key_changed {
                        (401, Value::Null)
                    } else {
                        state.live.retain(|live| live.2 != bearer);
                        (204, Value::Null)
                    }
                }
                other => panic!("unexpected request {other}"),
            };
            Ok(Response {
                status,
                body: answer.to_string(),
            })
        }

        async fn unregister(&self) {
            self.state().unregistered += 1;
        }

        async fn preview_key(
            &self,
            origin: &str,
            binding: &str,
        ) -> Result<Option<String>, Failure> {
            self.state().preview = Some((origin.to_owned(), binding.to_owned()));
            Ok(Some(hex('a', 1)))
        }

        async fn clear_preview(&self) -> Result<(), Failure> {
            let mut state = self.state();
            state.preview = None;
            state.pending.clear();
            state.unread_count = 0;
            Ok(())
        }

        async fn set_unread_count(&self, count: u32) -> Result<(), Failure> {
            if count != 0 {
                self.permission(false).await?;
            }
            self.state().unread_count = count;
            Ok(())
        }

        async fn take_open(&self) -> Result<Option<Open>, Failure> {
            Ok(self.state().pending.pop_front())
        }

        fn stored(&self) -> Result<Option<String>, Failure> {
            let state = self.state();
            if state.keychain_locked {
                return Err(Failure::Unavailable);
            }
            Ok(state.stored.clone())
        }

        fn store(&self, text: &str) -> Result<(), Failure> {
            let mut state = self.state();
            if state.keychain_locked || state.keychain_full {
                return Err(Failure::Unavailable);
            }
            state.stored = Some(text.to_owned());
            Ok(())
        }
    }

    fn phone() -> FakePhone {
        let phone = FakePhone::default();
        phone.state().push_token = "11".repeat(32);
        phone
    }

    /// The app showing one engine.
    struct App<'a> {
        notifications: Notifications<&'a FakePhone>,
        engine: EngineOrigin,
    }

    impl App<'_> {
        async fn run(
            &self,
            action: Action,
            gateway: &str,
            now: u64,
        ) -> Result<Option<String>, Failure> {
            self.notifications
                .run(&self.engine, action, gateway, now)
                .await
                .map(|settings| settings.send_token)
        }
    }

    fn app_for<'a>(phone: &'a FakePhone, engine: &str) -> App<'a> {
        let gateway = gateway_origin(Some(GATEWAY)).expect("gateway");
        App {
            notifications: Notifications::new(phone, gateway),
            engine: EngineOrigin::parse(engine).expect("engine"),
        }
    }

    fn app(phone: &FakePhone) -> App<'_> {
        app_for(phone, "https://engine.example.com")
    }

    fn run(app: &App<'_>, action: Action, now: u64) -> Result<Option<String>, Failure> {
        block_on(app.run(action, GATEWAY, now))
    }

    /// The only live registration's send token.
    fn live(phone: &FakePhone) -> String {
        let state = phone.state();
        assert_eq!(state.live.len(), 1, "live registrations");
        state.live[0].1.clone()
    }

    #[test]
    fn enabling_proves_the_phone_and_a_restart_keeps_the_token() {
        let phone = phone();
        let token = run(&app(&phone), Action::Enable, NOW).expect("enable");
        assert_eq!(token, Some(live(&phone)));

        let requests = phone.state().requests.len();
        assert_eq!(run(&app(&phone), Action::Sync, NOW + DAY), Ok(token));
        assert_eq!(phone.state().requests.len(), requests);
    }

    #[test]
    fn fcm_rotation_reproves_the_new_token_without_prompting_or_losing_the_binding() {
        let phone = phone();
        phone.state().platform = Platform::Fcm;
        phone.state().push_token = "first:opaque-fcm_token".into();
        let first = app(&phone);
        let old = run(&first, Action::Enable, NOW).expect("enable");
        block_on(first.notifications.preview_key(&first.engine, BINDING, NOW)).expect("key");

        let restarted = app(&phone);
        assert_eq!(run(&restarted, Action::Sync, NOW), Ok(old.clone()));
        phone.state().push_token = "second:opaque-fcm_token".into();
        phone.state().unreachable = vec!["POST /v1/notifications/registrations/confirm"];
        assert_eq!(
            run(&restarted, Action::Sync, NOW),
            Err(Failure::Unavailable)
        );
        assert_eq!(Some(live(&phone)), old);
        phone.state().unreachable.clear();
        let new = run(&restarted, Action::Sync, NOW).expect("rotated");
        assert_ne!(new, old);
        assert_eq!(new, Some(live(&phone)));
        assert_eq!(phone.state().asked, 1);
        phone.state().pending.push_back(tap(target()));
        let opened = block_on(restarted.notifications.take_open(&restarted.engine)).expect("tap");
        assert!(opened == Some(tap(target())));
    }

    #[test]
    fn unpairing_android_retires_locally_before_an_offline_gateway_can_answer() {
        let phone = phone();
        phone.state().platform = Platform::Fcm;
        let app = app(&phone);
        run(&app, Action::Enable, NOW).expect("enable");
        block_on(app.notifications.preview_key(&app.engine, BINDING, NOW)).expect("key");
        phone.state().unreachable = vec!["DELETE /v1/notifications/registrations"];
        block_on(app.notifications.unpair(&app.engine)).expect("disconnect");
        assert!(phone.state().preview.is_none());
        assert_eq!(run(&app, Action::Sync, NOW), Ok(None));
        assert_eq!(phone.state().live.len(), 1);
        phone.state().unreachable.clear();
        block_on(app.notifications.adopt(&app.engine));
        assert!(phone.state().live.is_empty());
    }

    #[test]
    fn sync_neither_asks_nor_registers_while_off() {
        let phone = phone();
        let app = app(&phone);
        assert_eq!(run(&app, Action::Sync, NOW), Ok(None));
        run(&app, Action::Enable, NOW).expect("enable");
        run(&app, Action::Disable, NOW).expect("disable");
        assert_eq!(run(&app, Action::Sync, NOW), Ok(None));

        let state = phone.state();
        assert_eq!(state.asked, 1);
        assert_eq!(state.issued, 1);
        assert!(state.live.is_empty());
    }

    #[test]
    fn enabling_again_always_issues_a_new_token() {
        let phone = phone();
        let app = app(&phone);
        let first = run(&app, Action::Enable, NOW).expect("enable");
        let second = run(&app, Action::Enable, NOW).expect("enable again");
        assert_ne!(first, second);
        assert_eq!(second, Some(live(&phone)));
    }

    #[test]
    fn disabling_offline_stays_off_and_is_finished_later() {
        let phone = phone();
        let app = app(&phone);
        run(&app, Action::Enable, NOW).expect("enable");
        phone.state().unreachable = vec!["DELETE /v1/notifications/registrations"];

        // The engine cannot be asked for its gateway either.
        let disabled = block_on(app.run(Action::Disable, "", NOW));
        assert_eq!(disabled, Err(Failure::Unavailable));
        assert_eq!(phone.state().unregistered, 1);
        assert_eq!(run(&app, Action::Sync, NOW), Ok(None));
        assert_eq!(phone.state().live.len(), 1);

        phone.state().unreachable.clear();
        assert_eq!(run(&app, Action::Sync, NOW), Ok(None));
        assert!(phone.state().live.is_empty());
        assert_eq!(run(&app, Action::Disable, NOW), Ok(None));
    }

    #[test]
    fn a_new_push_token_replaces_the_registration() {
        let phone = phone();
        let app = app(&phone);
        let old = run(&app, Action::Enable, NOW).expect("enable");
        phone.state().push_token = "22".repeat(32);

        // The old token is dead, so it is not handed out in the meantime.
        phone.state().unreachable = vec!["POST /v1/notifications/registrations"];
        assert_eq!(run(&app, Action::Sync, NOW), Err(Failure::Unavailable));

        phone.state().unreachable.clear();
        let new = run(&app, Action::Sync, NOW).expect("sync");
        assert_ne!(new, old);
        assert_eq!(new, Some(live(&phone)));
    }

    #[test]
    fn an_old_registration_is_renewed_when_possible() {
        let phone = phone();
        let app = app(&phone);
        let old = run(&app, Action::Enable, NOW).expect("enable");

        phone.state().unreachable = vec!["POST /v1/notifications/registrations"];
        assert_eq!(run(&app, Action::Sync, NOW + 30 * DAY), Ok(old.clone()));
        phone.state().unreachable.clear();
        let new = run(&app, Action::Sync, NOW + 30 * DAY).expect("renew");
        assert_ne!(new, old);
        assert_eq!(new, Some(live(&phone)));
        assert_eq!(run(&app, Action::Sync, NOW + 31 * DAY), Ok(new.clone()));

        // Confirmed "in the future": the clock cannot tell its age.
        assert_ne!(run(&app, Action::Sync, NOW), Ok(new));
    }

    #[test]
    fn a_failed_renewal_keeps_the_old_registration_until_it_expires() {
        let phone = phone();
        let app = app(&phone);
        let old = run(&app, Action::Enable, NOW).expect("enable");
        phone.state().answer_lost = true;
        let expiry = NOW + 90 * DAY;
        assert_eq!(run(&app, Action::Sync, NOW + 30 * DAY), Ok(old.clone()));
        assert_eq!(run(&app, Action::Sync, expiry - 1), Ok(old.clone()));
        assert_eq!(run(&app, Action::Sync, expiry), Err(Failure::Unavailable));

        phone.state().no_push_service = true;
        assert_eq!(run(&app, Action::Sync, expiry - 1), Ok(old));
        assert_eq!(run(&app, Action::Sync, expiry), Err(Failure::Unavailable));
        // Its age is unknown, so it may have expired as well.
        assert_eq!(run(&app, Action::Sync, NOW - 1), Err(Failure::Unavailable));

        phone.state().no_push_service = false;
        phone.state().answer_lost = false;
        let new = run(&app, Action::Sync, expiry).expect("sync");
        let state = phone.state();
        assert_eq!(new, Some(send_token(state.issued)));
        assert!(state.live.iter().all(|live| live.1 != send_token(1)));
    }

    #[test]
    fn a_renewed_registration_is_revoked_once_the_gateway_answers() {
        let phone = phone();
        let app = app(&phone);
        run(&app, Action::Enable, NOW).expect("enable");
        phone.state().unreachable = vec!["DELETE /v1/notifications/registrations"];
        let new = run(&app, Action::Sync, NOW + 30 * DAY).expect("renew");
        assert_eq!(phone.state().live.len(), 2);

        phone.state().unreachable.clear();
        assert_eq!(run(&app, Action::Sync, NOW + 31 * DAY), Ok(new.clone()));
        assert_eq!(new, Some(live(&phone)));
    }

    #[test]
    fn a_token_the_engine_dropped_is_replaced_and_never_returned() {
        let phone = phone();
        let app = app(&phone);
        assert_eq!(run(&app, Action::Renew, NOW), Ok(None));
        assert!(phone.state().requests.is_empty());

        let old = run(&app, Action::Enable, NOW).expect("enable");
        phone.state().unreachable = vec!["POST /v1/notifications/registrations"];
        assert_eq!(run(&app, Action::Renew, NOW), Err(Failure::Unavailable));
        phone.state().unreachable.clear();
        phone.state().no_push_service = true;
        assert_eq!(run(&app, Action::Renew, NOW), Err(Failure::Unavailable));

        phone.state().no_push_service = false;
        let new = run(&app, Action::Renew, NOW).expect("renew");
        assert_ne!(new, old);
        assert_eq!(new, Some(live(&phone)));
        // Only turning them on may ask the user.
        assert_eq!(phone.state().asked, 1);
    }

    #[test]
    fn a_registration_of_an_earlier_format_is_proved_again() {
        let phone = phone();
        let app = app(&phone);
        let (send, revoke, retired) = (hex('c', 1), hex('d', 1), hex('d', 2));
        let mut record = json!({
            "engine": app.engine.as_str(),
            "gateway": GATEWAY,
            "active": {
                "push": { "token": "11".repeat(32), "environment": "sandbox" },
                "send_token": send,
                "revoke_token": revoke,
                "confirmed_at": NOW,
                "doubtful": false,
            },
            "retired": [retired],
        });
        phone.state().stored = Some(record.to_string());
        phone.state().unreachable = vec!["POST /v1/notifications/registrations"];
        assert_eq!(run(&app, Action::Sync, NOW), Err(Failure::Unavailable));

        phone.state().unreachable.clear();
        let token = run(&app, Action::Sync, NOW).expect("sync");
        assert_eq!(token, Some(live(&phone)));
        assert_eq!(phone.state().asked, 0);
        // The fake gateway refuses to be sent an earlier revoke token.
        let stored = phone.state().stored.clone().expect("record");
        for old in [&send, &revoke, &retired] {
            assert!(!stored.contains(old.as_str()));
        }

        // One that was turned off stays off, with nothing left to delete.
        record["active"] = Value::Null;
        phone.state().stored = Some(record.to_string());
        let requests = phone.state().requests.len();
        assert_eq!(run(&app, Action::Sync, NOW), Ok(None));
        assert_eq!(phone.state().requests.len(), requests);
    }

    #[test]
    fn a_gateway_with_another_key_is_not_asked_to_revoke_forever() {
        let phone = phone();
        let app = app(&phone);
        run(&app, Action::Enable, NOW).expect("enable");
        phone.state().key_changed = true;
        assert_eq!(run(&app, Action::Disable, NOW), Ok(None));
        let requests = phone.state().requests.len();
        assert_eq!(run(&app, Action::Disable, NOW), Ok(None));
        assert_eq!(phone.state().requests.len(), requests);
    }

    #[test]
    fn nothing_is_issued_that_the_keychain_cannot_keep() {
        let phone = phone();
        let app = app(&phone);
        let old = run(&app, Action::Enable, NOW).expect("enable");
        phone.state().keychain_full = true;
        assert_eq!(run(&app, Action::Sync, NOW + 30 * DAY), Ok(old.clone()));
        assert_eq!(run(&app, Action::Enable, NOW), Err(Failure::Unavailable));
        assert_eq!(phone.state().issued, 1);
        assert_eq!(old, Some(live(&phone)));
    }

    #[test]
    fn tokens_have_their_own_prefix_length_and_alphabet() {
        let filled = |prefix: &str, length: usize| {
            prefix.to_owned() + &"aZ9-_".repeat(length.div_ceil(5))[..length]
        };
        for length in [64, 6144] {
            assert!(is_send_token(&filled("s1.", length)), "{length}");
        }
        for length in [64, 256] {
            assert!(is_revoke_token(&filled("r1.", length)), "{length}");
        }
        for length in [63, 6145] {
            assert!(!is_send_token(&filled("s1.", length)), "{length}");
        }
        for length in [63, 257] {
            assert!(!is_revoke_token(&filled("r1.", length)), "{length}");
        }
        assert!(!is_send_token(&filled("r1.", 64)));
        assert!(!is_revoke_token(&filled("s1.", 64)));
        for refused in ["=", "+", "/", ".", " ", "\n", "é"] {
            let token = filled("s1.", 64) + refused;
            assert!(!is_send_token(&token), "{refused:?}");
        }
    }

    #[test]
    fn a_withdrawn_permission_pauses_notifications() {
        let phone = phone();
        let app = app(&phone);
        let token = run(&app, Action::Enable, NOW).expect("enable");
        phone.state().denied = true;
        assert_eq!(run(&app, Action::Sync, NOW), Err(Failure::Denied));
        assert_eq!(run(&app, Action::Renew, NOW), Err(Failure::Denied));
        assert_eq!(run(&app, Action::Enable, NOW), Err(Failure::Denied));
        phone.state().denied = false;
        assert_eq!(run(&app, Action::Sync, NOW), Ok(token));
    }

    #[test]
    fn disabling_does_not_wait_for_a_push_that_never_comes() {
        let phone = phone();
        let app = app(&phone);
        phone.push_lost.store(true, Ordering::Relaxed);
        let (enabled, queued, disabled) = block_on(async {
            tokio::join!(
                app.run(Action::Enable, GATEWAY, NOW),
                app.run(Action::Sync, GATEWAY, NOW),
                async {
                    phone.waiting.notified().await;
                    app.run(Action::Disable, GATEWAY, NOW).await
                }
            )
        });
        assert_eq!((enabled, queued, disabled), (Ok(None), Ok(None), Ok(None)));
        assert_eq!(phone.state().issued, 0);

        phone.push_lost.store(false, Ordering::Relaxed);
        assert!(run(&app, Action::Enable, NOW).expect("enable").is_some());
    }

    #[test]
    fn a_send_token_goes_only_to_an_engine_with_the_same_gateway() {
        let phone = phone();
        let app = app(&phone);
        for other in [
            "",
            "https://other.example.com",
            "http://notify.example.com",
            "https://notify.example.com:8443",
            "https://notify.example.com/other",
            "https://notify.example.com/?query",
            "https://user@notify.example.com",
        ] {
            let enabled = block_on(app.run(Action::Enable, other, NOW));
            assert_eq!(enabled, Err(Failure::Mismatch), "{other:?}");
        }
        assert_eq!(phone.state().asked, 0);
        run(&app, Action::Enable, NOW).expect("enable");
        let synced = block_on(app.run(Action::Sync, "https://other.example.com", NOW));
        assert_eq!(synced, Err(Failure::Mismatch));
    }

    #[test]
    fn an_app_at_another_engine_starts_off_and_stops_the_old_one() {
        let phone = phone();
        run(&app(&phone), Action::Enable, NOW).expect("enable");
        let moved = app_for(&phone, "https://engine-2.example.com");
        assert_eq!(run(&moved, Action::Sync, NOW), Ok(None));
        assert!(phone.state().live.is_empty());
    }

    #[test]
    fn adopting_the_same_engine_keeps_its_registration() {
        let phone = phone();
        let app = app(&phone);
        let token = run(&app, Action::Enable, NOW).expect("enable");
        block_on(app.notifications.adopt(&app.engine));
        assert_eq!(run(&app, Action::Sync, NOW), Ok(token));
        assert_eq!(phone.state().unregistered, 0);
    }

    #[test]
    fn adopting_another_engine_offline_turns_the_old_one_off_for_good() {
        let phone = phone();
        let first = app(&phone);
        run(&first, Action::Enable, NOW).expect("enable");
        let moved = app_for(&phone, "https://engine-2.example.com");

        phone.state().unreachable = vec!["DELETE /v1/notifications/registrations"];
        block_on(moved.notifications.adopt(&moved.engine));
        assert_eq!(phone.state().unregistered, 1);
        // Also back at the first engine, which revokes it once it can.
        assert_eq!(run(&first, Action::Sync, NOW), Ok(None));
        assert_eq!(phone.state().live.len(), 1);
        phone.state().unreachable.clear();
        block_on(first.notifications.adopt(&first.engine));
        assert!(phone.state().live.is_empty());
    }

    #[test]
    fn an_unreadable_record_counts_as_off_but_a_locked_keychain_does_not() {
        let phone = phone();
        let app = app(&phone);
        phone.state().stored = Some("{".to_owned());
        assert_eq!(run(&app, Action::Sync, NOW), Ok(None));
        let token = run(&app, Action::Enable, NOW).expect("enable");

        phone.state().keychain_locked = true;
        assert_eq!(run(&app, Action::Sync, NOW), Err(Failure::Unavailable));
        // The old registration stays, and with it the way to turn it off.
        assert_eq!(run(&app, Action::Enable, NOW), Err(Failure::Unavailable));
        phone.state().keychain_locked = false;
        assert_eq!(run(&app, Action::Sync, NOW), Ok(token));
    }

    const BINDING: &str = "af0123456789abcdef0123456789abcd";

    fn target() -> Target {
        Target {
            binding: BINDING.to_owned(),
            session_id: "42".to_owned(),
        }
    }

    fn alert(kind: Kind) -> Alert {
        Alert {
            kind,
            target: target(),
            title: None,
            body: None,
            scheduled: false,
            question: None,
            approval: false,
        }
    }

    fn tap(target: Target) -> Open {
        Open {
            target,
            response: None,
        }
    }

    fn reply(text: &str) -> Open {
        Open {
            target: target(),
            response: Some(UserResponse::Reply {
                text: text.to_owned(),
            }),
        }
    }

    /// Reads what Swift hands over for a tap.
    fn opened(response: &Value) -> serde_json::Result<Open> {
        serde_json::from_value(json!({
            "binding": BINDING,
            "session_id": "42",
            "response": response,
        }))
    }

    #[test]
    fn dev_http_preview_requires_one_private_ip_and_explicit_port() {
        use std::net::Ipv4Addr;

        for ip in [
            Ipv4Addr::new(10, 1, 2, 3),
            Ipv4Addr::new(172, 16, 0, 9),
            Ipv4Addr::new(192, 168, 0, 10),
        ] {
            assert_eq!(
                dev_http_preview(&format!("http://{ip}:8080")),
                Some(SocketAddr::from((ip, 8080)))
            );
        }
        let link_local = Ipv4Addr::new(169, 254, 3, 4);
        for invalid in [
            "",
            "*",
            "http://*:80",
            "http://engine.example.com:80",
            "http://localhost:80",
            "http://127.0.0.1:80",
            "http://203.0.113.7:80",
            &format!("http://{link_local}:80"),
            "http://[fe80::1]:80",
            "http://[::1]:80",
            "http://[2001:db8::1]:80",
            "https://[fd00::5]:80",
            "http://[fd00::5]",
            "http://[fd00::5]:0",
            "http://[fd00::5]:65536",
            "http://user@[fd00::5]:80",
            "http://[fd00::5%1]:80",
            "http://[fd00::5]:80/path",
            "http://[fd00::5]:80?x",
            "http://[fd00::5]:80#x",
            "http://[fd00::5]:80,http://[fd00::6]:80",
        ] {
            assert_eq!(dev_http_preview(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn dev_http_preview_matches_the_active_engine_for_registration_and_key_exchange() {
        for (origin, exception, key) in [
            ("http://[fd00::5]", true, true),
            ("http://[fd00::5]:8080", false, false),
            ("http://[fd00::6]", false, false),
            ("https://[fd00::5]:80", false, true),
            ("http://localhost:80", false, true),
        ] {
            let phone = phone();
            let mut app = app_for(&phone, origin);
            app.notifications.dev_http_preview = dev_http_preview("http://[FD00:0::5]:80/");
            let settings = |action| {
                let result = block_on(app.notifications.run(&app.engine, action, GATEWAY, NOW));
                json!(result.expect("settings"))
            };
            let preview =
                |binding, now| block_on(app.notifications.preview_key(&app.engine, binding, now));
            assert_eq!(preview(BINDING, NOW), Ok(None));
            assert_eq!(settings(Action::Sync), json!({ "send_token": null }));
            for action in [Action::Enable, Action::Sync, Action::Renew] {
                let result = settings(action);
                assert_eq!(result["send_token"], live(&phone));
                assert_eq!(
                    result.get("http_preview"),
                    exception.then_some(&json!(true))
                );
            }
            assert_eq!(preview("invalid", NOW), Ok(None));
            assert_eq!(preview(BINDING, NOW + LIFETIME), Ok(None));
            assert_eq!(
                preview(BINDING, NOW),
                Ok(key.then(|| hex('a', 1))),
                "{origin}"
            );
            assert_eq!(settings(Action::Disable), json!({ "send_token": null }));
            assert_eq!(preview(BINDING, NOW), Ok(None));
        }
    }

    #[test]
    fn preview_key_needs_a_current_push_registration_and_safe_transport() {
        for (origin, trusted) in [
            ("https://engine.example.com", true),
            ("http://localhost:8080", true),
            ("http://127.0.0.1", true),
            ("http://[::1]", true),
            ("http://[fd00::5]", false),
            ("http://[fe80::1]", false),
        ] {
            let phone = phone();
            let mut app = app_for(&phone, origin);
            app.notifications.dev_http_preview = None;
            let uppercase = BINDING.to_uppercase();
            let key = |binding: &str, now| {
                block_on(app.notifications.preview_key(&app.engine, binding, now))
            };
            assert_eq!(key(BINDING, NOW), Ok(None));
            run(&app, Action::Enable, NOW).expect("enable");
            assert_eq!(key(&uppercase, NOW), Ok(None));
            assert_eq!(key(BINDING, NOW + LIFETIME), Ok(None));
            assert!(phone.state().preview.is_none());
            assert_eq!(key(BINDING, NOW), Ok(trusted.then(|| hex('a', 1))));
            assert_eq!(
                phone.state().preview,
                trusted.then(|| (origin.to_owned(), BINDING.to_owned()))
            );
            run(&app, Action::Disable, NOW).expect("disable");
            assert!(phone.state().preview.is_none());
            assert_eq!(key(BINDING, NOW), Ok(None));
        }
    }

    #[test]
    fn old_engine_key_and_taps_do_not_follow_a_server_change_or_disconnect() {
        let phone = phone();
        let app = app(&phone);
        let next = app_for(&phone, "https://other.example.com");
        for disconnect in [true, false] {
            run(&app, Action::Enable, NOW).expect("enable");
            block_on(app.notifications.preview_key(&app.engine, BINDING, NOW)).expect("key");
            phone.state().pending = [tap(target()), reply("for the old engine")].into();
            if disconnect {
                block_on(app.notifications.disconnect()).expect("disconnect");
            } else {
                block_on(next.notifications.adopt(&next.engine));
                assert_eq!(
                    block_on(next.notifications.preview_key(&next.engine, BINDING, NOW)),
                    Ok(None)
                );
            }
            let state = phone.state();
            assert!(state.preview.is_none());
            assert!(state.pending.is_empty());
        }
    }

    #[test]
    fn a_lost_registration_cannot_leave_the_extension_decrypting() {
        let phone = phone();
        let app = app(&phone);
        run(&app, Action::Enable, NOW).expect("enable");
        block_on(app.notifications.preview_key(&app.engine, BINDING, NOW)).expect("key");
        phone.state().stored = None;
        block_on(app.notifications.adopt(&app.engine));
        assert!(phone.state().preview.is_none());
    }

    #[test]
    fn local_previews_have_scalar_limits_and_only_a_valid_bound_tap_survives_restart() {
        let phone = phone();
        let app = app(&phone);
        let mac = &app.notifications;
        block_on(mac.run_mac(&app.engine, Action::Enable, "", NOW)).expect("local");
        assert_eq!(
            block_on(mac.preview_key(&app.engine, BINDING, NOW)),
            Ok(None)
        );
        let notify = |alert| block_on(mac.notify(&app.engine, alert));
        let preview = || Alert {
            title: Some("봇".repeat(96)),
            body: Some("𐀀".repeat(120)),
            ..alert(Kind::AnswerNeeded)
        };
        assert_eq!(notify(preview()), Ok(()));
        assert_eq!(phone.state().presented[0].body, preview().body);
        for body in [
            None,
            Some("a".repeat(121)),
            Some("x\ny".to_owned()),
            Some("x\u{202e}y".to_owned()),
        ] {
            assert_eq!(notify(Alert { body, ..preview() }), Err(Failure::Denied));
        }
        assert_eq!(
            notify(Alert {
                title: Some("봇".repeat(97)),
                ..preview()
            }),
            Err(Failure::Denied)
        );
        for id in ["", "0", "01", "+1", "4/2", "9223372036854775808"] {
            let mut bad = preview();
            id.clone_into(&mut bad.target.session_id);
            assert_eq!(notify(bad), Err(Failure::Denied));
        }
        let restarted = app_for(&phone, app.engine.as_str());
        let open = || block_on(restarted.notifications.take_open(&restarted.engine)).expect("open");
        phone.state().pending = [tap(Target {
            binding: "a".repeat(32),
            ..target()
        })]
        .into();
        assert!(open().is_none());
        phone.state().pending = [tap(Target {
            session_id: "1?x".to_owned(),
            ..target()
        })]
        .into();
        assert!(open().is_none());
        phone.state().pending = [tap(target())].into();
        assert!(open() == Some(tap(target())));
        assert!(open().is_none());
    }

    #[test]
    fn responses_arrive_in_order_and_never_from_another_pairing() {
        let phone = phone();
        let app = app(&phone);
        let mac = &app.notifications;
        let open = || block_on(mac.take_open(&app.engine)).expect("open");
        // Not opted in.
        phone.state().pending = [reply("early")].into();
        assert!(open().is_none());

        block_on(mac.run_mac(&app.engine, Action::Enable, "", NOW)).expect("local");
        block_on(mac.notify(&app.engine, alert(Kind::ReplyFinished))).expect("notify");
        let mut stale = reply("to an earlier pairing");
        stale.target.binding = "a".repeat(32);
        phone.state().pending = [reply("one"), stale, reply("two")].into();
        assert!(open() == Some(reply("one")));
        assert!(open() == Some(reply("two")));
        assert!(open().is_none());

        // Another server that names the same pairing gets nothing either.
        let other = EngineOrigin::parse("https://other.example.com").expect("engine");
        phone.state().pending = [reply("private")].into();
        assert!(matches!(block_on(mac.take_open(&other)), Ok(None)));
        assert!(phone.state().pending.is_empty());
    }

    #[test]
    fn a_response_that_cannot_be_sent_only_opens_the_chat() {
        let phone = phone();
        let app = app(&phone);
        let mac = &app.notifications;
        block_on(mac.run_mac(&app.engine, Action::Enable, "", NOW)).expect("local");
        block_on(mac.notify(&app.engine, alert(Kind::AnswerNeeded))).expect("notify");
        let take = |response: &Value| {
            phone.state().pending = [opened(response).expect("shape")].into();
            let open = block_on(mac.take_open(&app.engine)).expect("open");
            serde_json::to_value(open.expect("route")).expect("JSON")
        };
        let id = "0123456789abcdef".repeat(2);
        // 16 KiB in three-byte characters and one byte.
        let longest = "봇".repeat(MAX_TEXT / 3) + "a";
        for response in [
            json!({ "type": "reply", "text": "first\n\nsecond\tline" }),
            json!({ "type": "reply", "text": longest }),
            json!({ "type": "answer", "request_id": id, "text": "yes\nno" }),
            json!({ "type": "answer", "request_id": id, "value": true }),
            json!({ "type": "answer", "request_id": id, "value": false }),
        ] {
            assert_eq!(
                take(&response),
                json!({ "binding": BINDING, "session_id": "42", "response": response })
            );
        }
        for response in [
            json!({ "type": "reply", "text": "" }),
            json!({ "type": "reply", "text": " \n" }),
            json!({ "type": "reply", "text": "a\0b" }),
            json!({ "type": "reply", "text": longest + "a" }),
            json!({ "type": "answer", "request_id": id, "text": " " }),
            json!({ "type": "answer", "request_id": id }),
            json!({ "type": "answer", "request_id": id, "text": "yes", "value": true }),
            json!({ "type": "answer", "request_id": id.to_uppercase(), "value": true }),
            json!({ "type": "answer", "request_id": &id[1..], "value": true }),
            Value::Null,
        ] {
            assert_eq!(
                take(&response),
                json!({ "binding": BINDING, "session_id": "42" })
            );
        }
    }

    #[test]
    fn taps_outside_chats_survive_without_any_response() {
        let phone = phone();
        let app = app(&phone);
        let mac = &app.notifications;
        block_on(mac.run_mac(&app.engine, Action::Enable, "", NOW)).expect("local");
        block_on(mac.notify(&app.engine, alert(Kind::AnswerNeeded))).expect("notify");
        for session in ["0", "inbox"] {
            let destination = || Target {
                session_id: session.to_owned(),
                ..target()
            };
            let mut typed = reply("approve");
            typed.target = destination();
            let mut stale = tap(destination());
            stale.target.binding = "a".repeat(32);
            phone.state().pending = [stale, tap(destination()), typed].into();
            let open = || block_on(mac.take_open(&app.engine)).expect("open");
            assert!(open() == Some(tap(destination())));
            assert!(open() == Some(tap(destination())));
            assert!(open().is_none());
        }
    }

    #[test]
    fn responses_of_another_shape_are_refused() {
        for response in [
            json!("reply"),
            json!({ "text": "hi" }),
            json!({ "type": "approve", "text": "hi" }),
            json!({ "type": "reply" }),
            json!({ "type": "reply", "text": 1 }),
            json!({ "type": "reply", "text": "hi", "request_id": BINDING }),
            json!({ "type": "answer", "value": true }),
            json!({ "type": "answer", "request_id": BINDING, "value": "true" }),
            json!({ "type": "answer", "request_id": BINDING, "option": "a" }),
        ] {
            assert!(opened(&response).is_err(), "{response}");
        }
    }

    #[test]
    fn an_alert_offers_an_answer_only_for_a_question_it_shows() {
        let phone = phone();
        let app = app(&phone);
        let mac = &app.notifications;
        block_on(mac.run_mac(&app.engine, Action::Enable, "", NOW)).expect("local");
        let base = json!({
            "kind": "answer_needed",
            "sessionId": "42",
            "binding": BINDING,
            "title": "Desk · Answer needed",
            "body": "Ship it?",
        });
        // Passes on what Swift gets, or `None` when nothing is shown.
        let shown = |changes: Value| {
            let mut arguments = base.clone();
            let fields = arguments.as_object_mut().expect("object");
            fields.extend(changes.as_object().expect("object").clone());
            let alert = Alert::from_page(&arguments)?;
            block_on(mac.notify(&app.engine, alert)).ok()?;
            let alert = phone.state().presented.pop().expect("presented");
            Some(serde_json::to_value(alert).expect("JSON"))
        };
        let plain = json!({
            "kind": "answer_needed",
            "session_id": "42",
            "binding": BINDING,
            "title": "Desk · Answer needed",
            "body": "Ship it?",
        });
        assert_eq!(shown(json!({})), Some(plain.clone()));
        // A page cannot answer through an alert.
        let response = json!({ "type": "reply", "text": "yes" });
        assert_eq!(shown(json!({ "response": response })), Some(plain.clone()));
        for mode in ["text", "boolean", "choice"] {
            let question = json!({ "request_id": BINDING, "mode": mode });
            let mut expected = plain.clone();
            expected["question"] = question.clone();
            assert_eq!(shown(json!({ "question": question })), Some(expected));
        }
        let scheduled = shown(json!({ "kind": "reply_finished", "scheduled": true }));
        assert_eq!(scheduled.expect("shown")["scheduled"], true);

        let mut approval = plain.clone();
        approval["approval"] = true.into();
        assert_eq!(shown(json!({ "approval": true })), Some(approval.clone()));
        approval["session_id"] = "0".into();
        let channel = json!({ "approval": true, "sessionId": "0" });
        assert_eq!(shown(channel), Some(approval));
        let mut inbox = plain;
        inbox["session_id"] = "inbox".into();
        assert_eq!(shown(json!({ "sessionId": "inbox" })), Some(inbox));

        let question = json!({ "request_id": BINDING, "mode": "text" });
        for refused in [
            json!({ "sessionId": "inbox", "approval": true }),
            json!({ "sessionId": "inbox", "kind": "reply_finished" }),
            json!({ "sessionId": "inbox", "question": question }),
            json!({ "sessionId": "inbox", "scheduled": true }),
            json!({ "sessionId": "0" }),
            json!({ "sessionId": "0", "question": question }),
            json!({ "sessionId": "00", "approval": true }),
            json!({ "approval": true, "question": question }),
            json!({ "approval": true, "kind": "reply_finished" }),
            json!({ "approval": "yes" }),
            json!({ "scheduled": true }),
            json!({ "kind": "reply_finished", "question": question }),
            json!({ "title": null, "body": null, "question": question }),
            json!({ "question": { "request_id": BINDING, "mode": "approve" } }),
            json!({ "question": { "request_id": "4", "mode": "text" } }),
            json!({ "question": { "mode": "text" } }),
            json!({ "sessionId": 42 }),
        ] {
            assert_eq!(shown(refused.clone()), None, "{refused}");
        }
    }

    #[test]
    fn unread_count_needs_opt_in_but_clearing_needs_no_permission_or_store() {
        let phone = phone();
        let app = app(&phone);
        let set = |count| block_on(app.notifications.set_unread_count(&app.engine, count));
        assert_eq!(set(4), Err(Failure::Denied));
        run(&app, Action::Enable, NOW).expect("enable");
        set(4).expect("badge");
        assert_eq!(phone.state().unread_count, 4);
        phone.state().denied = true;
        assert_eq!(set(2), Err(Failure::Denied));
        phone.state().keychain_locked = true;
        set(0).expect("clear even when locked");
        assert_eq!(phone.state().unread_count, 0);
        assert_eq!(phone.state().asked, 1);
    }

    #[test]
    fn disconnect_clears_the_badge_without_waiting_for_a_gateway_revocation() {
        let phone = phone();
        let app = app(&phone);
        run(&app, Action::Enable, NOW).expect("enable");
        phone.state().unreachable = vec!["DELETE /v1/notifications/registrations"];
        run(&app, Action::Enable, NOW).expect("replace registration offline");
        let notifications = &app.notifications;
        block_on(notifications.set_unread_count(&app.engine, 2)).expect("badge");

        // On launch, adoption retries revoking the first registration. Its
        // gateway request stalls, but every local operation here is ready.
        phone.revoke_pending.store(true, Ordering::Relaxed);
        block_on(async {
            tokio::select! {
                biased;
                () = notifications.adopt(&app.engine) => panic!("expected pending revocation"),
                result = notifications.disconnect() => result.expect("disconnect"),
                () = std::future::ready(()) => panic!("disconnect waited for the gateway"),
            }
        });
        assert_eq!(phone.state().unread_count, 0);
        assert_eq!(
            block_on(notifications.set_unread_count(&app.engine, 3)),
            Err(Failure::Denied)
        );
    }

    #[test]
    fn local_mac_badge_cannot_be_restored_after_disable_disconnect_or_server_change() {
        let phone = phone();
        let mac = Notifications::new(&phone, None);
        let engine = app(&phone).engine;
        let other = EngineOrigin::parse("https://other.example.com").expect("engine");
        let run = |action| block_on(mac.run_mac(&engine, action, "", NOW));
        let set = |count| block_on(mac.set_unread_count(&engine, count));
        run(Action::Enable).expect("local");
        set(5).expect("badge");
        run(Action::Disable).expect("disable");
        assert_eq!(set(6), Err(Failure::Denied));
        assert_eq!(phone.state().unread_count, 0);

        run(Action::Enable).expect("local");
        set(2).expect("badge");
        block_on(mac.disconnect()).expect("disconnect");
        assert_eq!(set(3), Err(Failure::Denied));
        assert_eq!(phone.state().unread_count, 0);

        run(Action::Enable).expect("local");
        set(1).expect("badge");
        block_on(mac.adopt(&other));
        assert_eq!(
            block_on(mac.set_unread_count(&other, 1)),
            Err(Failure::Denied)
        );
        assert_eq!(phone.state().unread_count, 0);
        assert!(phone.state().requests.is_empty());
    }

    #[test]
    fn local_mac_requires_an_opt_in_and_never_registers_for_push() {
        let phone = phone();
        phone.state().no_push_service = true;
        let engine = app(&phone).engine;
        let mac = Notifications::new(&phone, None);
        let run = |action| block_on(mac.run_mac(&engine, action, GATEWAY, NOW));
        let notify = |kind| block_on(mac.notify(&engine, alert(kind)));
        assert_eq!(run(Action::Renew), Ok(Settings::default()));
        assert_eq!(notify(Kind::ReplyFinished), Err(Failure::Denied));
        assert_eq!(phone.state().asked, 0);

        phone.state().denied = true;
        assert_eq!(run(Action::Enable), Err(Failure::Denied));
        assert_eq!(run(Action::Sync), Ok(Settings::default()));
        phone.state().denied = false;
        let local = || Settings {
            local: true,
            ..Settings::default()
        };
        assert_eq!(run(Action::Enable), Ok(local()));
        assert_eq!(notify(Kind::ReplyFinished), Ok(()));
        phone.state().denied = true;
        assert_eq!(run(Action::Renew), Err(Failure::Denied));
        assert_eq!(notify(Kind::AnswerNeeded), Err(Failure::Denied));
        phone.state().denied = false;
        assert_eq!(run(Action::Sync), Ok(local()));
        assert_eq!(notify(Kind::AnswerNeeded), Ok(()));
        assert_eq!(run(Action::Disable), Ok(Settings::default()));
        assert_eq!(notify(Kind::ReplyFinished), Err(Failure::Denied));
        let state = phone.state();
        assert_eq!(state.asked, 2);
        assert!(
            state
                .presented
                .iter()
                .map(|a| a.kind)
                .eq([Kind::ReplyFinished, Kind::AnswerNeeded])
        );
        assert!(state.requests.is_empty());
    }

    #[test]
    fn local_mac_does_not_upgrade_or_follow_a_server_change_automatically() {
        let phone = phone();
        let app = app(&phone);
        let mac = &app.notifications;
        let run = |action, gateway| block_on(mac.run_mac(&app.engine, action, gateway, NOW));
        assert!(run(Action::Enable, "").expect("local").local);
        assert!(run(Action::Renew, GATEWAY).expect("still local").local);
        assert!(phone.state().requests.is_empty());
        let other = EngineOrigin::parse("https://other.example.com").expect("engine");
        block_on(mac.adopt(&other));
        assert_eq!(
            block_on(mac.notify(&other, alert(Kind::AnswerNeeded))),
            Err(Failure::Denied)
        );
        assert_eq!(run(Action::Sync, ""), Ok(Settings::default()));
    }

    #[test]
    fn mac_with_apns_also_delivers_live_events_and_retires_push_when_going_local() {
        let phone = phone();
        let app = app(&phone);
        let mac = &app.notifications;
        let run = |action, gateway| block_on(mac.run_mac(&app.engine, action, gateway, NOW));
        let enabled = run(Action::Enable, GATEWAY).expect("enable APNs");
        assert_eq!(enabled.send_token, Some(live(&phone)));
        assert!(!enabled.local);
        assert_eq!(
            block_on(mac.notify(&app.engine, alert(Kind::AnswerNeeded))),
            Ok(())
        );
        assert!(
            phone
                .state()
                .presented
                .iter()
                .map(|a| a.kind)
                .eq([Kind::AnswerNeeded])
        );
        assert_eq!(
            run(Action::Sync, "https://other.example.com"),
            Err(Failure::Mismatch)
        );
        assert!(run(Action::Sync, "").expect("local").local);
        assert!(phone.state().live.is_empty());
        assert_eq!(phone.state().unregistered, 1);
    }

    #[test]
    fn without_a_gateway_notifications_are_off() {
        let phone = phone();
        let app = App {
            notifications: Notifications::new(&phone, None),
            engine: EngineOrigin::parse("https://engine.example.com").expect("engine"),
        };
        assert_eq!(run(&app, Action::Enable, NOW), Err(Failure::Mismatch));
        assert_eq!(run(&app, Action::Sync, NOW), Ok(None));
        assert_eq!(run(&app, Action::Disable, NOW), Ok(None));
        assert!(phone.state().requests.is_empty());
    }

    #[test]
    fn the_gateway_must_be_a_bare_https_origin() {
        assert!(matches!(gateway_origin(None), Ok(None)));
        assert!(matches!(gateway_origin(Some(GATEWAY)), Ok(Some(_))));
        for refused in [
            "",
            "http://notify.example.com",
            "http://127.0.0.1:8080",
            "https://user@notify.example.com",
            "https://notify.example.com/v1",
            "https://notify.example.com/?a",
        ] {
            assert!(gateway_origin(Some(refused)).is_err(), "{refused:?}");
        }
    }
}
