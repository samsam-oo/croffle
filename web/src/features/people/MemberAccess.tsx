import { useLayoutEffect, useRef, useState } from "react";

import { t, type PlainKey } from "../../i18n";
import { Button } from "../../ui";
import { PersonHeading } from "./ProfileAvatar";
import type { AccountAction, PeopleApi, User } from "./types";

/** The names of the roles, in the language of the moment they are read. */
export const roles: Readonly<Record<User["role"], string>> = {
  get owner() {
    return t("people.role.owner");
  },
  get admin() {
    return t("people.role.admin");
  },
  get member() {
    return t("people.role.member");
  },
};

interface Choice {
  readonly label: PlainKey;
  readonly detail?: PlainKey;
  readonly action: AccountAction;
}

/** Never show controls for a peer admin, the owner or yourself. */
export function canManage(me: User, member: User): boolean {
  return (
    me.id !== member.id &&
    member.role !== "owner" &&
    (me.role === "owner" || (me.role === "admin" && member.role === "member"))
  );
}

function choices(me: User, member: User): Choice[] {
  const user = member.id;
  const admin = member.role === "admin";
  const options: Choice[] = [];
  if (me.role === "owner" && (admin || !member.suspended)) {
    options.push({
      label: admin ? "people.access.makeMember" : "people.access.makeAdmin",
      action: { op: "role", user, role: admin ? "member" : "admin" },
    });
  }
  options.push({
    label: member.suspended ? "people.access.restore" : "people.access.suspend",
    action: { op: "suspend", user, suspended: !member.suspended },
  });
  if (me.role === "owner" && !member.suspended) {
    options.push({
      label: "people.access.transfer",
      detail: "people.access.transferNote",
      action: { op: "transfer", user },
    });
  }
  return options;
}

export function MemberAccess({
  api,
  member,
  done,
}: {
  readonly api: PeopleApi;
  readonly member: User;
  readonly done: () => void;
}) {
  const [confirm, setConfirm] = useState<PlainKey | null>(null);
  const options = choices(api.accounts.me, member);
  const selected = options.find(({ label }) => label === confirm);
  const cancel = useRef<HTMLButtonElement>(null);
  const previous = useRef<HTMLButtonElement>(null);
  const [lastChoice, setLastChoice] = useState<PlainKey | null>(null);
  useLayoutEffect(() => {
    if (confirm !== null) cancel.current?.focus();
    else previous.current?.focus();
  }, [confirm]);
  return (
    <>
      <PersonHeading person={member} />
      <p className="text-center text-sm text-muted-foreground">
        {roles[member.role]}
        {member.suspended ? (
          <span className="text-warning">
            {" "}
            · {t("people.access.suspended")}
          </span>
        ) : null}
      </p>
      {selected === undefined ? (
        <div className="flex flex-wrap justify-center gap-2">
          {options.map(({ label }) => (
            <Button
              key={label}
              ref={label === lastChoice ? previous : undefined}
              variant="secondary"
              disabled={api.busy}
              onClick={() => {
                setLastChoice(label);
                setConfirm(label);
              }}
            >
              {t(label)}
            </Button>
          ))}
        </div>
      ) : (
        <div className="flex flex-col gap-3">
          <h3 className="font-semibold wrap-anywhere">
            {t(selected.label)} · @{member.username}
          </h3>
          {selected.detail === undefined ? null : <p>{t(selected.detail)}</p>}
          <div className="flex flex-wrap gap-2">
            <Button
              ref={cancel}
              variant="secondary"
              disabled={api.busy}
              onClick={() => {
                setConfirm(null);
              }}
            >
              {t("people.cancel")}
            </Button>
            <Button
              variant="destructive"
              disabled={api.busy}
              onClick={() => {
                api.account(selected.action).then(done, () => {
                  setConfirm(null);
                });
              }}
            >
              {t(selected.label)}
            </Button>
          </div>
        </div>
      )}
    </>
  );
}
