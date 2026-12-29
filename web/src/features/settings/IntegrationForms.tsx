import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type SubmitEvent,
} from "react";

import {
  Button,
  cn,
  DialogClose,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  SettingsSelect,
} from "../../ui";
import type { Bot } from "../connection";
import { ComposioLink } from "./ComposioLink";
import {
  ExistingPicker,
  SourceChoice,
  useExisting,
  type Source,
} from "./ExistingConnections";
import { HttpNote } from "./HttpNote";
import * as api from "./integrations";
import { POLL_MS } from "./McpPage";
import { AccessFields, Field } from "./McpServerForm";
import { Problem } from "./Problem";

/** How long typing in the app search rests before it is sent. */
export const SEARCH_MS = 250;

function codeOf(error: unknown): string {
  return error instanceof api.RequestError ? error.code : "";
}

/** Why a request of any kind failed, when its own meaning does not matter. */
export function commonFailure(error: unknown): string {
  switch (codeOf(error)) {
    case "unauthorized":
      return "This device can no longer change integrations.";
    case "limited":
      return "Too many requests. Wait a moment and try again.";
    case "unavailable":
      return "Composio or the engine could not be reached. Try again.";
    default:
      return "Something went wrong. Try again.";
  }
}

/** Why a profile was not added; `chosen` when an organization was sent. */
function profileFailure(
  error: unknown,
  personal: boolean,
  chosen: boolean,
): string {
  switch (codeOf(error)) {
    case "invalid":
      if (chosen) {
        return "Composio refused this key or organization. Check the key and try again.";
      }
      return personal
        ? "Composio refused this key. Copy it again, or run “composio login”."
        : "Composio refused this key. Copy a project API key from dashboard.composio.dev.";
    case "conflict":
      return "Another provider already has this name.";
    case "limited":
      return `Too many requests, or all ${String(api.MAX_PROFILES)} providers are in use.`;
    default:
      return commonFailure(error);
  }
}

function replaceFailure(error: unknown, personal: boolean): string {
  switch (codeOf(error)) {
    case "invalid":
      return "Composio refused this key.";
    case "conflict":
      return personal
        ? "Use a key of the same Composio user and organization."
        : "Use a key of the same Composio project.";
    default:
      return commonFailure(error);
  }
}

/** Why the apps or a sign-in could not be asked for. */
function providerFailure(error: unknown): string {
  return codeOf(error) === "forbidden"
    ? "Composio no longer accepts this provider's key. Replace the key."
    : commonFailure(error);
}

function finishFailure(error: unknown): string {
  switch (codeOf(error)) {
    case "conflict":
      return "Another account has this label or sign-in. Try another label.";
    case "invalid":
      return "This sign-in ended or changed. Close this and connect the app again.";
    case "limited":
      return `Too many requests, or all ${String(api.MAX_ACCOUNTS)} app accounts are in use.`;
    default:
      return providerFailure(error);
  }
}

/** Why an existing connection was not added; `asked` for its user ID. */
function importFailure(error: unknown, asked: boolean): string {
  switch (codeOf(error)) {
    case "conflict":
      return "Another account has this label, or something changed. Try another label.";
    case "invalid":
      return asked
        ? "Composio did not confirm this User ID. Check it."
        : "Composio did not confirm this connection. Go back and choose again.";
    default:
      return finishFailure(error);
  }
}

/**
 * The API key field, under a note when the page is on plain HTTP; what is
 * typed is never shown, stored, or suggested.
 */
function KeyField({
  value,
  placeholder,
  problem,
  busy,
  autoFocus,
  onChange,
}: {
  readonly value: string;
  readonly placeholder: string;
  readonly problem: string | null;
  readonly busy: boolean;
  readonly autoFocus: boolean;
  readonly onChange: (value: string) => void;
}) {
  return (
    <>
      <HttpNote />
      <Field
        label="API key"
        problem={problem}
        type="password"
        placeholder={placeholder}
        value={value}
        autoComplete="off"
        autoCapitalize="none"
        autoCorrect="off"
        spellCheck={false}
        enterKeyHint="go"
        autoFocus={autoFocus}
        readOnly={busy}
        onChange={(event) => {
          onChange(event.target.value);
        }}
      />
    </>
  );
}

