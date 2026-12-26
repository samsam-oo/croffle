import { useState } from "react";

import { Button } from "../../ui";
import { PersonHeading } from "./ProfileAvatar";
import type { AccountAction, PeopleApi, User } from "./types";

export const roles = { owner: "Owner", admin: "Admin", member: "Member" };

interface Choice {
  readonly label: string;
  readonly detail: string;
  readonly action: AccountAction;
}

/** Never show controls for a peer admin, the owner or yourself. */
function choices(me: User, member: User): Choice[] {
  if (
    me.id === member.id ||
    me.role === "member" ||
    member.role === "owner" ||
    (me.role === "admin" && member.role === "admin")
  )
    return [];
  const user = member.id;
  const admin = member.role === "admin";
  const options: Choice[] = [];
  if (me.role === "owner" && (admin || !member.suspended)) {
    options.push({
      label: admin ? "Make member" : "Make admin",
      detail: admin
        ? "They’ll no longer be able to invite or suspend members."
        : "They’ll be able to invite and suspend members.",
      action: { op: "role", user, role: admin ? "member" : "admin" },
    });
  }
  options.push({
    label: member.suspended ? "Restore access" : "Suspend account",
    detail: member.suspended
      ? "They’ll be able to use their account again."
      : "They’ll lose access on all devices until their account is restored.",
    action: { op: "suspend", user, suspended: !member.suspended },
  });
  if (me.role === "owner" && !member.suspended) {
    options.push({
      label: "Transfer ownership",
      detail:
        "They’ll own this server. You’ll become an admin. Only the new owner can transfer it back.",
      action: { op: "transfer", user },
    });
  }
  return options;
}

export function MemberAccess({
  api,
  member,
}: {
  readonly api: PeopleApi;
  readonly member: User;
}) {
  const [confirm, setConfirm] = useState("");
  const options = choices(api.accounts.me, member);
  const selected = options.find(({ label }) => label === confirm);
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
              variant="secondary"
              disabled={api.busy}
              onClick={() => {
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
          <p>{selected.detail}</p>
          {selected.action.op === "transfer" ||
          (selected.action.op === "role" &&
            selected.action.role === "admin") ? (
            <p className="text-sm text-muted-foreground">
              They must already have a paired device.
            </p>
          ) : null}
          <div className="flex flex-wrap gap-2">
            <Button
              variant="secondary"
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
                const close = () => {
                  setConfirm("");
                };
                api.account(selected.action).then(close, close);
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
