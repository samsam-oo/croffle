import {
  ChevronLeft,
  Globe,
  MailPlus,
  MessageCircle,
  UserPlus,
  Users,
} from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { Badge, Button } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot } from "../connection";
import { AccountForm } from "./AccountForms";
import { ContactDetail } from "./ContactDetail";
import { MemberAccess, roles } from "./MemberAccess";
import { PersonRow } from "./ProfileAvatar";
import { botNames, ShareBots } from "./ShareBots";
import type { Contact, PeopleApi } from "./types";

interface Props {
  readonly api: PeopleApi;
  readonly bots: readonly Bot[];
  readonly onBot: (id: number) => void;
  readonly onExternal: () => void;
  readonly onPair: (input: string) => void;
}

const sections = {
  incoming: "Friend requests",
  friend: "Friends",
  outgoing: "Sent requests",
  blocked: "Blocked",
};
const titles = {
  profile: "Edit profile",
  request: "Add friend",
  invite: "Invite member",
  members: "Members",
};
type Page =
  | "home"
  | keyof typeof titles
  | { member: string }
  | { contact: string; sharing: boolean };

function Directory({
  api,
  bots,
  show,
  onBot,
  onExternal,
}: Omit<Props, "onPair"> & { readonly show: (page: Page) => void }) {
  const { me, can_invite } = api.accounts;
  const groups = new Map<Contact["relation"], Contact[]>();
  for (const contact of api.contacts) {
    const group = groups.get(contact.relation);
    if (group) group.push(contact);
    else groups.set(contact.relation, [contact]);
  }
  const labels = botNames(bots);
  return (
    <>
      <div className="flex flex-col gap-3">
        <PersonRow
          person={me}
          onClick={() => {
            show("profile");
          }}
        >
          <span className="flex flex-col items-end gap-1">
            <Badge variant="secondary">{roles[me.role]}</Badge>
            <span className="text-xs text-muted-foreground">Edit profile</span>
          </span>
        </PersonRow>
        <div className="flex flex-wrap gap-2">
          <Button
            onClick={() => {
              show("request");
            }}
          >
            <UserPlus aria-hidden="true" className="size-4" /> Add friend
          </Button>
          {can_invite ? (
            <Button
              variant="secondary"
              onClick={() => {
                show("invite");
              }}
            >
              <MailPlus aria-hidden="true" className="size-4" /> Invite member
            </Button>
          ) : null}
          {me.role !== "member" ? (
            <Button
              variant="ghost"
              onClick={() => {
                show("members");
              }}
            >
              <Users aria-hidden="true" className="size-4" /> Members
            </Button>
          ) : null}
        </div>
      </div>
      {groups.size === 0 ? (
        <p className="px-2 text-sm text-muted-foreground">
          Add a friend by @username to chat or share a bot.
        </p>
      ) : null}
      {(["incoming", "friend", "outgoing", "blocked"] as const).map(
        (section) => {
          const contacts = groups.get(section);
          if (!contacts) return null;
          return (
            <section key={section} className="flex flex-col gap-1">
              <h3 className="px-2 font-semibold">{sections[section]}</h3>
              {contacts.map((person) => (
                <PersonRow
                  key={person.id}
                  person={person}
                  onClick={() => {
                    show({ contact: person.id, sharing: false });
                  }}
                >
                  {section === "incoming" ? (
                    <Badge>Review</Badge>
                  ) : person.bots.length > 0 ? (
                    <Badge variant="secondary">
                      {person.bots.length}{" "}
                      {person.bots.length === 1 ? "bot" : "bots"}
                    </Badge>
                  ) : null}
                </PersonRow>
              ))}
            </section>
          );
        },
      )}
      <section className="flex flex-col gap-1">
        <h3 className="px-2 font-semibold">Your bots</h3>
        {bots.length === 0 ? (
          <p className="px-2 text-sm text-muted-foreground">No bots yet.</p>
        ) : null}
        {bots.map(({ id, name }) => (
          <Button
            key={id}
            variant="ghost"
            className="
              w-full gap-3 rounded-xl px-2 py-2 text-left text-foreground
            "
            onClick={() => {
              onBot(id);
            }}
          >
            <BotAvatar name={name} size="lg" />
            <bdi className="min-w-0 flex-1 truncate text-base">
              {labels.get(id)}
            </bdi>
            <MessageCircle
              aria-hidden="true"
              className="size-4 text-muted-foreground"
            />
          </Button>
        ))}
      </section>
      <Button variant="ghost" className="self-start" onClick={onExternal}>
        <Globe aria-hidden="true" className="size-4" /> Other engines
      </Button>
    </>
  );
}

