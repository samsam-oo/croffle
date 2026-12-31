import { useRef, useState, type ReactNode } from "react";

import { useT } from "../../i18n";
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
  const t = useT();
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
      title={t("settings.page.members")}
      description={t("people.members.description")}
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
          {t("settings.members.invite")}
        </Button>
      }
    >
      <SettingsSection id={MEMBERS_ID}>
        <SettingsGroup>
          {detail === null ? notice : null}
          {others.length === 0 ? (
            <p className="text-muted-foreground">
              {t("settings.members.empty")}
            </p>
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
                      <span className="text-warning">
                        {` · ${t("settings.members.suspended")}`}
                      </span>
                    ) : null}
                  </span>
                }
                control={
                  canManage(me, user) ? (
                    <Button
                      variant="secondary"
                      size="sm"
                      disabled={api.busy}
                      aria-label={t("settings.members.manageOf", {
                        user: `@${user.username}`,
                      })}
                      aria-haspopup="dialog"
                      onClick={(event) => {
                        returnFocus.current = event.currentTarget;
                        setDetail({ id: user.id });
                      }}
                    >
                      {t("settings.members.manage")}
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
              title={t(
                inviting
                  ? "settings.members.invite"
                  : "settings.members.access",
              )}
              description={t(
                inviting
                  ? "settings.members.invite.hint"
                  : "settings.members.access.hint",
              )}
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
                <p>{t("settings.members.gone")}</p>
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
