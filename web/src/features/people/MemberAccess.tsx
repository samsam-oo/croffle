import { useLayoutEffect, useRef, useState } from "react";

import { Button } from "../../ui";
import { PersonHeading } from "./ProfileAvatar";
import type { AccountAction, PeopleApi, User } from "./types";

export const roles = { owner: "Owner", admin: "Admin", member: "Member" };

interface Choice {
  readonly label: string;
  readonly detail?: string;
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
      label: admin ? "Make member" : "Make admin",
      action: { op: "role", user, role: admin ? "member" : "admin" },
    });
  }
  options.push({
    label: member.suspended ? "Restore access" : "Suspend account",
    action: { op: "suspend", user, suspended: !member.suspended },
  });
  if (me.role === "owner" && !member.suspended) {
    options.push({
      label: "Transfer ownership",
      detail: "Only the new owner can transfer it back.",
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
  const [confirm, setConfirm] = useState("");
  const options = choices(api.accounts.me, member);
  const selected = options.find(({ label }) => label === confirm);
  const cancel = useRef<HTMLButtonElement>(null);
  const previous = useRef<HTMLButtonElement>(null);
  const [lastChoice, setLastChoice] = useState("");
  useLayoutEffect(() => {
    if (confirm !== "") cancel.current?.focus();
    else previous.current?.focus();
  }, [confirm]);
  return (
    <>
      <PersonHeading person={member} />
      <p className="text-center text-sm text-muted-foreground">
        {roles[member.role]}
        {member.suspended ? (
          <span className="text-warning"> · Suspended</span>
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
              {label}
            </Button>
          ))}
        </div>
      ) : (
        <div className="flex flex-col gap-3">
          <h3 className="font-semibold wrap-anywhere">
            {selected.label} · @{member.username}
          </h3>
          {selected.detail === undefined ? null : <p>{selected.detail}</p>}
          <div className="flex flex-wrap gap-2">
            <Button
              ref={cancel}
              variant="secondary"
              disabled={api.busy}
              onClick={() => {
                setConfirm("");
              }}
            >
              Cancel
            </Button>
            <Button
              variant="destructive"
              disabled={api.busy}
              onClick={() => {
                api.account(selected.action).then(done, () => {
                  setConfirm("");
                });
              }}
            >
              {selected.label}
            </Button>
          </div>
        </div>
      )}
    </>
  );
}
