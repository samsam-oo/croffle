//! Workspace-local, bounded resource invalidations. No identifiers, arguments,
//! credentials or results enter this channel. Consumers re-authorize ordinary
//! reads, and recover a lagged receiver with a full resync, not partial replay.

use croffle_proto::v1::RpcMethod;
use tokio::sync::broadcast;

use crate::db::PgPool;

const CAPACITY: usize = 64;

#[derive(Clone)]
pub struct Changes {
    sender: broadcast::Sender<RpcMethod>,
}

impl Default for Changes {
    fn default() -> Self {
        let (sender, _) = broadcast::channel(CAPACITY);
        Self { sender }
    }
}

impl Changes {
    /// Publish only after a committed mutation. Multi-action callers must first
    /// exclude query operations; otherwise a refresh could invalidate itself.
    pub fn publish(&self, method: RpcMethod) {
        for &read in affected(method) {
            // No listeners is normal. There is no retained/unbounded backlog.
            let _ = self.sender.send(read);
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<RpcMethod> {
        self.sender.subscribe()
    }

    /// Transactional event writers that do not retain the event kinds call
    /// this after commit. Streaming appenders use `event` instead, so deltas
    /// never cause settings/history refresh storms.
    pub fn committed(&self) {
        use RpcMethod::*;
        for method in [
            BotsList,
            ChatTreeGet,
            ChatContext,
            JobsList,
            JobGet,
            UsageGet,
            InboxGet,
            QuestionsGet,
            SchedulesGet,
            BotWaitsList,
            AiGet,
            AiDreamsGet,
            AiLearningGet,
            Skills,
            Documents,
            VaultGet,
        ] {
            self.publish(method);
        }
    }

    pub fn event(&self, kind: &str) {
        use RpcMethod::*;
        let methods: &[RpcMethod] = match kind {
            "ai_delta" | "ai_tool" | "ai_screen" | "result" | "error" => &[],
            "schedules_changed" => &[SchedulesGet, ChatTreeGet],
            "job_state" => &[JobsList, JobGet],
            "ask_requested" | "ask_resolved" | "approval_requested" | "approval_approved"
            | "approval_denied" => &[InboxGet, QuestionsGet, AiApprovalsGet, PeoplePending],
            "ai_started" => &[BotWaitsList, ChatContext, ChatTreeGet],
            "ai_done" | "ai_error" | "ai_cancelled" => {
                &[BotWaitsList, ChatContext, UsageGet, BotsList, ChatTreeGet]
            }
            "user" | "chat" | "chat_rewound" | "context_compacted" => {
                &[ChatTreeGet, ChatHistory, ChatContext, BotWaitsList]
            }
            "bots_changed" => &[BotsList, ChatTreeGet],
            "answer_saved" => &[AiAskingAnswersList],
            "ai_settings_changed" => &[AiGet, BotsList],
            "chat_read" => &[InboxGet],
            _ => &[],
        };
        for &method in methods {
            self.publish(method);
        }
    }
}

/// Resolve a lower-level producer's exact workspace, never its control pool.
/// Closed workspaces have no subscribers; opening one gets a fresh snapshot.
pub fn publish(pool: &PgPool, method: RpcMethod) {
    if let Some(accounts) = crate::accounts::for_pool(pool)
        && let Some(changes) = accounts.changes()
    {
        changes.publish(method);
    }
}

/// Match the directory snapshot's visibility, not every open workspace.
pub async fn account_viewers(
    db: &mut sqlx::PgConnection,
    user: &str,
) -> Result<Vec<String>, crate::Fault> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM croffle.users WHERE provisioned AND NOT suspended \
         AND (id = $1 OR role IN ('owner', 'admin'))",
    )
    .bind(user)
    .fetch_all(db)
    .await?)
}

/// All accounts that can inspect and cancel member invitations.
pub async fn managers(db: &mut sqlx::PgConnection) -> Result<Vec<String>, crate::Fault> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM croffle.users WHERE provisioned AND NOT suspended AND role IN ('owner', 'admin')",
    )
    .fetch_all(db)
    .await?)
}

