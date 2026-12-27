import { ChevronLeft, ChevronRight, Search, UserPlus } from "lucide-react";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";

import { Button, cn, Input } from "../../ui";
import type { Bot } from "../connection";
import { searchKey } from "../roster/TreeDialogModel";
import { AccountForm } from "./AccountForms";
import { ContactDetail } from "./ContactDetail";
import { PersonRow } from "./ProfileAvatar";
import type { Contact, PeopleApi } from "./types";

interface Props {
  readonly api: PeopleApi;
  readonly bots: readonly Bot[];
  readonly navigation: ReactNode;
  readonly notices: ReactNode;
  readonly destination: Destination;
  readonly show: Show;
  readonly onPair: (input: string) => void;
}

const titles = {
  home: "Friends",
  profile: "Edit profile",
  request: "Add friend",
  outgoing: "Sent requests",
  blocked: "Blocked",
};
export type Destination = keyof typeof titles | { contact: string };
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
        show({ contact: person.id });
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
          className="
            rounded-xl pl-10
            max-lg:text-lg
          "
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
          }}
        />
      </div>
      {!key ? (
        <section className="flex flex-col gap-1">
          <h3
            className="
              text-sm font-medium text-muted-foreground
              max-lg:text-base
            "
          >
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
          <h3
            className="
              flex items-center gap-2 text-sm font-medium
              max-lg:text-base
            "
          >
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
                  max-lg:flex-wrap
                  sm:pl-0
                "
              >
                <Button
                  size="sm"
                  className="
                    text-sm
                    max-lg:text-base
                  "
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
                  className="
                    text-sm
                    max-lg:text-base
                  "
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
        <h3
          className="
            text-sm font-medium text-muted-foreground
            max-lg:text-base
          "
        >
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
            <p
              className="
                font-medium
                max-lg:text-lg
              "
            >
              {key ? "No matching friends" : "No friends yet"}
            </p>
            {key ? (
              <Button
                variant="ghost"
                className="max-lg:text-base"
                onClick={() => {
                  setQuery("");
                }}
              >
                Clear search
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
                className="
                  rounded-full text-sm
                  max-lg:text-base
                "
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
  readonly page: Exclude<Destination, "home">;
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
    return <AccountForm mode={page} api={api} onPair={onPair} done={home} />;
  }
  const contact = api.contacts.find(({ id }) => id === page.contact);
  if (!contact) return <p>This contact is no longer available.</p>;
  return (
    <ContactDetail
      key={`${contact.id}:${contact.relation}`}
      api={api}
      bots={bots}
      contact={contact}
      done={home}
    />
  );
}

export function Contacts({
  api,
  bots,
  navigation,
  notices,
  onPair,
  destination,
  show,
}: Props) {
  const [query, setQuery] = useState("");
  const heading = useRef<HTMLHeadingElement>(null);
  const title =
    typeof destination === "string" ? titles[destination] : "Contact";
  useLayoutEffect(() => {
    heading.current?.focus();
  }, [destination]);
  return (
    <div key={title} className="flex min-w-0 flex-col gap-4">
      <header
        className={cn(
          `
            flex items-center
            max-lg:-mx-4
            lg:min-h-12 lg:gap-2
          `,
          destination === "home" ? "max-lg:tab-header" : "max-lg:pane-header",
        )}
      >
        {destination === "home" ? (
          navigation
        ) : (
          <Button
            variant="ghost"
            size="icon"
            aria-label="Back to Friends"
            className="max-lg:pane-back"
            onClick={() => {
              show("home");
            }}
          >
            <ChevronLeft aria-hidden="true" className="size-5" />
          </Button>
        )}
        <h2
          tabIndex={-1}
          ref={heading}
          className={cn(
            `
              min-w-0 flex-1 text-xl font-semibold
              focus:outline-none
            `,
            destination === "home"
              ? "max-lg:text-2xl max-lg:tracking-tight"
              : "max-lg:text-lg",
          )}
        >
          {title}
        </h2>
        {destination === "home" ? (
          <Button
            size="sm"
            className="
              rounded-full px-2 text-sm
              max-lg:text-base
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
      {destination === "home" ? (
        <Directory api={api} show={show} query={query} setQuery={setQuery} />
      ) : (
        <Detail
          page={destination}
          show={show}
          api={api}
          bots={bots}
          onPair={onPair}
        />
      )}
    </div>
  );
}
