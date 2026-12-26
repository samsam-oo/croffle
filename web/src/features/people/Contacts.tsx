import {
  ChevronLeft,
  ChevronRight,
  Link2,
  Search,
  UserPlus,
} from "lucide-react";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";

import { Button, Input } from "../../ui";
import type { Bot } from "../connection";
import { searchKey } from "../roster/TreeDialogModel";
import { AccountForm } from "./AccountForms";
import { ContactDetail } from "./ContactDetail";
import { PersonRow } from "./ProfileAvatar";
import { ShareBots } from "./ShareBots";
import type { Contact, PeopleApi } from "./types";

interface Props {
  readonly api: PeopleApi;
  readonly bots: readonly Bot[];
  readonly navigation: ReactNode;
  readonly notices: ReactNode;
  readonly contact: string | null;
  readonly onPair: (input: string) => void;
}

const titles = {
  home: "Friends",
  profile: "Edit profile",
  request: "Add friend",
  invite: "Invite by link",
  outgoing: "Sent requests",
  blocked: "Blocked",
};
type Page = keyof typeof titles | { contact: string; sharing: boolean };
type Destination = Page | "directInvite";
type Show = (page: Destination) => void;

function ContactRow({
  person,
  show,
}: {
  readonly person: Contact;
  readonly show: Show;
}) {
  return (
    <PersonRow
      person={person}
      onClick={() => {
        show({ contact: person.id, sharing: false });
      }}
    >
      <ChevronRight
        aria-hidden="true"
        className="size-4 shrink-0 text-muted-foreground"
      />
    </PersonRow>
  );
}