function Detail({
  page,
  show,
  api,
  bots,
  onPair,
}: Pick<Props, "api" | "bots" | "onPair"> & {
  readonly page: Exclude<Page, "home">;
  readonly show: (page: Page) => void;
}) {
  const { me, members } = api.accounts;
  const home = () => {
    show("home");
  };
  if (typeof page === "string") {
    if (page === "members") {
      const others = members.filter(({ id }) => id !== me.id);
      return others.length === 0 ? (
        <p className="text-muted-foreground">No other members yet.</p>
      ) : (
        <div className="flex flex-col gap-1">
          {others.map((member) => (
            <PersonRow
              key={member.id}
              person={member}
              onClick={() => {
                show({ member: member.id });
              }}
            >
              <Badge variant={member.suspended ? "warning" : "secondary"}>
                {member.suspended ? "Suspended" : roles[member.role]}
              </Badge>
            </PersonRow>
          ))}
        </div>
      );
    }
    return <AccountForm mode={page} api={api} onPair={onPair} done={home} />;
  }
  if ("member" in page) {
    const member = members.find(({ id }) => id === page.member);
    return member ? (
      <MemberAccess
        key={`${me.role}:${member.username}:${member.role}:${String(member.suspended)}`}
        member={member}
        api={api}
      />
    ) : (
      <p>This member is no longer available.</p>
    );
  }
  const contact = api.contacts.find(({ id }) => id === page.contact);
  if (!contact) return <p>This contact is no longer available.</p>;
  if (page.sharing && contact.relation === "friend") {
    return (
      <ShareBots
        api={api}
        bots={bots}
        contact={contact}
        done={() => {
          show({ contact: contact.id, sharing: false });
        }}
      />
    );
  }
  return (
    <ContactDetail
      key={contact.relation}
      api={api}
      bots={bots}
      contact={contact}
      done={home}
      share={() => {
        show({ contact: contact.id, sharing: true });
      }}
    />
  );
}

export function Contacts({ api, bots, onBot, onExternal, onPair }: Props) {
  const [page, show] = useState<Page>("home");
  const heading = useRef<HTMLHeadingElement>(null);
  const member = typeof page === "object" && "member" in page;
  const friend = typeof page === "object" && "contact" in page ? page : null;
  const back = member ? "members" : friend?.sharing ? "contact" : "contacts";
  const title =
    typeof page === "string"
      ? page === "home"
        ? "People"
        : titles[page]
      : member
        ? "Member access"
        : friend?.sharing
          ? "Share bots"
          : "Contact";
  useLayoutEffect(() => {
    heading.current?.focus();
  }, [page]);
  return (
    <div key={title} className="flex min-w-0 flex-col gap-5">
      {page === "home" ? (
        <Directory
          api={api}
          bots={bots}
          onBot={onBot}
          onExternal={onExternal}
          show={show}
        />
      ) : (
        <>
          <div className="flex items-center gap-2">
            <Button
              variant="ghost"
              size="icon"
              aria-label={`Back to ${back}`}
              onClick={() => {
                if (member) show("members");
                else if (friend?.sharing)
                  show({ contact: friend.contact, sharing: false });
                else show("home");
              }}
            >
              <ChevronLeft aria-hidden="true" className="size-5" />
            </Button>
            <h2 tabIndex={-1} ref={heading} className="text-lg font-semibold">
              {title}
            </h2>
          </div>
          <Detail
            page={page}
            show={show}
            api={api}
            bots={bots}
            onPair={onPair}
          />
        </>
      )}
    </div>
  );
}
