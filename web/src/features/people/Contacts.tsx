import {
  Check,
  ChevronLeft,
  ChevronRight,
  Search,
  UserPlus,
} from "lucide-react";
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { Button, cn, Dialog, DialogTrigger, LiveSearchInput } from "../../ui";
import type { Bot } from "../connection";
import { searchKey } from "../roster/TreeDialogModel";
import { friendFragment, handle } from "./address";
import { FriendAddress, FriendRequest } from "./FriendAddress";
import { AccountForm } from "./AccountForms";
import { ContactDetail } from "./ContactDetail";
import { PersonRow } from "./ProfileAvatar";
import { repeatedNames, type Contact, type PeopleApi } from "./types";

interface Props {
  readonly api: PeopleApi;
  readonly online: boolean;
  readonly domain: string | null | undefined;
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
  outgoing: "Sent requests",
  blocked: "Blocked",
};
export type Destination = keyof typeof titles | { contact: string };
type Show = (page: Destination) => void;

function ContactRow({
  person,
  show,
  address = true,
}: {
  readonly person: Contact;
  readonly show: Show;
  readonly address?: boolean;
}) {
  return (
    <PersonRow
      person={person}
      showAddress={address}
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
  domain,
  show,
  query,
  setQuery,
}: Pick<Props, "api" | "domain"> & {
  readonly show: Show;
  readonly query: string;
  readonly setQuery: (query: string) => void;
}) {
  const key = searchKey(query);
  const repeated = useMemo(() => repeatedNames(api.contacts), [api.contacts]);
  const friends: Contact[] = [];
  const incoming: Contact[] = [];
  const counts = { outgoing: 0, blocked: 0 };
  for (const person of api.contacts) {
    if (person.relation === "friend") {
      if (
        !key ||
        searchKey(`${person.name} ${handle(person.username)}`).includes(key)
      )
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
        <LiveSearchInput
          aria-label="Search friends"
          placeholder="Search friends"
          className="rounded-xl pl-10"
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
          <div className="flex items-center gap-3">
            <div className="flex min-w-0 flex-1 flex-col">
              <PersonRow
                profile
                person={api.accounts.me}
                domain={domain}
                onClick={() => {
                  show("profile");
                }}
              />
            </div>
            {domain ? (
              <FriendAddress me={api.accounts.me} domain={domain} />
            ) : null}
          </div>
        </section>
      ) : null}
      {!key && incoming.length > 0 ? (
        <section className="flex flex-col gap-2 border-t border-border pt-4">
          <h3
            className="
              flex items-center gap-2 text-sm font-medium text-muted-foreground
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
                aria-label={`Request from ${handle(person.username)}`}
                className="
                  flex gap-2
                  max-sm:pl-12
                "
              >
                <Button
                  size="sm"
                  className="
                    rounded-full px-4 text-sm
                    max-lg:text-base
                    max-sm:flex-1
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
                    rounded-full px-4 text-sm
                    max-lg:text-base
                    max-sm:flex-1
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
      {friends.length > 0 ? (
        <section
          className={cn(
            "flex flex-col gap-1",
            !key && "border-t border-border pt-4",
          )}
        >
          <h3
            className="
              text-sm font-medium text-muted-foreground
              max-lg:text-base
            "
          >
            Friends · {friends.length}
          </h3>
          {friends.map((person) => (
            <ContactRow
              key={person.id}
              person={person}
              show={show}
              address={
                !!key ||
                !person.username.includes("@") ||
                repeated.has(person.name)
              }
            />
          ))}
        </section>
      ) : key || incoming.length === 0 ? (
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
  domain,
  bots,
  onPair,
}: Pick<Props, "api" | "bots" | "onPair" | "domain"> & {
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
  if (page === "profile")
    return (
      <AccountForm domain={domain} api={api} onPair={onPair} done={home} />
    );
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
  online,
  domain,
  bots,
  navigation,
  notices,
  onPair,
  destination,
  show,
}: Props) {
  const [query, setQuery] = useState("");
  const [request, setRequest] = useState(() =>
    friendFragment(window.location.hash),
  );
  const [queued, setQueued] = useState<string | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const title =
    typeof destination === "string" ? titles[destination] : "Contact";
  useEffect(() => {
    if (queued === null) return;
    const timer = window.setTimeout(() => {
      setQueued(null);
    }, 5000);
    return () => {
      window.clearTimeout(timer);
    };
  }, [queued]);
  useLayoutEffect(() => {
    function consumeLink() {
      const address = friendFragment(window.location.hash);
      if (address !== null) {
        // Do not leave the address on unrelated pages or re-open it after Back.
        window.history.replaceState(
          window.history.state,
          "",
          window.location.pathname + window.location.search,
        );
      }
      return address;
    }
    function openLink() {
      const address = consumeLink();
      if (address === null) return;
      show("home");
      setRequest(address);
    }
    consumeLink();
    window.addEventListener("hashchange", openLink);
    return () => {
      window.removeEventListener("hashchange", openLink);
    };
  }, [show]);
  useLayoutEffect(() => {
    if (request === null) heading.current?.focus();
  }, [destination, request]);
  return (
    <div key={title} className="flex min-w-0 flex-col gap-3">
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
          <Dialog
            open={request !== null}
            onOpenChange={(open) => {
              setRequest(open ? "" : null);
              if (open) setQueued(null);
            }}
          >
            <DialogTrigger asChild>
              <Button size="sm" className="gap-2 rounded-full text-sm">
                <UserPlus aria-hidden="true" className="size-4" /> Add friend
              </Button>
            </DialogTrigger>
            {request !== null ? (
              <FriendRequest
                key={request}
                initial={request}
                domain={domain}
                api={api}
                online={online}
                close={() => {
                  setRequest(null);
                }}
                sent={(address) => {
                  setQuery("");
                  setRequest(null);
                  setQueued(address);
                }}
              />
            ) : null}
          </Dialog>
        ) : null}
      </header>
      {notices}
      {destination === "home" && queued !== null ? (
        <p
          role="status"
          className="flex items-center gap-2 text-sm wrap-anywhere"
        >
          <Check aria-hidden="true" className="size-4 shrink-0" />
          Request queued for {queued}
        </p>
      ) : null}
      {destination === "home" ? (
        <Directory
          api={api}
          domain={domain}
          show={show}
          query={query}
          setQuery={setQuery}
        />
      ) : (
        <Detail
          page={destination}
          show={show}
          api={api}
          domain={domain}
          bots={bots}
          onPair={onPair}
        />
      )}
    </div>
  );
}