function Directory({
  api,
  show,
  query,
  setQuery,
}: Pick<Props, "api"> & {
  readonly show: Show;
  readonly query: string;
  readonly setQuery: (query: string) => void;
}) {
  const key = searchKey(query);
  const friends: Contact[] = [];
  const incoming: Contact[] = [];
  const counts = { outgoing: 0, blocked: 0 };
  for (const person of api.contacts) {
    if (person.relation === "friend") {
      if (!key || searchKey(`${person.name} @${person.username}`).includes(key))
        friends.push(person);
    } else if (person.relation === "incoming") incoming.push(person);
    else counts[person.relation]++;
  }
  function respond(user: string, op: "accept" | "reject") {
    // The workspace announces refusals and keeps the request available.
    api.social({ op, user }).catch(() => undefined);
  }
  return (
    <>
      <div className="relative flex items-center">
        <Search
          aria-hidden="true"
          className="
            pointer-events-none absolute left-3 size-4 text-muted-foreground
          "
        />
        <Input
          type="search"
          aria-label="Search friends"
          placeholder="Search by name or @username"
          autoComplete="off"
          spellCheck={false}
          className="rounded-xl pl-10"
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
          }}
        />
      </div>
      {!key ? (
        <section className="flex flex-col gap-1">
          <h3 className="text-sm font-medium text-muted-foreground">
            My profile
          </h3>
          <PersonRow
            profile
            person={api.accounts.me}
            onClick={() => {
              show("profile");
            }}
          />
        </section>
      ) : null}
      {!key && incoming.length > 0 ? (
        <section className="flex flex-col gap-2">
          <h3 className="flex items-center gap-2 text-sm font-medium">
            Friend requests
            <span className="rounded-full bg-secondary px-2">
              {incoming.length}
            </span>
          </h3>
          {incoming.map((person) => (
            <div
              key={person.id}
              className="
                flex min-w-0 flex-col
                sm:flex-row sm:items-center sm:gap-4
              "
            >
              <div className="flex min-w-0 flex-1 flex-col">
                <ContactRow person={person} show={show} />
              </div>
              <div
                role="group"
                aria-label={`Request from @${person.username}`}
                className="
                  flex gap-2 pl-12
                  sm:pl-0
                "
              >
                <Button
                  size="sm"
                  className="text-sm"
                  disabled={api.busy}
                  onClick={() => {
                    respond(person.id, "accept");
                  }}
                >
                  Accept
                </Button>
                <Button
                  size="sm"
                  variant="secondary"
                  className="text-sm"
                  disabled={api.busy}
                  onClick={() => {
                    respond(person.id, "reject");
                  }}
                >
                  Decline
                </Button>
              </div>
            </div>
          ))}
        </section>
      ) : null}
      <section className="flex flex-col gap-1">
        <h3 className="text-sm font-medium text-muted-foreground">
          Friends · {friends.length}
        </h3>
        {friends.map((person) => (
          <ContactRow key={person.id} person={person} show={show} />
        ))}
        {friends.length === 0 ? (
          <div
            role="status"
            className="flex flex-col items-center gap-1 py-6 text-center"
          >
            <p className="font-medium">
              {key ? "No matching friends" : "No friends yet"}
            </p>
            <p className="text-sm text-muted-foreground">
              {key
                ? "Try another name or use Add friend to send a request."
                : incoming.length > 0
                  ? "Accept a request above to start chatting."
                  : api.accounts.can_invite
                    ? "Use Add friend for an existing @username, or invite someone new."
                    : "Choose Add friend to send a request by @username."}
            </p>
            {key ? (
              <Button
                variant="ghost"
                onClick={() => {
                  setQuery("");
                }}
              >
                Clear search
              </Button>
            ) : incoming.length === 0 && api.accounts.can_invite ? (
              <Button
                variant="ghost"
                className="text-foreground"
                onClick={() => {
                  show("directInvite");
                }}
              >
                <Link2 aria-hidden="true" className="size-4" /> Invite by link
              </Button>
            ) : null}
          </div>
        ) : null}
      </section>
      {!key && (counts.outgoing > 0 || counts.blocked > 0) ? (
        <div className="flex flex-wrap gap-2">
          {(["outgoing", "blocked"] as const).map((relation) =>
            counts[relation] > 0 ? (
              <Button
                key={relation}
                variant="secondary"
                size="sm"
                className="rounded-full text-sm"
                onClick={() => {
                  show(relation);
                }}
              >
                {titles[relation]} · {counts[relation]}
              </Button>
            ) : null,
          )}
        </div>
      ) : null}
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
  readonly show: Show;
}) {
  // A write can finish after Back has already opened another page.
  const mounted = useRef(false);
  useLayoutEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const home = () => {
    if (mounted.current) show("home");
  };
  if (page === "outgoing" || page === "blocked") {
    const contacts = api.contacts.filter(({ relation }) => relation === page);
    return contacts.length === 0 ? (
      <p className="text-muted-foreground">
        {page === "outgoing" ? "No pending requests." : "Nobody is blocked."}
      </p>
    ) : (
      <div className="flex flex-col gap-1">
        {contacts.map((person) => (
          <ContactRow key={person.id} person={person} show={show} />
        ))}
      </div>
    );
  }
  if (typeof page === "string") {
    if (page === "invite" && !api.accounts.can_invite)
      return <p role="alert">Only owners and admins can invite new members.</p>;
    return (
      <>
        <AccountForm
          mode={page}
          api={api}
          onPair={onPair}
          done={home}
          offerRequest={page === "invite"}
        />
        {page === "request" && api.accounts.can_invite ? (
          <div className="mt-4 flex flex-col items-start gap-2">
            <p className="font-medium">New to this server?</p>
            <p className="text-sm text-muted-foreground">
              Create a separate account for them first.
            </p>
            <Button
              variant="secondary"
              disabled={api.busy}
              onClick={() => {
                show("invite");
              }}
            >
              <Link2 aria-hidden="true" className="size-4" /> Invite by link
            </Button>
          </div>
        ) : null}
      </>
    );
  }
  const contact = api.contacts.find(({ id }) => id === page.contact);
  if (!contact) return <p>This contact is no longer available.</p>;
  if (page.sharing && contact.relation === "friend") {
    return (
      <ShareBots
        key={contact.id}
        api={api}
        bots={bots}
        contact={contact}
        done={() => {
          if (mounted.current) show({ contact: contact.id, sharing: false });
        }}
      />
    );
  }
  return (
    <ContactDetail
      key={`${contact.id}:${contact.relation}`}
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

export function Contacts({
  api,
  bots,
  navigation,
  notices,
  onPair,
  contact,
}: Props) {
  const [destination, show] = useState<Destination>(() =>
    contact === null ? "home" : { contact, sharing: false },
  );
  const page = destination === "directInvite" ? "invite" : destination;
  const [query, setQuery] = useState("");
  const heading = useRef<HTMLHeadingElement>(null);
  const sharing = typeof page === "object" && page.sharing;
  const title =
    typeof page === "string"
      ? titles[page]
      : sharing
        ? "Share my bots"
        : "Contact";
  useLayoutEffect(() => {
    heading.current?.focus();
  }, [page]);
  return (
    <div key={title} className="flex min-w-0 flex-col gap-4">
      <header className="flex min-h-12 items-center gap-2">
        {page === "home" ? (
          navigation
        ) : (
          <Button
            variant="ghost"
            size="icon"
            aria-label={
              sharing
                ? "Back to contact"
                : destination === "invite"
                  ? "Back to Add friend"
                  : "Back to Friends"
            }
            onClick={() => {
              if (sharing) show({ contact: page.contact, sharing: false });
              else show(destination === "invite" ? "request" : "home");
            }}
          >
            <ChevronLeft aria-hidden="true" className="size-5" />
          </Button>
        )}
        <h2
          tabIndex={-1}
          ref={heading}
          className="
            min-w-0 flex-1 text-xl font-semibold
            focus:outline-none
          "
        >
          {title}
        </h2>
        {page === "home" ? (
          <Button
            size="sm"
            className="
              rounded-full px-2 text-sm
              sm:px-3
            "
            onClick={() => {
              setQuery("");
              show("request");
            }}
          >
            <UserPlus aria-hidden="true" className="size-4" /> Add friend
          </Button>
        ) : null}
      </header>
      {notices}
      {page === "home" ? (
        <Directory api={api} show={show} query={query} setQuery={setQuery} />
      ) : (
        <Detail page={page} show={show} api={api} bots={bots} onPair={onPair} />
      )}
    </div>
  );
}
