import { useRef, useState, type ReactNode } from "react";

import {
  Button,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
} from "../../ui";
import { PlainText } from "../chat/PlainText";
import { AccountForm } from "../people/AccountForms";
import { canManage, MemberAccess, roles } from "../people/MemberAccess";
import type { PeopleApi } from "../people/types";
import { ConnectionDialog } from "./ConnectionDialog";

export const MEMBERS_ID = "members";

/** Keep both the selected account and the one-use invitation off the URL. */
export function MembersPage({
  api,
  notice,
}: {
  readonly api: PeopleApi | null;
  readonly notice: ReactNode;
}) {
  const [detail, setDetail] = useState<"invite" | { id: string } | null>(null);
  const returnFocus = useRef<HTMLButtonElement>(null);
  const close = () => {
    // An action can finish after its dialog was dismissed and another opened.
    setDetail((current) => (current === detail ? null : current));
  };
  const me = api?.accounts.me;
  const others = api?.accounts.members.filter(({ id }) => id !== me?.id);
  const member =
    typeof detail === "object" && detail !== null
      ? others?.find(({ id }) => id === detail.id)
      : undefined;
  return (
    <SettingsPage
      title="Members"
      description="Manage who can use this server. Each member has a private workspace."
      action={
        api === null ? null : (
          <Button
            size="sm"
            disabled={api.busy}
            aria-haspopup="dialog"
            onClick={(event) => {
              returnFocus.current = event.currentTarget;
              setDetail("invite");
            }}
          >
            Invite member
          </Button>
        )
      }
    >
      <SettingsSection id={MEMBERS_ID} busy={api === null && !notice}>
        <SettingsGroup layout="list">
          {detail === null ? notice : null}
          {others === undefined ? (
            notice ? null : (
              <p role="status">Loading members…</p>
            )
          ) : others.length === 0 ? (
            <p className="text-muted-foreground">No other members yet.</p>
          ) : (
            others.map((user) => (
              <SettingsRow
                key={user.id}
                label={
                  <bdi>
                    <PlainText text={user.name} strict />
                  </bdi>
                }
                description={
                  <span className="wrap-anywhere">
                    @{user.username} · {roles[user.role]}
                    {user.suspended ? (
                      <span className="text-warning"> · Suspended</span>
                    ) : null}
                  </span>
                }
                control={
                  me !== undefined && canManage(me, user) ? (
                    <Button
                      variant="secondary"
                      size="sm"
                      aria-label={`Manage @${user.username}`}
                      aria-haspopup="dialog"
                      onClick={(event) => {
                        returnFocus.current = event.currentTarget;
                        setDetail({ id: user.id });
                      }}
                    >
                      Manage
                    </Button>
                  ) : null
                }
              />
            ))
          )}
        </SettingsGroup>
        {detail !== null && api !== null ? (
          <ConnectionDialog
            title={detail === "invite" ? "Invite member" : "Member access"}
            description={
              detail === "invite"
                ? "Create a separate account on this server."
                : "Review this member’s role and access."
            }
            action={null}
            onClose={close}
            onEscape={undefined}
            returnFocus={returnFocus}
          >
            {notice}
            {detail === "invite" ? (
              <AccountForm mode="invite" api={api} done={close} />
            ) : member === undefined || !canManage(api.accounts.me, member) ? (
              <p>This member is no longer available.</p>
            ) : (
              <MemberAccess
                key={`${api.accounts.me.role}:${member.username}:${member.role}:${String(member.suspended)}`}
                member={member}
                api={api}
                done={close}
              />
            )}
          </ConnectionDialog>
        ) : null}
      </SettingsSection>
    </SettingsPage>
  );
}