fn affected(method: RpcMethod) -> &'static [RpcMethod] {
    use RpcMethod::*;
    match method {
        AccountsChange => &[AccountsGet],
        SocialChange => &[SocialGet, PeopleGet, PeoplePending],
        FederationChange => &[FederationGet, SocialGet, PeopleGet],
        BotCreate | BotImport | BotDelete | BotProfile => &[
            BotsList,
            BotProfile,
            ChatTreeGet,
            HiddenChatsGet,
            AiGet,
            SchedulesGet,
            SocialGet,
            Skills,
            Documents,
            UsageGet,
        ],
        PeopleChange => &[PeopleGet, PeoplePending, InboxGet],
        NodeInvite | LinkedNodeInvite | NodeSetScopes | NodeSetName => &[
            NodesList,
            LinkedNodeGet,
            DevicesList,
            NodeMcpCatalog,
            McpGet,
            VaultGet,
        ],
        DeviceRevoke => &[DevicesList, NodesList, LinkedNodeGet, SchedulesGet],
        ChatCompact | ChatContextSettings => &[ChatContext, ChatHistory],
        ChatRewind | ChatRewindUndo | ChatFork => &[
            ChatTreeGet,
            ChatHistory,
            ChatContext,
            BotWaitsList,
            HiddenChatsGet,
        ],
        HiddenChatsChange => &[HiddenChatsGet, ChatTreeGet, ChatArchived],
        ChatTreeChange | AutoOrganizeSet => &[ChatTreeGet, AutoOrganizeGet, ChatArchived],
        TelemetrySet => &[TelemetryGet],
        InboxChange => &[InboxGet],
        AlertPolicySet => &[AlertPolicyGet],
        NotificationsSet => &[NotificationsGet, NotificationBinding],
        WebNotificationsSet => &[WebNotificationsGet, NotificationBinding],
        AiAccountCreate | AiAccountRename | AiSettingsSet | AiAccountRemove | AiLogin => {
            &[AiGet, BotsList]
        }
        AiHelperSet => &[AiHelperGet],
        AiImagesSet => &[AiImagesGet],
        AiApprovalsSet => &[AiApprovalsGet],
        AiLearningSet => &[AiLearningGet],
        AiDreamsChange => &[AiDreamsGet, Documents],
        AiPermissionsSet => &[AiPermissionsGet],
        AiAskingSet => &[AiAskingGet, AiAskingAnswersList],
        AiAskingAnswerDelete | AiAskingAnswersList => &[AiAskingAnswersList],
        TurnCancel => &[ChatContext, BotWaitsList, JobsList, UsageGet],
        JobStop => &[JobsList, JobGet],
        AcpList | AcpInstruct | AcpLink | AcpAnswer | AcpDecide | AcpStop => &[AcpList, AcpDetail],
        SchedulesChange => &[SchedulesGet, ChatTreeGet],
        Manage => &[
            BotsList,
            ChatTreeGet,
            AiGet,
            AiPermissionsGet,
            AiAskingGet,
            AiApprovalsGet,
            AiHelperGet,
            AiImagesGet,
            AiLearningGet,
            McpGet,
            McpOauthGet,
            IntegrationsGet,
            ChannelsGet,
            TelemetryGet,
            ConnectedApps,
            SchedulesGet,
            Skills,
            Documents,
            NodesList,
            DevicesList,
        ],
        McpChange => &[McpGet, McpOauthGet, NodeMcpCatalog],
        McpOauthChange | McpOauthNativeComplete => &[McpOauthGet, McpGet],
        IntegrationsChange => &[IntegrationsGet],
        VaultChange => &[VaultGet, VaultRequestsGet],
        VaultRequestsChange => &[VaultRequestsGet, VaultGet],
        QuestionAnswer => &[QuestionsGet, InboxGet, PeoplePending, PeopleGet],
        ChannelsChange => &[ChannelsGet],
        ConnectedAppConsent => &[ConnectedApps],
        SecurityNotificationsSet => &[SecurityNotificationsGet],
        // Read-side signals may also be published directly by autonomous
        // producers. This allowlist prevents mutation methods on the wire.
        AccountsGet => &[AccountsGet],
        LinksList => &[LinksList],
        SocialGet => &[SocialGet],
        FederationGet => &[FederationGet],
        BotsList => &[BotsList],
        PeopleGet => &[PeopleGet],
        PeoplePending => &[PeoplePending],
        NodesList => &[NodesList],
        NodeUpdateStatus | NodeUpdateStart => &[NodeUpdateStatus],
        LinkedNodeGet => &[LinkedNodeGet],
        NodeMcpCatalog => &[NodeMcpCatalog],
        DevicesList => &[DevicesList],
        ChatHistory => &[ChatHistory],
        ChatContext => &[ChatContext],
        HiddenChatsGet => &[HiddenChatsGet],
        ChatTreeGet => &[ChatTreeGet],
        TelemetryGet => &[TelemetryGet],
        InboxGet => &[InboxGet],
        AlertPolicyGet => &[AlertPolicyGet],
        NotificationsGet => &[NotificationsGet],
        WebNotificationsGet => &[WebNotificationsGet],
        NotificationBinding => &[NotificationBinding],
        AiGet => &[AiGet],
        AiHelperGet => &[AiHelperGet],
        AiImagesGet => &[AiImagesGet],
        AiApprovalsGet => &[AiApprovalsGet],
        AiLearningGet => &[AiLearningGet],
        AiDreamsGet => &[AiDreamsGet],
        AiPermissionsGet => &[AiPermissionsGet],
        AiAskingGet => &[AiAskingGet],
        JobsList => &[JobsList],
        JobGet => &[JobGet],
        UsageGet => &[UsageGet],
        SchedulesGet => &[SchedulesGet],
        Skills => &[Skills],
        Documents => &[Documents],
        McpGet => &[McpGet],
        McpOauthGet => &[McpOauthGet],
        IntegrationsGet => &[IntegrationsGet],
        VaultGet => &[VaultGet],
        VaultRequestsGet => &[VaultRequestsGet],
        QuestionsGet => &[QuestionsGet],
        ChannelsGet => &[ChannelsGet],
        ConnectedApps => &[ConnectedApps],
        BotWaitsList => &[BotWaitsList],
        AutoOrganizeGet => &[AutoOrganizeGet],
        ChatArchived => &[ChatArchived],
        SecurityNotificationsGet => &[SecurityNotificationsGet],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::broadcast::error::TryRecvError;

    #[test]
    fn mutations_reach_other_sessions_but_not_other_workspaces() {
        let workspace = Changes::default();
        let other = Changes::default();
        let mut first = workspace.subscribe();
        let mut second = workspace.clone().subscribe();
        let mut unrelated = other.subscribe();
        workspace.publish(RpcMethod::NodeSetScopes);
        assert_eq!(first.try_recv(), Ok(RpcMethod::NodesList));
        assert_eq!(second.try_recv(), Ok(RpcMethod::NodesList));
        assert_eq!(unrelated.try_recv(), Err(TryRecvError::Empty));
    }

    #[test]
    fn remembered_answers_refresh_on_save_delete_and_forget_all() {
        use RpcMethod::*;
        let changes = Changes::default();
        let mut receiver = changes.subscribe();
        changes.event("answer_saved");
        assert_eq!(receiver.try_recv(), Ok(AiAskingAnswersList));
        changes.publish(AiAskingAnswerDelete);
        assert_eq!(receiver.try_recv(), Ok(AiAskingAnswersList));
        changes.publish(AiAskingSet);
        assert_eq!(receiver.try_recv(), Ok(AiAskingGet));
        assert_eq!(receiver.try_recv(), Ok(AiAskingAnswersList));
        assert_eq!(receiver.try_recv(), Err(TryRecvError::Empty));
    }

    #[test]
    fn slow_consumers_get_explicit_lag_instead_of_partial_replay() {
        let changes = Changes::default();
        let mut receiver = changes.subscribe();
        for _ in 0..=CAPACITY {
            changes.publish(RpcMethod::BotsList);
        }
        assert!(matches!(receiver.try_recv(), Err(TryRecvError::Lagged(_))));
    }

    #[test]
    fn streamed_deltas_do_not_invalidate_reads() {
        let changes = Changes::default();
        let mut receiver = changes.subscribe();
        for kind in [
            "ai_delta",
            "ai_tool",
            "ai_screen",
            "chat_tree",
            "chat_react",
        ] {
            changes.event(kind);
        }
        changes.publish(RpcMethod::Unspecified);
        changes.publish(RpcMethod::ImageUpload);
        changes.publish(RpcMethod::TelemetryReport);
        changes.publish(RpcMethod::ChatReact);
        assert_eq!(receiver.try_recv(), Err(TryRecvError::Empty));
        // Reading a chat changes nothing in the list.
        changes.event("chat_read");
        assert_eq!(receiver.try_recv(), Ok(RpcMethod::InboxGet));
        changes.event("job_state");
        assert_eq!(receiver.try_recv(), Ok(RpcMethod::JobsList));
        assert_eq!(receiver.try_recv(), Ok(RpcMethod::JobGet));
        assert_eq!(receiver.try_recv(), Err(TryRecvError::Empty));
    }
}