/** Which key opens what, and where to get it. */
function KeyGuide({ personal }: { readonly personal: boolean }) {
  return (
    <div className="flex flex-col gap-1">
      <p className="text-sm font-medium text-foreground">
        {personal ? "Composio For You" : "Developer project"}
      </p>
      {personal ? (
        <p className="text-xs wrap-break-word text-muted-foreground">
          Run “composio login”, then copy the key from
          ~/.composio/user_data.json.
        </p>
      ) : null}
      <ComposioLink
        url={personal ? api.COMPOSIO_USER_KEY_URL : api.COMPOSIO_KEYS_URL}
        label={
          personal ? "How to get a user API key" : "Get a key from Composio"
        }
      />
    </div>
  );
}

/** Whose For You connections to use, when a user key reaches several. */
function OrganizationField({
  organizations,
  value,
  problem,
  busy,
  onChange,
}: {
  readonly organizations: readonly api.Organization[];
  /** The chosen one's ID, or "" before a choice. */
  readonly value: string;
  readonly problem: string | null;
  readonly busy: boolean;
  readonly onChange: (id: string) => void;
}) {
  const id = useId();
  const noteId = useId();
  return (
    <div className="flex flex-col items-start gap-1">
      <label htmlFor={id} className="text-sm font-medium text-foreground">
        Organization
      </label>
      <SettingsSelect
        id={id}
        value={value}
        disabled={busy}
        autoFocus
        aria-invalid={problem !== null}
        aria-describedby={problem === null ? undefined : noteId}
        options={[
          { value: "", label: "Choose an organization", disabled: true },
          ...organizations.map((entry) => ({
            value: entry.id,
            label: organizations.some(
              (other) => other.id !== entry.id && other.name === entry.name,
            )
              ? `${entry.name} (${entry.id})`
              : entry.name,
          })),
        ]}
        onValueChange={onChange}
      />
      {problem === null ? null : (
        <p id={noteId} role="alert" className="text-xs text-destructive">
          {problem}
        </p>
      )}
    </div>
  );
}

/**
 * A new Composio profile: paste an API key and connect; the engine tells a
 * user key from a project key. A user key of several organizations asks for
 * one first, and nothing is stored before. The name is filled in. The key
 * leaves this form only for the engine, and the form forgets it once the
 * engine took it.
 */
export function ProfileForm({
  engineKey,
  profiles,
  cancel,
  onBusy,
  onAdded,
}: {
  readonly engineKey: string;
  readonly profiles: readonly api.Profile[];
  /** In a dialog: offer Cancel. */
  readonly cancel: boolean;
  readonly onBusy: (busy: boolean) => void;
  /** The engine stored it; the form waits until this settles. */
  readonly onAdded: (profileId: string, name: string) => Promise<void>;
}) {
  const [key, setKey] = useState("");
  const [name, setName] = useState(() =>
    api.nextName(
      "Composio",
      profiles.map((profile) => profile.name),
    ),
  );
  /** Those the key as typed reaches, once the engine asked for a choice. */
  const [organizations, setOrganizations] = useState<
    readonly api.Organization[] | null
  >(null);
  const [orgId, setOrgId] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<{
    readonly field: "key" | "org" | "name" | null;
    readonly text: string;
  } | null>(null);

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy) return;
    const secret = key.trim();
    const trimmed = name.trim();
    const keyText = api.keyProblem(secret);
    if (keyText !== null) {
      setProblem({ field: "key", text: keyText });
      return;
    }
    const chosen = organizations !== null;
    if (chosen && orgId === "") {
      setProblem({ field: "org", text: "Choose an organization." });
      return;
    }
    const lower = trimmed.toLowerCase();
    const nameText =
      api.nameProblem(trimmed) ??
      (profiles.some((profile) => profile.name.toLowerCase() === lower)
        ? "Another provider already has this name."
        : null);
    if (nameText !== null) {
      setProblem({ field: "name", text: nameText });
      return;
    }
    setProblem(null);
    setBusy(true);
    onBusy(true);
    const settle = () => {
      setBusy(false);
      onBusy(false);
    };
    api.addProfile(engineKey, trimmed, secret, chosen ? orgId : undefined).then(
      (reply) => {
        if ("id" in reply) {
          setKey("");
          void onAdded(reply.id, trimmed).finally(settle);
          return;
        }
        setOrganizations(reply.organizations);
        setOrgId("");
        settle();
      },
      (error: unknown) => {
        // The choice may be out of date; the next try asks again.
        if (codeOf(error) === "invalid") setOrganizations(null);
        setProblem({
          field: null,
          text: profileFailure(error, api.isUserKey(secret), chosen),
        });
        settle();
      },
    );
  };

  return (
    <form
      noValidate
      aria-label="Connect Composio"
      aria-busy={busy}
      onSubmit={submit}
      className="flex flex-col gap-3"
    >
      <KeyGuide personal />
      <KeyGuide personal={false} />
      <KeyField
        value={key}
        placeholder="uak_… or ak_…"
        problem={problem?.field === "key" ? problem.text : null}
        busy={busy}
        autoFocus={cancel}
        onChange={(value) => {
          setKey(value);
          // Another key may reach other organizations.
          setOrganizations(null);
          setProblem(null);
        }}
      />
      {organizations === null ? null : (
        <OrganizationField
          organizations={organizations}
          value={orgId}
          problem={problem?.field === "org" ? problem.text : null}
          busy={busy}
          onChange={(id) => {
            setOrgId(id);
            setProblem(null);
          }}
        />
      )}
      <Field
        label="Provider name"
        problem={problem?.field === "name" ? problem.text : null}
        value={name}
        autoComplete="off"
        enterKeyHint="go"
        readOnly={busy}
        onChange={(event) => {
          setName(event.target.value);
          setProblem(null);
        }}
      />
      <Problem>{problem?.field === null ? problem.text : null}</Problem>
      <DialogFooter className="flex-row justify-end">
        {cancel ? (
          <DialogClose asChild>
            <Button variant="secondary" size="sm" disabled={busy}>
              Cancel
            </Button>
          </DialogClose>
        ) : null}
        <Button type="submit" size="sm" disabled={busy}>
          {busy ? "Checking the key…" : "Connect Composio"}
        </Button>
      </DialogFooter>
    </form>
  );
}

