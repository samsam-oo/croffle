import {
  ChevronLeft,
  Ellipsis,
  Globe,
  MailPlus,
  Search,
  UserPlus,
  Users,
} from "lucide-react";
import {
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import {
  Button,
  Input,
  Tooltip,
  useQuickActions,
  type QuickAction,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot } from "../connection";
import { searchKey } from "../roster/TreeDialogModel";
import { AccountForm } from "./AccountForms";
import { ContactDetail } from "./ContactDetail";
import { MemberAccess, roles } from "./MemberAccess";
import { PersonRow } from "./ProfileAvatar";
import { botNames, ShareBots } from "./ShareBots";
import type { Contact, PeopleApi } from "./types";

interface Props {
  readonly api: PeopleApi;
  readonly bots: readonly Bot[];
  readonly navigation: ReactNode;
  readonly notices: ReactNode;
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

type Show = (page: Page) => void;

function DirectoryActions({
  api,
  show,
  onExternal,
}: Pick<Props, "api" | "onExternal"> & { readonly show: Show }) {
  const { open, menu } = useQuickActions();
  function actions() {
    const items: QuickAction[] = [];
    if (api.accounts.can_invite) {
      items.push({
        label: titles.invite,
        icon: MailPlus,
        onSelect: () => {
          show("invite");
        },
      });
    }
    if (api.accounts.me.role !== "member") {
      items.push({
        label: titles.members,
        icon: Users,
        onSelect: () => {
          show("members");
        },
      });
    }
    items.push({ label: "Other engines", icon: Globe, onSelect: onExternal });
    return items;
  }
  return (
    <div className="flex items-center gap-1">
      <Button
        variant="secondary"
        size="sm"
        className="
          rounded-full px-2 text-sm
          sm:px-3
        "
        onClick={() => {
          show("request");
        }}
      >
        <UserPlus aria-hidden="true" className="size-4" />
        {titles.request}
      </Button>
      <Tooltip label="More" align="end" placement="below">
        {(trigger) => (
          <Button
            {...trigger}
            variant="ghost"
            size="icon"
            aria-haspopup="menu"
            onClick={(event) => {
              open(event, actions);
            }}
          >
            <Ellipsis aria-hidden="true" className="size-5" />
          </Button>
        )}
      </Tooltip>
      {menu}
    </div>
  );
}

function Directory({
  api,
  bots,
  show,
  onBot,
  query,
  setQuery,
}: Pick<Props, "api" | "bots" | "onBot"> & {
  readonly show: Show;
  readonly query: string;
  readonly setQuery: (query: string) => void;
}) {
  const key = searchKey(query);
  const groups = new Map<Contact["relation"], Contact[]>();
  for (const contact of api.contacts) {
    if (key && !searchKey(`${contact.name} @${contact.username}`).includes(key))
      continue;
    const group = groups.get(contact.relation);
    if (group) group.push(contact);
    else groups.set(contact.relation, [contact]);
  }
  // Number equal names before filtering so a search never renames a bot.
  const labels = useMemo(() => botNames(bots), [bots]);
  const matches =
    key === ""
      ? bots
      : bots.filter(({ id, name }) =>
          searchKey(labels.get(id) ?? name).includes(key),
        );
  return (
    <>
      {api.contacts.length > 0 || bots.length > 0 || query !== "" ? (
        <div className="relative flex items-center">
          <Search
            aria-hidden="true"
            className="
              pointer-events-none absolute left-3 size-4 text-muted-foreground
            "
          />
          <Input
            type="search"
            aria-label="Search friends and bots"
            placeholder="Search friends and bots"
            autoComplete="off"
            spellCheck={false}
            className="rounded-xl pl-10"
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
            }}
          />
        </div>
      ) : null}
      {key === "" ? (
        <PersonRow
          profile
          person={api.accounts.me}
          onClick={() => {
            show("profile");
          }}
        />
      ) : null}
      {key !== "" && groups.size === 0 && matches.length === 0 ? (
        <p
          role="status"
          className="py-4 text-center text-sm text-muted-foreground"
        >
          No matching friends or bots
        </p>
      ) : null}
      {(["incoming", "friend", "outgoing", "blocked"] as const).map(
        (section) => {
          const contacts = groups.get(section);
          if (!contacts) return null;
          return (
            <section key={section} className="flex flex-col gap-1">
              <h3 className="text-sm font-medium text-muted-foreground">
                {sections[section]}
              </h3>
              {contacts.map((person) => (
                <PersonRow
                  key={person.id}
                  person={person}
                  onClick={() => {
                    show({ contact: person.id, sharing: false });
                  }}
                >
                  {section === "incoming" ? (
                    <span>Review</span>
                  ) : person.bots.length > 0 ? (
                    <span className="font-normal text-muted-foreground">
                      {person.bots.length}{" "}
                      {person.bots.length === 1 ? "bot" : "bots"}
                    </span>
                  ) : null}
                </PersonRow>
              ))}
            </section>
          );
        },
      )}
      {matches.length > 0 ? (
        <section className="flex flex-col gap-1">
          <h3 className="text-sm font-medium text-muted-foreground">
            Your bots
          </h3>
          <ul
            className="
              flex flex-wrap gap-x-2 gap-y-1
              sm:gap-x-4
            "
          >
            {matches.map(({ id, name }) => {
              const label = labels.get(id) ?? name;
              // Keep the distinguishing number visible even on a long label.
              const suffix = / \(\d+\)$/u.exec(label);
              return (
                <li
                  key={id}
                  className="
                    w-20
                    sm:w-24
                  "
                >
                  <Button
                    variant="ghost"
                    className="
                      w-full flex-col rounded-xl px-1 py-2 text-foreground
                    "
                    title={label}
                    aria-label={label}
                    onClick={() => {
                      onBot(id);
                    }}
                  >
                    <BotAvatar name={name} size="lg" />
                    <bdi className="flex max-w-full overflow-hidden">
                      <span className="truncate">
                        {label.slice(0, suffix?.index)}
                      </span>
                      {suffix ? (
                        <span className="whitespace-pre">{suffix[0]}</span>
                      ) : null}
                    </bdi>
                  </Button>
                </li>
              );
            })}
          </ul>
        </section>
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
              {member.suspended ? (
                <span className="text-warning">Suspended</span>
              ) : (
                <span className="font-normal text-muted-foreground">
                  {roles[member.role]}
                </span>
              )}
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

export function Contacts({
  api,
  bots,
  navigation,
  notices,
  onBot,
  onExternal,
  onPair,
}: Props) {
  const [page, show] = useState<Page>("home");
  const [query, setQuery] = useState("");
  const heading = useRef<HTMLHeadingElement>(null);
  const member = typeof page === "object" && "member" in page;
  const friend = typeof page === "object" && "contact" in page ? page : null;
  const back = member ? "members" : friend?.sharing ? "contact" : "People";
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
    <div key={title} className="flex min-w-0 flex-col gap-4">
      <header className="flex min-h-12 items-center gap-2">
        {navigation}
        {page !== "home" ? (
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
        ) : null}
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
          <DirectoryActions api={api} show={show} onExternal={onExternal} />
        ) : null}
      </header>
      {notices}
      {page === "home" ? (
        <Directory
          api={api}
          bots={bots}
          onBot={onBot}
          show={show}
          query={query}
          setQuery={setQuery}
        />
      ) : (
        <Detail page={page} show={show} api={api} bots={bots} onPair={onPair} />
      )}
    </div>
  );
}
