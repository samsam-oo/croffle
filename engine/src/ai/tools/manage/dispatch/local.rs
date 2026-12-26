//! The actions of the `local` operation: how croffle looks, and what it
//! shows, on the device that approves them. The app's own list is in
//! `web/src/features/chat/manageLocal.ts`; anything that is not on both
//! lists never reaches a page.

use std::collections::HashSet;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::Fault;
use crate::chat::tree::MAX_MEMBERS;
use crate::settings::present;

/// Largest integer JavaScript holds exactly.
const MAX_ID: i64 = (1 << 53) - 1;
/// Longest search, model, and effort, in characters.
const MAX_TEXT: usize = 200;
/// The same for a message to prefill.
const MAX_DRAFT: usize = 4000;
const MAX_NAME: usize = 64;

#[derive(Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Theme {
        theme: Theme,
    },
    CompactChats {
        compact: bool,
    },
    PaneWidth {
        // Required, so that a missing width is not taken for the default.
        #[serde(deserialize_with = "nullable")]
        width: Option<Id>,
    },
    Folder {
        folder_id: Id,
        open: bool,
    },
    SearchChats {
        query: Text<MAX_TEXT>,
    },
    // Braces: serde ignores unknown fields of a unit variant.
    OpenChats {},
    OpenChat {
        chat_id: Id,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        cursor: Option<Id>,
    },
    OpenScreen {
        chat_id: Id,
        node_id: Id,
    },
    OpenBrowser {
        chat_id: Id,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        node_id: Option<Id>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        bot_id: Option<Id>,
    },
    NewChat {
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        bot_ids: Option<Vec<Id>>,
    },
    ChatModel {
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        chat_id: Option<Id>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<Text<MAX_TEXT>>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        account_id: Option<Id>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        effort: Option<Text<MAX_TEXT>>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        fast: Option<bool>,
    },
    OpenSettings {
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        page: Option<Name>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<Target>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        view: Option<Name>,
    },
    CloseSettings {},
    /// The window of the screen that is open in the chat shown.
    ScreenView {
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        size: Option<Size>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        corner: Option<Corner>,
        /// `null` for the default.
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        width: Option<Option<Id>>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        pinned: Option<bool>,
    },
    CloseScreen {},
    ReconnectScreen {},
    /// Only points at the button; the person presses it.
    OfferTakeover {},
    ReturnControl {},
    /// Fills a message field; the person sends it.
    Draft {
        text: Text<MAX_DRAFT>,
        #[serde(default, deserialize_with = "present")]
        #[serde(skip_serializing_if = "Option::is_none")]
        chat_id: Option<Id>,
    },
    /// Only opens the question; the person answers it.
    OpenDisconnect {},
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Theme {
    Light,
    Dark,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Size {
    Small,
    Large,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(try_from = "i64")]
struct Id(i64);

impl TryFrom<i64> for Id {
    type Error = Fault;

    fn try_from(id: i64) -> Result<Self, Fault> {
        if (1..=MAX_ID).contains(&id) {
            Ok(Self(id))
        } else {
            Err(Fault::Invalid)
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(try_from = "String")]
struct Text<const MAX: usize>(String);

impl<const MAX: usize> TryFrom<String> for Text<MAX> {
    type Error = Fault;

    fn try_from(text: String) -> Result<Self, Fault> {
        if text.chars().count() <= MAX {
            Ok(Self(text))
        } else {
            Err(Fault::Invalid)
        }
    }
}

/// One step of a page's address, so never a path or a URL.
#[derive(Deserialize, Serialize)]
#[serde(try_from = "String")]
struct Name(String);

impl TryFrom<String> for Name {
    type Error = Fault;

    fn try_from(name: String) -> Result<Self, Fault> {
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
        if (1..=MAX_NAME).contains(&name.len()) && name.bytes().all(plain) {
            Ok(Self(name))
        } else {
            Err(Fault::Invalid)
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum Target {
    Id(Id),
    Name(Name),
}

fn nullable<'de, D: Deserializer<'de>>(de: D) -> Result<Option<Id>, D::Error> {
    Option::deserialize(de)
}

/// `body` when it is exactly one known action; `Invalid` otherwise.
pub(super) fn checked(body: Map<String, Value>) -> Result<Map<String, Value>, Fault> {
    let action = Action::deserialize(Value::Object(body)).map_err(|_| Fault::Invalid)?;
    let fits = match &action {
        Action::NewChat { bot_ids: Some(ids) } => {
            (1..=MAX_MEMBERS).contains(&ids.len())
                && ids.iter().collect::<HashSet<_>>().len() == ids.len()
        }
        Action::ChatModel {
            model, account_id, ..
        } => account_id.is_none() || model.is_some(),
        Action::OpenSettings { page, id, view } => {
            (id.is_none() || page.is_some()) && (view.is_none() || id.is_some())
        }
        Action::ScreenView {
            size,
            corner,
            width,
            pinned,
        } => size.is_some() || corner.is_some() || width.is_some() || pinned.is_some(),
        // A command is never one key press away from running.
        Action::Draft {
            text: Text(text), ..
        } => {
            let start = text.trim_start();
            !start.is_empty() && !start.starts_with('/') && !text.contains('\0')
        }
        _ => true,
    };
    match serde_json::to_value(&action) {
        Ok(Value::Object(body)) if fits => Ok(body),
        _ => Err(Fault::Invalid),
    }
}