/**
 * Another key for a profile, of the same project or, for Composio For You,
 * of the same user and organization; the old one is not shown.
 */
export function ReplaceKey({
  engineKey,
  profile,
  onBusy,
  onReplaced,
}: {
  readonly engineKey: string;
  readonly profile: api.Profile;
  readonly onBusy: (busy: boolean) => void;
  readonly onReplaced: () => void;
}) {
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const personal = profile.provider === api.COMPOSIO_PERSONAL;

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy) return;
    const secret = key.trim();
    const text = api.keyProblem(secret, profile.provider);
    setProblem(text);
    setFailure(null);
    if (text !== null) return;
    setBusy(true);
    onBusy(true);
    api.replaceKey(engineKey, profile.id, secret).then(
      () => {
        setKey("");
        onBusy(false);
        onReplaced();
      },
      (error: unknown) => {
        setBusy(false);
        onBusy(false);
        setFailure(replaceFailure(error, personal));
      },
    );
  };

  return (
    <>
      <DialogHeader>
        <DialogTitle>{`Replace the key of ${profile.name}`}</DialogTitle>
      </DialogHeader>
      <form
        noValidate
        aria-busy={busy}
        onSubmit={submit}
        className="flex flex-col gap-3"
      >
        <KeyGuide personal={personal} />
        <KeyField
          value={key}
          placeholder={personal ? "uak_…" : "ak_…"}
          problem={problem}
          busy={busy}
          autoFocus
          onChange={(value) => {
            setKey(value);
            setProblem(null);
          }}
        />
        <Problem>{failure}</Problem>
        <DialogFooter className="flex-row justify-end">
          <DialogClose asChild>
            <Button variant="secondary" size="sm" disabled={busy}>
              Cancel
            </Button>
          </DialogClose>
          <Button type="submit" size="sm" disabled={busy}>
            {busy ? "Checking the key…" : "Replace key"}
          </Button>
        </DialogFooter>
      </form>
    </>
  );
}

/** One answered search; `query` and `profileId` tell which. */
interface Found extends api.Apps {
  readonly profileId: string;
  readonly query: string;
  readonly round: number;
  readonly failure: string | null;
}

