import { Check, ChevronLeft, Search, UserPlus } from "lucide-react";
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  cn,
  Dialog,
  DialogTrigger,
  LiveSearchInput,
  type MenuEvent,
} from "../../ui";
import type { Bot } from "../connection";
import { searchKey } from "../roster/TreeDialogModel";
import { friendFragment, handle } from "./address";
import { FriendAddress, FriendRequest } from "./FriendAddress";
import { AccountForm } from "./AccountForms";
import { useContactMenu } from "./ContactActions";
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
  home: "people.friends",
  profile: "people.profile.edit",
  outgoing: "people.requests.sent",
  blocked: "people.blocked",
} as const satisfies Readonly<Record<string, PlainKey>>;
export type Destination = keyof typeof titles | { contact: string };
type Show = (page: Destination) => void;
type OpenMenu = (event: MenuEvent, person: Contact) => void;

function DirectorySection({
  title,
  children,
}: {
  readonly title: ReactNode;
  readonly children: ReactNode;
}) {
  return (
    <section>
      <h3
        className="
          mb-1 flex min-h-6 items-center gap-3 text-sm font-medium
          text-muted-foreground
          after:flex-1 after:border-t after:border-border
          max-lg:text-base
        "
      >
        {title}
      </h3>
      {children}
    </section>
  );
}

function ContactRow({
  person,
  show,
  onMenu,
  address = true,
  children,
}: {
  readonly person: Contact;
  readonly show: Show;
  readonly onMenu: OpenMenu;
  readonly address?: boolean;
  readonly children?: ReactNode;
}) {
  return (
    <div
      className={cn(
        `
          relative
          after:pointer-events-none after:absolute after:right-0 after:bottom-0
          after:left-10 after:ml-3 after:border-t after:border-border/50
          last:after:hidden
        `,
        children &&
          `
            grid gap-1
            max-lg:not-last:pb-3
            lg:flex lg:items-center lg:gap-3
          `,
      )}
    >
      <PersonRow
        person={person}
        showAddress={address}
        desktopActions={person.relation === "incoming"}
        onClick={() => {
          show({ contact: person.id });
        }}
        onMenu={(event) => {
          onMenu(event, person);
        }}
      />
      {children}
    </div>
  );
}

function Directory({
  api,
  domain,
  show,
  onMenu,
  query,
  setQuery,
}: Pick<Props, "api" | "domain"> & {
  readonly show: Show;
  readonly onMenu: OpenMenu;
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
    <div className="flex min-w-0 flex-col gap-4">
      <div className="relative flex items-center">
        <Search
          aria-hidden="true"
          className="
            pointer-events-none absolute left-3 size-4 text-muted-foreground
          "
        />
        <LiveSearchInput
          aria-label={t("people.friends.search")}
          placeholder={t("people.friends.search")}
          className="rounded-xl pl-10"
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
          }}
        />
      </div>
      {!key ? (
        <DirectorySection title={t("people.profile")}>
          <PersonRow
            profile
            person={api.accounts.me}
            domain={domain}
            onClick={() => {
              show("profile");
            }}
            trailing={
              domain ? (
                <FriendAddress me={api.accounts.me} domain={domain} />
              ) : null
            }
          />
        </DirectorySection>
      ) : null}
      {!key && incoming.length > 0 ? (
        <DirectorySection
          title={
            <span>
              {t("people.requests")} <span aria-hidden="true">·</span>{" "}
              <span>{incoming.length}</span>
            </span>
          }
        >
          {incoming.map((person) => (
            <ContactRow
              key={person.id}
              person={person}
              show={show}
              onMenu={onMenu}
            >
              <div
                role="group"
                aria-label={t("people.requests.from", {
                  person: handle(person.username),
                })}
                className="grid shrink-0 grid-cols-2 gap-2"
              >
                <Button
                  size="sm"
                  className="
                    rounded-full px-4 text-sm
                    max-lg:text-base
                  "
                  disabled={api.busy}
                  onClick={() => {
                    respond(person.id, "accept");
                  }}
                >
                  {t("people.accept")}
                </Button>
                <Button
                  size="sm"
                  variant="secondary"
                  className="
                    rounded-full px-4 text-sm
                    max-lg:text-base
                  "
                  disabled={api.busy}
                  onClick={() => {
                    respond(person.id, "reject");
                  }}
                >
                  {t("people.decline")}
                </Button>
              </div>
            </ContactRow>
          ))}
        </DirectorySection>
      ) : null}
      {friends.length > 0 ? (
        <DirectorySection
          title={
            <>
              {t("people.friends")} · {friends.length}
            </>
          }
        >
          {friends.map((person) => (
            <ContactRow
              key={person.id}
              person={person}
              show={show}
              onMenu={onMenu}
              address={
                !!key ||
                !person.username.includes("@") ||
                repeated.has(person.name)
              }
            />
          ))}
        </DirectorySection>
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
            {t(key ? "people.friends.noMatch" : "people.friends.none")}
          </p>
          {key ? (
            <Button
              variant="ghost"
              className="max-lg:text-base"
              onClick={() => {
                setQuery("");
              }}
            >
              {t("people.friends.clearSearch")}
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
                {t(titles[relation])} · {counts[relation]}
              </Button>
            ) : null,
          )}
        </div>
      ) : null}
    </div>
  );
}

function Detail({
  page,
  show,
  onMenu,
  api,
  domain,
  bots,
  onPair,
}: Pick<Props, "api" | "bots" | "onPair" | "domain"> & {
  readonly page: Exclude<Destination, "home">;
  readonly show: Show;
  readonly onMenu: OpenMenu;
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
        {t(
          page === "outgoing"
            ? "people.requests.sentNone"
            : "people.blocked.none",
        )}
      </p>
    ) : (
      <div>
        {contacts.map((person) => (
          <ContactRow
            key={person.id}
            person={person}
            show={show}
            onMenu={onMenu}
          />
        ))}
      </div>
    );
  }
  if (page === "profile")
    return (
      <AccountForm domain={domain} api={api} onPair={onPair} done={home} />
    );
  const contact = api.contacts.find(({ id }) => id === page.contact);
  if (!contact) return <p>{t("people.contact.gone")}</p>;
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
  const { open: openMenu, overlays } = useContactMenu(api, (contact) => {
    show({ contact });
  });
  const heading = useRef<HTMLHeadingElement>(null);
  const title =
    typeof destination === "string" ? titles[destination] : "people.contact";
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
    if (request === null) heading.current?.focus({ preventScroll: true });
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
          destination === "home"
            ? "max-lg:tab-header max-lg:pr-4"
            : "max-lg:pane-header",
        )}
      >
        {destination === "home" ? (
          navigation
        ) : (
          <Button
            variant="ghost"
            size="icon"
            aria-label={t("people.friends.back")}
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
          {t(title)}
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
                <UserPlus aria-hidden="true" className="size-4" />{" "}
                {t("people.add")}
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
          {t("people.requests.queued", { address: queued })}
        </p>
      ) : null}
      {destination === "home" ? (
        <Directory
          api={api}
          domain={domain}
          show={show}
          onMenu={openMenu}
          query={query}
          setQuery={setQuery}
        />
      ) : (
        <Detail
          page={destination}
          show={show}
          onMenu={openMenu}
          api={api}
          domain={domain}
          bots={bots}
          onPair={onPair}
        />
      )}
      {overlays}
    </div>
  );
}
