import { useRef, useState, type ReactNode } from "react";

import { useT } from "../../i18n";
import {
  Button,
  DialogExit,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
  DetailPage,
} from "../../ui";
import { PlainText } from "../chat/PlainText";
import { canManage, MemberAccess, roles } from "../people/MemberAccess";
import { PairingDialog } from "../people/PairingDialog";
import type { PeopleApi } from "../people/types";
import { UsableLinks } from "./Links";

export const MEMBERS_ID = "members";

/** Keep both the selected account and the invitation off the URL. */
export function MembersPage({
  engineKey,
  api,
  online,
  notice,
}: {
  readonly engineKey: string;
  readonly api: PeopleApi;
  readonly online: boolean;
  readonly notice: ReactNode;
}) {
  const t = useT();
  const [detail, setDetail] = useState<"invite" | { id: string } | null>(null);
  const returnFocus = useRef<HTMLButtonElement>(null);
  const close = () => {
    // An action can finish after its dialog was dismissed and another opened.
    setDetail((current) => (current === detail ? null : current));
  };
  const { me, members } = api.accounts;
  const others = members.filter(({ id }) => id !== me.id);
  const member =
    typeof detail === "object" && detail !== null
      ? others.find(({ id }) => id === detail.id)
      : undefined;
  return (
    <SettingsPage
      title={t("settings.page.members")}
      action={
        <Button
          size="sm"
          disabled={api.busy}
          aria-haspopup="dialog"
          onClick={(event) => {
            returnFocus.current = event.currentTarget;
            setDetail("invite");
          }}
        >
          {t("people.invite")}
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
          {detail === null ? null : detail === "invite" ? (
            <PairingDialog
              api={api}
              op="invite"
              returnFocus={returnFocus}
              onClose={close}
            />
          ) : (
            <DetailPage
              local
              title={t("settings.members.access")}
              returnFocus={returnFocus}
              onClose={close}
            >
              {notice}
              {member === undefined || !canManage(me, member) ? (
                <p>{t("settings.members.gone")}</p>
              ) : (
                <MemberAccess
                  key={`${api.accounts.me.role}:${member.username}:${member.role}:${String(member.suspended)}`}
                  member={member}
                  api={api}
                  done={close}
                />
              )}
            </DetailPage>
          )}
        </DialogExit>
      </SettingsSection>
      <UsableLinks
        engineKey={engineKey}
        online={online}
        kind="invite"
        accounts={api.accounts}
      />
    </SettingsPage>
  );
}
