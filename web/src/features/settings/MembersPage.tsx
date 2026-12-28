import { useRef, useState, type ReactNode } from "react";

import {
  Button,
  DialogExit,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
} from "../../ui";
import { PlainText } from "../chat/PlainText";
import { PairingLink } from "../people/AccountForms";
import { canManage, MemberAccess, roles } from "../people/MemberAccess";
import type { PeopleApi } from "../people/types";
import { ConnectionDialog } from "./ConnectionDialog";

export const MEMBERS_ID = "members";

/** Keep both the selected account and the one-use invitation off the URL. */
export function MembersPage({
  api,
  notice,
}: {
  readonly api: PeopleApi;
  readonly notice: ReactNode;
}) {
  const [detail, setDetail] = useState<
    { token: string | null } | { id: string } | null
  >(null);
  const returnFocus = useRef<HTMLButtonElement>(null);
  const close = () => {
    // An action can finish after its dialog was dismissed and another opened.
    setDetail((current) => (current === detail ? null : current));
  };
  const { me, members } = api.accounts;
  const others = members.filter(({ id }) => id !== me.id);
  const member =
    detail !== null && "id" in detail
      ? others.find(({ id }) => id === detail.id)
      : undefined;
  const inviting = detail !== null && "token" in detail;
  async function invite() {
    try {
      const { token } = await api.account({ op: "invite" });
      if (token !== undefined) setDetail({ token });
    } catch {
      // The page displays the directory error.
    }
  }
  return (
    <SettingsPage
      title="Members"
      description="Each member has a private workspace."
      action={
        <Button
          size="sm"
          disabled={api.busy}
          aria-haspopup="dialog"
          onClick={(event) => {
            returnFocus.current = event.currentTarget;
            void invite();
          }}
        >
          Invite member
        </Button>
      }
    >
      <SettingsSection id={MEMBERS_ID}>
        <SettingsGroup layout="list">
          {detail === null ? notice : null}
          {others.length === 0 ? (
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
                  canManage(me, user) ? (
                    <Button
                      variant="secondary"
                      size="sm"
                      disabled={api.busy}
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
        <DialogExit>
          {detail !== null ? (
            <ConnectionDialog
              instant={inviting}
              title={inviting ? "Invite member" : "Member access"}
              description={
                inviting
                  ? "Share a one-use link to join this server."
                  : "Review this member’s role and access."
              }
              action={null}
              onClose={close}
              onEscape={undefined}
              returnFocus={returnFocus}
            >
              {notice}
              {inviting ? (
                <PairingLink
                  token={detail.token}
                  username={null}
                  expire={() => {
                    setDetail({ token: null });
                  }}
                  close={close}
                />
              ) : member === undefined || !canManage(me, member) ? (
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
        </DialogExit>
      </SettingsSection>
    </SettingsPage>
  );
}