/** The apps of a profile, searched as you type; picking one goes on. */
function AppPicker({
  engineKey,
  profileId,
  autoFocus,
  onPick,
}: {
  readonly engineKey: string;
  readonly profileId: string;
  /** Whether the search takes the focus when it appears. */
  readonly autoFocus: boolean;
  readonly onPick: (app: api.App) => void;
}) {
  const [search, setSearch] = useState("");
  /** Asks again after a failure. */
  const [round, setRound] = useState(0);
  const [found, setFound] = useState<Found | null>(null);
  const [more, setMore] = useState<"idle" | "loading" | "failed">("idle");
  const query = search.trim();
  const current =
    found?.profileId === profileId &&
    found.query === query &&
    found.round === round;
  // The last list stays through a new search, but never another profile's.
  const listed = found?.profileId === profileId ? found : null;

  useEffect(() => {
    let wanted = true;
    const answer = (apps: api.Apps, failure: string | null) => {
      if (!wanted) return;
      setFound({ ...apps, profileId, query, round, failure });
      setMore("idle");
    };
    const timer = setTimeout(
      () => {
        api.getApps(engineKey, profileId, query, null).then(
          (page) => {
            answer(page, null);
          },
          (error: unknown) => {
            answer({ apps: [], cursor: null }, providerFailure(error));
          },
        );
      },
      query === "" ? 0 : SEARCH_MS,
    );
    return () => {
      wanted = false;
      clearTimeout(timer);
    };
  }, [engineKey, profileId, query, round]);

  const loadMore = (from: Found) => {
    if (from.cursor === null || more === "loading") return;
    setMore("loading");
    api.getApps(engineKey, profileId, query, from.cursor).then(
      (page) => {
        // A newer search replaced the list this page belongs to.
        setFound((now) => {
          if (now !== from) return now;
          const known = new Set(from.apps.map((app) => app.slug));
          return {
            ...from,
            apps: [
              ...from.apps,
              ...page.apps.filter((app) => !known.has(app.slug)),
            ],
            cursor: page.cursor,
          };
        });
        setMore("idle");
      },
      () => {
        setMore("failed");
      },
    );
  };

  const apps = listed?.apps ?? [];
  let status = "";
  if (!current) status = "Loading apps…";
  else if (found.failure === null && found.apps.length === 0) {
    status = "No apps found.";
  }

  return (
    <div className="flex flex-col gap-2">
      <Field
        label="App"
        problem={null}
        type="search"
        placeholder="Search, for example Gmail"
        value={search}
        autoComplete="off"
        spellCheck={false}
        autoFocus={autoFocus}
        onChange={(event) => {
          setSearch(event.target.value);
        }}
      />
      <p
        role="status"
        // Over a list it is only announced, so typing never moves the list.
        className={cn(
          apps.length > 0
            ? "sr-only"
            : `
              text-sm text-muted-foreground
              empty:-mt-2
            `,
        )}
      >
        {status}
      </p>
      {current && found.failure !== null ? (
        <Problem
          onRetry={() => {
            setRound((count) => count + 1);
          }}
        >
          {found.failure}
        </Problem>
      ) : null}
      {apps.length > 0 ? (
        <ul
          aria-label="Apps"
          aria-busy={!current}
          className="
            flex bot-access-list flex-col overflow-y-auto rounded-lg bg-input
            p-1
          "
        >
          {apps.map((app) => (
            <li key={app.slug} className="flex min-w-0 flex-col">
              <Button
                variant="ghost"
                size="sm"
                disabled={!current}
                onClick={() => {
                  onPick(app);
                }}
                className="justify-start text-left text-sm text-foreground"
              >
                <span className="truncate">{app.name}</span>
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
      {typeof listed?.cursor === "string" ? (
        <Button
          variant="ghost"
          size="sm"
          disabled={!current || more === "loading"}
          onClick={() => {
            loadMore(listed);
          }}
          className="self-start"
        >
          {more === "failed" ? "Could not load more. Try again" : "More apps"}
        </Button>
      ) : null}
    </div>
  );
}

/**
 * Names a finished sign-in or an existing connection and gives it to bots;
 * nothing uses it before.
 */
function AccountForm({
  app,
  accounts,
  bots,
  labels,
  botId,
  assignable,
  existing,
  busy,
  failure,
  onSubmit,
}: {
  readonly app: api.App;
  readonly accounts: readonly api.Account[];
  readonly bots: readonly Bot[];
  readonly labels: ReadonlyMap<number, string>;
  readonly botId: number | undefined;
  /** Whether bots can be chosen now; else it starts with none. */
  readonly assignable: boolean;
  /** For an existing connection; null for a new sign-in. */
  readonly existing: {
    readonly needsUserId: boolean;
    readonly onBack: () => void;
  } | null;
  readonly busy: boolean;
  readonly failure: string | null;
  /** `userId` is null unless the connection needs it. */
  readonly onSubmit: (
    label: string,
    access: api.Access,
    userId: string | null,
  ) => void;
}) {
  const [label, setLabel] = useState(() =>
    api.nextName(
      "Account",
      accounts
        .filter((account) => account.app === app.slug)
        .map((account) => account.label),
    ),
  );
  const [access, setAccess] = useState<api.Access>(() =>
    assignable && botId !== undefined && bots.some((bot) => bot.id === botId)
      ? [botId]
      : [],
  );
  const [problem, setProblem] = useState<string | null>(null);
  const [userId, setUserId] = useState("");
  const [userProblem, setUserProblem] = useState<string | null>(null);
  const needsUserId = existing?.needsUserId === true;

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy) return;
    const trimmed = label.trim();
    const text =
      api.nameProblem(trimmed) ??
      (api.labelTaken(accounts, app.slug, trimmed, null)
        ? `Another ${app.name} account already has this label.`
        : null);
    const user = userId.trim();
    const userText =
      needsUserId && user === "" ? "Enter the Composio User ID." : null;
    setProblem(text);
    setUserProblem(userText);
    if (text === null && userText === null) {
      onSubmit(
        trimmed,
        // Without bots removed meanwhile.
        access?.filter((id) => bots.some((bot) => bot.id === id)) ?? null,
        needsUserId ? user : null,
      );
    }
  };

  return (
    <form
      noValidate
      aria-label="New account"
      aria-busy={busy}
      onSubmit={submit}
      className="flex flex-col gap-3"
    >
      {needsUserId ? (
        <Field
          label="Composio User ID"
          help="Shown in the connection's details in Composio."
          problem={userProblem}
          value={userId}
          autoComplete="off"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          enterKeyHint="go"
          readOnly={busy}
          autoFocus
          onChange={(event) => {
            setUserId(event.target.value);
            setUserProblem(null);
          }}
        />
      ) : null}
      <Field
        label="Label"
        problem={problem}
        value={label}
        autoComplete="off"
        enterKeyHint="go"
        readOnly={busy}
        autoFocus={!needsUserId}
        onFocus={(event) => {
          event.target.select();
        }}
        onChange={(event) => {
          setLabel(event.target.value);
          setProblem(null);
        }}
      />
      {assignable ? (
        <div className="flex flex-col gap-1">
          <span className="text-sm font-medium text-foreground">
            Bot access
          </span>
          <AccessFields
            selectLabel="Access"
            listLabel="Bots"
            access={access}
            bots={bots}
            labels={labels}
            disabled={busy}
            onChange={setAccess}
          />
        </div>
      ) : null}
      <Problem>{failure}</Problem>
      <DialogFooter className="flex-row justify-end">
        {existing === null ? (
          <DialogClose asChild>
            <Button variant="secondary" size="sm" disabled={busy}>
              Cancel
            </Button>
          </DialogClose>
        ) : (
          <Button
            variant="secondary"
            size="sm"
            disabled={busy}
            onClick={existing.onBack}
          >
            Back
          </Button>
        )}
        <Button type="submit" size="sm" disabled={busy}>
          {busy && existing !== null ? "Checking…" : "Add account"}
        </Button>
      </DialogFooter>
    </form>
  );
}

/** Where connecting an app stands. */
type Step =
  | { readonly kind: "choose" }
  | {
      /** An existing connection was picked, from this profile. */
      readonly kind: "import";
      readonly profileId: string;
      readonly account: api.ExistingAccount;
      readonly detail: string;
    }
  | { readonly kind: "working"; readonly text: string }
  | { readonly kind: "waiting"; readonly link: api.Attempt }
  | {
      readonly kind: "ready";
      readonly attempt: string;
      readonly identity: string | null;
    }
  | { readonly kind: "failed"; readonly text: string };

const STARTING: Step = { kind: "working", text: "Preparing the sign-in…" };

/**
 * Connects an app. The connections the profile already has come first: one of
 * them only needs a label and bots. Otherwise, and by itself when there are
 * none: pick the app, sign in on the provider's page in a new tab (from the
 * app window, in the system's web browser), then name the account and choose
 * its bots. The page only ever opens by a click on its link (ComposioLink).
 * With `reconnect` it signs in to that account's app at once; the
 * engine keeps the account if it verified the same identity, else the sign-in
 * becomes a new account without bots. Leaving before the end drops the
 * sign-in. When `full`, it only shows the connections the profile has.
 */
export function ConnectApp({
  engineKey,
  profiles,
  accounts,
  bots,
  labels,
  botId,
  profileId,
  reconnect,
  full,
  onAddProfile,
  onBusy,
  onDone,
}: {
  readonly engineKey: string;
  readonly profiles: readonly api.Profile[];
  readonly accounts: readonly api.Account[];
  readonly bots: readonly Bot[];
  readonly labels: ReadonlyMap<number, string>;
  readonly botId: number | undefined;
  /** The profile chosen first. */
  readonly profileId: string;
  readonly reconnect: api.Account | null;
  /** The engine stores no further account. */
  readonly full: boolean;
  /** Goes to the form for a new profile instead. */
  readonly onAddProfile: () => void;
  readonly onBusy: (busy: boolean) => void;
  /** It is stored; `leftover` is what stayed at the provider, if anything. */
  readonly onDone: (note: string, leftover: string | null) => void;
}) {
  const profileField = useId();
  /** The newest sign-in asked for; answers to older ones are dropped. */
  const run = useRef(0);
  /** The engine's sign-in to drop when it is no longer wanted. */
  const live = useRef<string | null>(null);
  const [profile, setProfile] = useState(profileId);
  const [app, setApp] = useState<api.App | null>(() =>
    reconnect === null
      ? null
      : { slug: reconnect.app, name: api.appName(reconnect.app) },
  );
  const [step, setStep] = useState<Step>(
    reconnect === null ? { kind: "choose" } : STARTING,
  );
  /** Polls without a result yet; each one schedules the next. */
  const [polls, setPolls] = useState(0);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  /** What the user chose; until then it depends on what the profile has. */
  const [chosen, setChosen] = useState<Source | null>(null);
  /** Off once the profile changed, so its field keeps the focus. */
  const [focusSearch, setFocusSearch] = useState(true);
  /** Another device removed the chosen profile. */
  const gone = !profiles.some((entry) => entry.id === profile);
  const personalIds = profiles
    .filter((entry) => entry.provider === api.COMPOSIO_PERSONAL)
    .map((entry) => entry.id);
  const personal = personalIds.includes(profile);
  const connections = useExisting(
    engineKey,
    profile,
    reconnect === null &&
      step.kind === "choose" &&
      (full || chosen !== "new") &&
      !gone,
  );
  const source = full
    ? "existing"
    : (chosen ?? (connections.none ? "new" : "existing"));

  const abandon = useCallback(() => {
    run.current += 1;
    const attempt = live.current;
    live.current = null;
    if (attempt !== null) {
      // It also ends by itself, so a failure needs no answer.
      api.cancelConnect(engineKey, attempt).catch(() => undefined);
    }
  }, [engineKey]);

  const reconnectId = reconnect?.id ?? null;
  const launch = useCallback(
    (slug: string, from: string) => {
      abandon();
      const mine = run.current;
      api.startConnect(engineKey, from, slug, reconnectId).then(
        (link) => {
          if (mine !== run.current) {
            api.cancelConnect(engineKey, link.attempt).catch(() => undefined);
            return;
          }
          live.current = link.attempt;
          setStep({ kind: "waiting", link });
        },
        (error: unknown) => {
          if (mine === run.current) {
            setStep({ kind: "failed", text: providerFailure(error) });
          }
        },
      );
    },
    [abandon, engineKey, reconnectId],
  );

  // A reconnect needs no choice first; leaving drops what still runs.
  const reconnectApp = reconnect?.app ?? null;
  useEffect(() => {
    if (reconnectApp !== null) launch(reconnectApp, profileId);
    return abandon;
  }, [launch, abandon, reconnectApp, profileId]);

  const begin = (next: api.App) => {
    // Choosing another app later comes back to the apps.
    setChosen("new");
    setApp(next);
    setFailure(null);
    setStep(STARTING);
    launch(next.slug, profile);
  };

  const finish = useCallback(
    (
      attempt: string,
      label: string,
      access: api.Access,
      note: string,
      failed: (text: string) => void,
    ) => {
      // From here on leaving must not drop it: the engine may be done.
      live.current = null;
      setSaving(true);
      onBusy(true);
      api.finishConnect(engineKey, attempt, label, access).then(
        (oldKept) => {
          onBusy(false);
          onDone(
            note,
            oldKept
              ? `${note} Composio still holds the earlier sign-in; delete it there.`
              : null,
          );
        },
        (error: unknown) => {
          live.current = attempt;
          setSaving(false);
          onBusy(false);
          failed(finishFailure(error));
        },
      );
    },
    [engineKey, onBusy, onDone],
  );

  const addExisting = (
    from: Extract<Step, { kind: "import" }>,
    label: string,
    access: api.Access,
    userId: string | null,
  ) => {
    if (!profiles.some((entry) => entry.id === from.profileId)) {
      setFailure("This provider was removed. Go back and choose another one.");
      return;
    }
    setFailure(null);
    setSaving(true);
    onBusy(true);
    api
      .importAccount(
        engineKey,
        from.profileId,
        from.account,
        userId,
        label,
        access,
      )
      .then(
        () => {
          onBusy(false);
          onDone(
            `Added ${api.accountName({ app: from.account.app, label })}.`,
            null,
          );
        },
        (error: unknown) => {
          setSaving(false);
          onBusy(false);
          setFailure(importFailure(error, userId !== null));
        },
      );
  };

  const waiting = step.kind === "waiting" ? step.link.attempt : null;
  useEffect(() => {
    if (waiting === null) return undefined;
    const mine = run.current;
    const timer = setTimeout(() => {
      api.pollConnect(engineKey, waiting).then(
        (progress) => {
          if (mine !== run.current) return;
          if (progress.status === "pending") {
            setPolls((count) => count + 1);
          } else if (progress.status === "failed") {
            live.current = null;
            setStep({
              kind: "failed",
              text: "The sign-in did not finish, or took too long.",
            });
          } else if (reconnect !== null && progress.sameAccount) {
            setStep({ kind: "working", text: "Reconnecting…" });
            finish(
              waiting,
              reconnect.label,
              reconnect.botIds,
              `Reconnected ${api.accountName(reconnect)}.`,
              (text) => {
                setStep({ kind: "failed", text });
              },
            );
          } else {
            setStep({
              kind: "ready",
              attempt: waiting,
              identity: progress.identity,
            });
          }
        },
        (error: unknown) => {
          if (mine !== run.current) return;
          const code = codeOf(error);
          if (code === "forbidden" || code === "unauthorized") {
            setStep({ kind: "failed", text: providerFailure(error) });
          } else {
            // The engine or the network is away for now.
            setPolls((count) => count + 1);
          }
        },
      );
    }, POLL_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [engineKey, waiting, polls, reconnect, finish]);

  const name = app?.name ?? "";
  const signInAs = reconnect?.identity ?? null;
  const identity = step.kind === "ready" ? step.identity : null;
  const known =
    identity === null
      ? undefined
      : accounts.find(
          (account) =>
            account.profileId === profile &&
            account.app === app?.slug &&
            account.identity?.toLowerCase() === identity.toLowerCase(),
        );

  /** An account here that is signed in as the picked connection says it is. */
  const twin =
    step.kind === "import" && step.account.identity !== null
      ? accounts.find(
          (account) =>
            account.app === step.account.app &&
            account.identity?.toLowerCase() ===
              step.account.identity?.toLowerCase(),
        )
      : undefined;

  let title = "Connect an app";
  let description: string | null = null;
  if (reconnect !== null) {
    title = `Reconnect ${api.accountName(reconnect)}`;
    if (signInAs !== null) {
      description = `Sign in as ${signInAs}.`;
    }
  } else if (step.kind === "import") {
    title = `Add ${api.appName(step.account.app)}`;
  } else if (step.kind !== "choose") {
    title = `Connect ${name}`;
  } else if (full) {
    description = `All ${String(api.MAX_ACCOUNTS)} app accounts are in use. Disconnect one to add another.`;
  }

  return (
    <>
      <DialogHeader className="gap-0.5">
        <DialogTitle>{title}</DialogTitle>
        {description === null ? null : (
          <DialogDescription>{description}</DialogDescription>
        )}
      </DialogHeader>

      {step.kind === "choose" ? (
        <>
          {gone ? (
            <Problem>
              {profiles.length > 0
                ? "This provider was removed. Choose another one."
                : "This provider was removed. Close this and add a provider."}
            </Problem>
          ) : null}
          {profiles.length > (gone ? 0 : 1) ? (
            <div className="flex flex-col items-start gap-1">
              <label
                htmlFor={profileField}
                className="text-sm font-medium text-foreground"
              >
                Provider
              </label>
              <SettingsSelect
                id={profileField}
                value={gone ? "" : profile}
                options={[
                  ...(gone
                    ? [
                        {
                          value: "",
                          label: "Choose a provider",
                          disabled: true,
                        },
                      ]
                    : []),
                  ...profiles.map((entry) => ({
                    value: entry.id,
                    label: api.profileLabel(entry),
                  })),
                ]}
                onValueChange={(id) => {
                  setProfile(id);
                  // The new profile's own connections come first again.
                  if (chosen === "existing") setChosen(null);
                  setFocusSearch(false);
                  connections.reload();
                }}
              />
            </div>
          ) : null}
          {gone ? null : (
            <>
              {full ? null : (
                <SourceChoice
                  source={source}
                  onSource={(next) => {
                    setChosen(next);
                    setFocusSearch(true);
                    if (next === "existing") connections.reload();
                  }}
                />
              )}
              {source === "existing" ? (
                <ExistingPicker
                  connections={connections}
                  personal={personal}
                  full={full}
                  failure={
                    connections.error === null
                      ? null
                      : providerFailure(connections.error)
                  }
                  onPick={(account, detail) => {
                    setFailure(null);
                    setStep({
                      kind: "import",
                      profileId: profile,
                      account,
                      detail,
                    });
                  }}
                />
              ) : (
                <AppPicker
                  engineKey={engineKey}
                  profileId={profile}
                  autoFocus={focusSearch}
                  onPick={begin}
                />
              )}
              {personalIds.length === 0 &&
              profiles.length < api.MAX_PROFILES ? (
                // A project key never shows Composio For You's connections.
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={onAddProfile}
                  className="self-start"
                >
                  Add Composio For You
                </Button>
              ) : null}
            </>
          )}
        </>
      ) : null}

      {step.kind === "import" ? (
        <>
          <p role="status" className="text-sm wrap-break-word">
            {step.account.identity === null
              ? `Composio connection ${step.detail}, owner unknown. Add it only if you know it.`
              : `Connected in Composio as ${step.detail}`}
          </p>
          {twin === undefined ? null : (
            <p className="text-sm wrap-break-word text-muted-foreground">
              {`${api.accountName(twin)} has the same sign-in name.`}
            </p>
          )}
          <AccountForm
            app={{
              slug: step.account.app,
              name: api.appName(step.account.app),
            }}
            accounts={accounts}
            bots={bots}
            labels={labels}
            botId={botId}
            assignable
            existing={{
              needsUserId: step.account.needs_user_id,
              onBack: () => {
                setStep({ kind: "choose" });
                // What the list showed may be why this did not work.
                connections.reload();
              },
            }}
            busy={saving}
            failure={failure}
            onSubmit={(label, access, userId) => {
              addExisting(step, label, access, userId);
            }}
          />
        </>
      ) : null}

      {step.kind === "working" ? (
        <p role="status" className="text-sm text-muted-foreground">
          {step.text}
        </p>
      ) : null}

      {step.kind === "waiting" ? (
        <ComposioLink
          url={step.link.url}
          label={`Sign in to ${name}`}
          primary
        />
      ) : null}

      {step.kind === "failed" ? (
        <>
          <Problem>{step.text}</Problem>
          <DialogFooter className="flex-row justify-end">
            {reconnect === null ? (
              <Button
                variant="secondary"
                size="sm"
                onClick={() => {
                  abandon();
                  setApp(null);
                  setStep({ kind: "choose" });
                }}
              >
                Choose another app
              </Button>
            ) : null}
            {app === null ? null : (
              <Button
                size="sm"
                onClick={() => {
                  begin(app);
                }}
              >
                Try again
              </Button>
            )}
          </DialogFooter>
        </>
      ) : null}

      {step.kind === "ready" && app !== null ? (
        known !== undefined ? (
          <>
            <p role="status" className="text-sm wrap-break-word">
              {`${identity ?? ""} is already connected as ${api.accountName(known)}. Delete the extra sign-in in Composio.`}
            </p>
            <DialogFooter className="flex-row justify-end">
              <DialogClose asChild>
                <Button variant="secondary" size="sm">
                  Close
                </Button>
              </DialogClose>
              <Button
                size="sm"
                onClick={() => {
                  begin(app);
                }}
              >
                Use another account
              </Button>
            </DialogFooter>
          </>
        ) : (
          <>
            <p role="status" className="text-sm wrap-break-word">
              {identity === null
                ? `Signed in to ${name}, account unknown. Add it only if you just signed in yourself.`
                : `Connected as ${identity}`}
            </p>
            {reconnect === null ? null : (
              <p className="text-sm wrap-break-word text-warning">
                Not confirmed as the same account. It becomes a new account
                without bots.
              </p>
            )}
            <AccountForm
              app={app}
              accounts={accounts}
              bots={bots}
              labels={labels}
              botId={botId}
              assignable={reconnect === null}
              existing={null}
              busy={saving}
              failure={failure}
              onSubmit={(label, access) => {
                setFailure(null);
                finish(
                  step.attempt,
                  label,
                  access,
                  `Added ${api.accountName({ app: app.slug, label })}.`,
                  setFailure,
                );
              }}
            />
          </>
        )
      ) : null}
    </>
  );
}
