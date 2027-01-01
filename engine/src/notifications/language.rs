//! What the engine writes itself in alerts and the Inbox, in the language that
//! the app of the receiving device last reported. The Korean follows the style
//! and terms of `web/src/i18n/README.md`. Titles are cut to 96 characters and
//! fixed bodies are not, so each has to stay within 120.

use crate::db::PgPool;
use serde::{Deserialize, Serialize};

use crate::Fault;
use crate::chat::tree::NEW_CHAT;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub(crate) enum Language {
    En,
    Ko,
}

pub(crate) struct Texts {
    // Labels at the end of an alert's title, or its body without a preview.
    pub(super) reply_finished: &'static str,
    pub(super) answer_needed: &'static str,
    pub(super) approval_needed: &'static str,
    pub(super) scheduled: &'static str,
    // Bodies of alerts.
    pub(super) image: &'static str,
    pub(super) review_in_chat: &'static str,
    pub(super) review_in_app: &'static str,
    pub(super) answer_in_app: &'static str,
    pub(super) open_inbox: &'static str,
    pub(super) open_chat: &'static str,
    pub(super) test_alert: &'static str,
    // Names of chats.
    pub(crate) new_chat: &'static str,
    pub(crate) channel_approvals: &'static str,
    // The Inbox: failures.
    pub(crate) failed_unauthorized: &'static str,
    pub(crate) failed_limited: &'static str,
    pub(crate) failed_interrupted: &'static str,
    pub(crate) failed_runaway: &'static str,
    pub(crate) failed_invalid: &'static str,
    pub(crate) failed: &'static str,
    // Reminders, questions and approvals.
    pub(crate) reminder: &'static str,
    pub(crate) question: &'static str,
    pub(crate) answer_question: &'static str,
    pub(crate) approved: &'static str,
    pub(crate) denied: &'static str,
    pub(crate) review_approval: &'static str,
    pub(crate) withheld: &'static str,
    // Vault, each a title and a body.
    pub(crate) vault_desktop: [&'static str; 2],
    pub(crate) vault_automatic: [&'static str; 2],
    pub(crate) vault_form: [&'static str; 2],
    pub(crate) vault_read: [&'static str; 2],
    // Friends and rooms.
    pub(crate) friend_request: fn(&str) -> String,
    pub(crate) bot_request: &'static str,
    pub(crate) bot_offer: &'static str,
    pub(crate) mentioned: &'static str,
    pub(crate) message_sent: &'static str,
}

static EN: Texts = Texts {
    reply_finished: "Reply finished",
    answer_needed: "Answer needed",
    approval_needed: "Approval needed",
    scheduled: "Scheduled",
    image: "Image",
    review_in_chat: "Open the chat to review this request.",
    review_in_app: "Open Croffle to review this request.",
    answer_in_app: "Open Croffle to answer this question.",
    open_inbox: "Open your Inbox to see what’s new.",
    open_chat: "Open the chat to see what’s new.",
    test_alert: "This is a test. This device can get notifications.",
    new_chat: NEW_CHAT,
    channel_approvals: "Channel approvals",
    failed_unauthorized: "The bot couldn’t reply. Check its AI account and model.",
    failed_limited: "The bot reached a limit. Try again later or shorten the request.",
    failed_interrupted: "The engine restarted before the reply finished.",
    failed_runaway: "The bot stopped after too many tool calls. Try a smaller task.",
    failed_invalid: "The reply couldn’t be shown. Check the request before retrying.",
    failed: "The reply didn’t finish. Open the chat to review the task.",
    reminder: "Reminder",
    question: "Question",
    answer_question: "Answer the question.",
    approved: "Request approved.",
    denied: "Request declined.",
    review_approval: "Review the approval request.",
    withheld: "Open the chat to review.",
    vault_desktop: [
        "A bot typed a saved value on a node's desktop",
        "Sent to the node. Review Vault activity for details.",
    ],
    vault_automatic: [
        "A bot used a secure form automatically",
        "Sent to the browser. Review Vault activity for details.",
    ],
    vault_form: [
        "A bot used a secure form",
        "Sent to the browser. Review Vault activity for details.",
    ],
    vault_read: [
        "A bot read saved values",
        "Shared with the bot. Review Vault activity for details.",
    ],
    friend_request: |handle| format!("{handle} sent you a friend request."),
    bot_request: "Asked your bot to check with you.",
    bot_offer: "Ask the bot’s owner for a follow-up?",
    mentioned: "Mentioned you.",
    message_sent: "Sent a message.",
};

static KO: Texts = Texts {
    reply_finished: "답장 완료",
    answer_needed: "답변 필요",
    approval_needed: "승인 필요",
    scheduled: "예약",
    image: "이미지",
    review_in_chat: "채팅을 열어 요청을 확인해 주세요.",
    review_in_app: "Croffle에서 요청을 확인해 주세요.",
    answer_in_app: "Croffle에서 질문에 답해 주세요.",
    open_inbox: "받은 알림에서 새 소식을 확인해 주세요.",
    open_chat: "채팅에서 새 소식을 확인해 주세요.",
    test_alert: "테스트 알림이에요. 이 기기에서 알림을 받을 수 있어요.",
    new_chat: "새 채팅",
    channel_approvals: "채널 승인",
    failed_unauthorized: "봇이 답장하지 못했어요. 봇의 AI 계정과 모델을 확인해 주세요.",
    failed_limited: "봇이 한도에 도달했어요. 나중에 다시 시도하거나 요청을 줄여 주세요.",
    failed_interrupted: "답장이 끝나기 전에 엔진이 다시 시작됐어요.",
    failed_runaway: "도구를 너무 많이 호출해서 봇이 멈췄어요. 더 작은 작업으로 시도해 주세요.",
    failed_invalid: "답장을 표시하지 못했어요. 다시 시도하기 전에 요청을 확인해 주세요.",
    failed: "답장을 끝내지 못했어요. 채팅을 열어 작업을 확인해 주세요.",
    reminder: "리마인더",
    question: "질문",
    answer_question: "질문에 답해 주세요.",
    approved: "요청을 승인했어요.",
    denied: "요청을 거부했어요.",
    review_approval: "승인 요청을 확인해 주세요.",
    withheld: "채팅을 열어 확인해 주세요.",
    vault_desktop: [
        "봇이 저장된 값을 노드의 데스크톱에 입력했어요",
        "노드로 보냈어요. 자세한 내용은 금고 활동에서 확인해 주세요.",
    ],
    vault_automatic: [
        "봇이 보안 양식을 자동으로 사용했어요",
        "브라우저로 보냈어요. 자세한 내용은 금고 활동에서 확인해 주세요.",
    ],
    vault_form: [
        "봇이 보안 양식을 사용했어요",
        "브라우저로 보냈어요. 자세한 내용은 금고 활동에서 확인해 주세요.",
    ],
    vault_read: [
        "봇이 저장된 값을 읽었어요",
        "봇에 전달했어요. 자세한 내용은 금고 활동에서 확인해 주세요.",
    ],
    friend_request: |handle| format!("{handle} 님이 친구 요청을 보냈어요."),
    bot_request: "내 봇을 통해 확인을 요청했어요.",
    bot_offer: "봇 소유자에게 추가 답변을 요청할까요?",
    mentioned: "나를 언급했어요.",
    message_sent: "메시지를 보냈어요.",
};

impl Language {
    pub(crate) fn texts(self) -> &'static Texts {
        match self {
            Self::En => &EN,
            Self::Ko => &KO,
        }
    }

    /// The language of the app on `device`.
    pub(crate) async fn of(pool: &PgPool, device: i64) -> Result<Self, Fault> {
        sqlx::query_scalar("SELECT language FROM croffle.devices WHERE id = $1")
            .bind(device)
            .fetch_optional(pool)
            .await?
            .ok_or(Fault::Unauthorized)
    }

    pub(super) async fn set(self, pool: &PgPool, device: i64) -> Result<(), Fault> {
        sqlx::query("UPDATE croffle.devices SET language = $2 WHERE id = $1 AND language <> $2")
            .bind(device)
            .bind(self)
            .execute(pool)
            .await?;
        Ok(())
    }
}
