import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
  type SubmitEvent,
} from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  cn,
  DetailPage,
  DialogBody,
  DialogCancel,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  SettingsSelect,
  useUnsaved,
} from "../../ui";
import type { Bot } from "../connection";
import { ComposioLink } from "./ComposioLink";
import {
  ExistingPicker,
  SourceChoice,
  useExisting,
  type Source,
} from "./ExistingConnections";
import { FormProblem } from "./FormProblem";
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

/** Why something failed, for `failureText` when it shows. */
type FailureKey =
  | PlainKey
  | "integrations.failure.accountsFull"
  | "integrations.failure.providersFull";

function failureText(key: FailureKey): string {
  switch (key) {
    case "integrations.failure.accountsFull":
      return t(key, { max: api.MAX_ACCOUNTS });
    case "integrations.failure.providersFull":
      return t(key, { max: api.MAX_PROFILES });
    default:
      return t(key);
  }
}

/** Why a request of any kind failed, when its own meaning does not matter. */
export function commonFailureKey(error: unknown): PlainKey {
  switch (codeOf(error)) {
    case "unauthorized":
      return "integrations.failure.access";
    case "limited":
      return "integrations.failure.limited";
    case "unavailable":
      return "integrations.failure.unavailable";
    default:
      return "integrations.failure.unknown";
  }
}

/** Why a profile was not added; `chosen` when an organization was sent. */
function profileFailure(
  error: unknown,
  personal: boolean,
  chosen: boolean,
): FailureKey {
  switch (codeOf(error)) {
    case "invalid":
      if (chosen) {
        return "integrations.failure.newKey.organization";
      }
      return personal
        ? "integrations.failure.newKey.personal"
        : "integrations.failure.newKey.project";
    case "conflict":
      return "integrations.provider.name.taken";
    case "limited":
      return "integrations.failure.providersFull";
    default:
      return commonFailureKey(error);
  }
}

function replaceFailure(error: unknown, personal: boolean): PlainKey {
  switch (codeOf(error)) {
    case "invalid":
      return "integrations.failure.newKey";
    case "conflict":
      return personal
        ? "integrations.failure.otherUser"
        : "integrations.failure.otherProject";
    default:
      return commonFailureKey(error);
  }
}

/** Why the apps or a sign-in could not be asked for. */
function providerFailure(error: unknown): PlainKey {
  return codeOf(error) === "forbidden"
    ? "integrations.failure.key"
    : commonFailureKey(error);
}

function finishFailure(error: unknown): FailureKey {
  switch (codeOf(error)) {
    case "conflict":
      return "integrations.failure.duplicate";
    case "invalid":
      return "integrations.failure.signInEnded";
    case "limited":
      return "integrations.failure.accountsFull";
    default:
      return providerFailure(error);
  }
}

/** Why an existing connection was not added; `asked` for its user ID. */
function importFailure(error: unknown, asked: boolean): FailureKey {
  switch (codeOf(error)) {
    case "conflict":
      return "integrations.failure.import.duplicate";
    case "invalid":
      return asked
        ? "integrations.failure.import.userId"
        : "integrations.failure.import.refused";
    default:
      return finishFailure(error);
  }
}

/** Why an account cannot have a label, for `labelProblemText`. */
export type LabelProblem = PlainKey | "integrations.label.taken";

/** What is wrong with a (trimmed) label, or null; see `api.labelTaken`. */
export function labelProblem(
  accounts: readonly api.Account[],
  app: string,
  label: string,
  exceptId: string | null,
): LabelProblem | null {
  return (
    api.nameProblemKey(label) ??
    (api.labelTaken(accounts, app, label, exceptId)
      ? "integrations.label.taken"
      : null)
  );
}

/** `problem` in words; `app` is the app's display name. */
export function labelProblemText(
  problem: LabelProblem | null,
  app: string,
): string | null {
  if (problem === null) return null;
  return problem === "integrations.label.taken"
    ? t(problem, { app })
    : t(problem);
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
        label={t("integrations.key")}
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
        {personal
          ? api.providerName(api.COMPOSIO_PERSONAL)
          : t("integrations.key.project")}
      </p>
      {personal ? (
        <p className="text-xs wrap-break-word text-muted-foreground">
          {t("integrations.key.personal.hint")}
        </p>
      ) : null}
      <ComposioLink
        url={personal ? api.COMPOSIO_USER_KEY_URL : api.COMPOSIO_KEYS_URL}
        label={
          personal
            ? t("integrations.key.personal.link")
            : t("integrations.key.project.link")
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
        {t("integrations.organization")}
      </label>
      <SettingsSelect
        id={id}
        value={value}
        disabled={busy}
        autoFocus
        aria-invalid={problem !== null}
        aria-describedby={problem === null ? undefined : noteId}
        options={[
          {
            value: "",
            label: t("integrations.organization.choose"),
            disabled: true,
          },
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
  dialog,
  onBusy,
  onAdded,
}: {
  readonly engineKey: string;
  readonly profiles: readonly api.Profile[];
  /** The form is the body and footer of a dialog, not a part of the page. */
  readonly dialog: boolean;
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
  const [problem, setProblem] = useState<
    | { readonly field: "key" | "org" }
    | { readonly field: "name"; readonly text: PlainKey }
    | { readonly field: null; readonly failure: FailureKey }
    | null
  >(null);

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy) return;
    const secret = key.trim();
    const trimmed = name.trim();
    if (api.keyProblem(secret) !== null) {
      setProblem({ field: "key" });
      return;
    }
    const chosen = organizations !== null;
    if (chosen && orgId === "") {
      setProblem({ field: "org" });
      return;
    }
    const lower = trimmed.toLowerCase();
    const nameText =
      api.nameProblemKey(trimmed) ??
      (profiles.some((profile) => profile.name.toLowerCase() === lower)
        ? "integrations.provider.name.taken"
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
          failure: profileFailure(error, api.isUserKey(secret), chosen),
        });
        settle();
      },
    );
  };

  const fields = (
    <>
      <KeyGuide personal />
      <KeyGuide personal={false} />
      <KeyField
        value={key}
        placeholder={t("integrations.key.placeholder")}
        problem={problem?.field === "key" ? api.keyProblem(key.trim()) : null}
        busy={busy}
        autoFocus={dialog}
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
          problem={
            problem?.field === "org"
              ? t("integrations.organization.missing")
              : null
          }
          busy={busy}
          onChange={(id) => {
            setOrgId(id);
            setProblem(null);
          }}
        />
      )}
      <Field
        label={t("integrations.provider.name")}
        problem={problem?.field === "name" ? t(problem.text) : null}
        value={name}
        autoComplete="off"
        enterKeyHint="go"
        readOnly={busy}
        onChange={(event) => {
          setName(event.target.value);
          setProblem(null);
        }}
      />
      <FormProblem>
        {problem?.field === null ? failureText(problem.failure) : null}
      </FormProblem>
    </>
  );
  const connect = (
    <Button type="submit" size={dialog ? "md" : "sm"} disabled={busy}>
      {busy
        ? t("integrations.key.checking")
        : t("integrations.provider.connect")}
    </Button>
  );

  return (
    <form
      noValidate
      aria-label={t("integrations.provider.connect")}
      aria-busy={busy}
      onSubmit={submit}
      className={cn(dialog ? "contents" : "flex flex-col gap-3")}
    >
      {dialog ? (
        <>
          <DialogBody>{fields}</DialogBody>
          <DialogFooter>
            <DialogCancel disabled={busy} />
            {connect}
          </DialogFooter>
        </>
      ) : (
        <>
          {fields}
          <div className="flex justify-end">{connect}</div>
        </>
      )}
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
  /** The key as typed cannot be sent. */
  const [refused, setRefused] = useState(false);
  const [failure, setFailure] = useState<PlainKey | null>(null);
  const personal = profile.provider === api.COMPOSIO_PERSONAL;

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy) return;
    const secret = key.trim();
    const unusable = api.keyProblem(secret, profile.provider) !== null;
    setRefused(unusable);
    setFailure(null);
    if (unusable) return;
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
        <DialogTitle>
          {t("integrations.key.replace.title", { name: profile.name })}
        </DialogTitle>
      </DialogHeader>
      <form noValidate aria-busy={busy} onSubmit={submit} className="contents">
        <DialogBody>
          <KeyGuide personal={personal} />
          <KeyField
            value={key}
            placeholder={personal ? "uak_…" : "ak_…"}
            problem={
              refused ? api.keyProblem(key.trim(), profile.provider) : null
            }
            busy={busy}
            autoFocus
            onChange={(value) => {
              setKey(value);
              setRefused(false);
            }}
          />
          <FormProblem>{failure === null ? null : t(failure)}</FormProblem>
        </DialogBody>
        <DialogFooter>
          <DialogCancel disabled={busy} />
          <Button type="submit" disabled={busy}>
            {busy
              ? t("integrations.key.checking")
              : t("integrations.key.replace")}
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
  readonly failure: PlainKey | null;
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
    const answer = (apps: api.Apps, failure: PlainKey | null) => {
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
  if (!current) status = t("integrations.app.loading");
  else if (found.failure === null && found.apps.length === 0) {
    status = t("integrations.app.none");
  }

  return (
    <div className="flex flex-col gap-2">
      <Field
        label={t("integrations.app")}
        problem={null}
        type="search"
        placeholder={t("integrations.app.search")}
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
          {t(found.failure)}
        </Problem>
      ) : null}
      {apps.length > 0 ? (
        <ul
          aria-label={t("integrations.app.list")}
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
          {more === "failed"
            ? t("integrations.app.moreFailed")
            : t("integrations.app.more")}
        </Button>
      ) : null}
    </div>
  );
}

/**
 * Names a finished sign-in or an existing connection and gives it to bots;
 * nothing uses it before. It is the body, which starts with `children`, and
 * the footer of the dialog.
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
  children,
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
  readonly children: ReactNode;
}) {
  /** The labels in use at first, so that the suggested one stays. */
  const [used] = useState(() =>
    accounts
      .filter((account) => account.app === app.slug)
      .map((account) => account.label),
  );
  /** Null until something is typed over the suggested label. */
  const [typed, setTyped] = useState<string | null>(null);
  const unnamed = api.nextName(t("integrations.account"), used);
  const label = typed ?? unnamed;
  const [suggested] = useState<api.Access>(() =>
    assignable && botId !== undefined && bots.some((bot) => bot.id === botId)
      ? [botId]
      : [],
  );
  const [access, setAccess] = useState(suggested);
  const [problem, setProblem] = useState<LabelProblem | null>(null);
  const [userId, setUserId] = useState("");
  const [userMissing, setUserMissing] = useState(false);
  const needsUserId = existing?.needsUserId === true;
  useUnsaved(
    !busy &&
      (label.trim() !== unnamed ||
        userId.trim() !== "" ||
        access?.join() !== suggested?.join()),
  );

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy) return;
    const trimmed = label.trim();
    const refused = labelProblem(accounts, app.slug, trimmed, null);
    const user = userId.trim();
    const missing = needsUserId && user === "";
    setProblem(refused);
    setUserMissing(missing);
    if (refused === null && !missing) {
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
      aria-label={t("integrations.new")}
      aria-busy={busy}
      onSubmit={submit}
      className="contents"
    >
      <DialogBody>
        {children}
        {needsUserId ? (
          <Field
            label={t("integrations.new.userId")}
            help={t("integrations.new.userId.hint")}
            problem={userMissing ? t("integrations.new.userId.missing") : null}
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
              setUserMissing(false);
            }}
          />
        ) : null}
        <Field
          label={t("integrations.label")}
          problem={labelProblemText(problem, app.name)}
          value={label}
          autoComplete="off"
          enterKeyHint="go"
          readOnly={busy}
          autoFocus={!needsUserId}
          onFocus={(event) => {
            event.target.select();
          }}
          onChange={(event) => {
            setTyped(event.target.value);
            setProblem(null);
          }}
        />
        {assignable ? (
          <div className="flex flex-col gap-1">
            <span className="text-sm font-medium text-foreground">
              {t("integrations.access.title")}
            </span>
            <AccessFields
              selectLabel={t("integrations.access")}
              listLabel={t("integrations.bots")}
              access={access}
              bots={bots}
              labels={labels}
              disabled={busy}
              onChange={setAccess}
            />
          </div>
        ) : null}
        <FormProblem>{failure}</FormProblem>
      </DialogBody>
      <DialogFooter>
        {existing === null ? (
          <DialogCancel disabled={busy} />
        ) : (
          <Button variant="secondary" disabled={busy} onClick={existing.onBack}>
            {t("integrations.back")}
          </Button>
        )}
        <Button type="submit" disabled={busy}>
          {busy && existing !== null
            ? t("integrations.new.checking")
            : t("integrations.new.submit")}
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
  | { readonly kind: "working"; readonly text: PlainKey }
  | { readonly kind: "waiting"; readonly link: api.Attempt }
  | {
      readonly kind: "ready";
      readonly attempt: string;
      readonly identity: string | null;
    }
  | { readonly kind: "failed"; readonly failure: FailureKey };

const STARTING: Step = {
  kind: "working",
  text: "integrations.signIn.preparing",
};

/** What connecting an app did, to say with the account's `name`. */
export interface Done {
  readonly key: "integrations.added" | "integrations.reconnected";
  readonly name: string;
}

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
  busy,
  returnFocus,
  onAddProfile,
  onBusy,
  onDone,
  onClose,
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
  /** A request of it runs, so it stays. */
  readonly busy: boolean;
  readonly returnFocus: RefObject<HTMLElement | null>;
  /** Goes to the form for a new profile instead. */
  readonly onAddProfile: () => void;
  readonly onBusy: (busy: boolean) => void;
  /** It is stored; `oldKept` if the provider still holds the old sign-in. */
  readonly onDone: (done: Done, oldKept: boolean) => void;
  readonly onClose: () => void;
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
  const [failure, setFailure] = useState<FailureKey | null>(null);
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
            setStep({ kind: "failed", failure: providerFailure(error) });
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
      done: Done,
      failed: (failure: FailureKey) => void,
    ) => {
      // From here on leaving must not drop it: the engine may be done.
      live.current = null;
      setSaving(true);
      onBusy(true);
      api.finishConnect(engineKey, attempt, label, access).then(
        (oldKept) => {
          onBusy(false);
          onDone(done, oldKept);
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
      setFailure("integrations.new.provider.back");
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
            {
              key: "integrations.added",
              name: api.accountName({ app: from.account.app, label }),
            },
            false,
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
              failure: "integrations.signIn.failed",
            });
          } else if (reconnect !== null && progress.sameAccount) {
            setStep({
              kind: "working",
              text: "integrations.signIn.reconnecting",
            });
            finish(
              waiting,
              reconnect.label,
              reconnect.botIds,
              {
                key: "integrations.reconnected",
                name: api.accountName(reconnect),
              },
              (reason) => {
                setStep({ kind: "failed", failure: reason });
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
            setStep({ kind: "failed", failure: providerFailure(error) });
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

  const failureNote = failure === null ? null : failureText(failure);

  let title = t("integrations.new.title");
  let description: string | undefined;
  if (reconnect !== null) {
    title = t("integrations.reconnect.named", {
      name: api.accountName(reconnect),
    });
    if (signInAs !== null) {
      description = t("integrations.signIn.as", { identity: signInAs });
    }
  } else if (step.kind === "import") {
    title = t("integrations.new.add", { app: api.appName(step.account.app) });
  } else if (step.kind !== "choose") {
    title = t("integrations.new.connect", { app: name });
  } else if (full) {
    description = t("integrations.full", { max: api.MAX_ACCOUNTS });
  }

  return (
    <DetailPage
      local
      title={title}
      description={description}
      busy={busy}
      returnFocus={returnFocus}
      onClose={onClose}
    >
      {step.kind === "choose" ? (
        <DialogBody>
          {gone ? (
            <Problem>
              {profiles.length > 0
                ? t("integrations.new.provider.gone")
                : t("integrations.new.provider.none")}
            </Problem>
          ) : null}
          {profiles.length > (gone ? 0 : 1) ? (
            <div className="flex flex-col items-start gap-1">
              <label
                htmlFor={profileField}
                className="text-sm font-medium text-foreground"
              >
                {t("integrations.provider")}
              </label>
              <SettingsSelect
                id={profileField}
                value={gone ? "" : profile}
                options={[
                  ...(gone
                    ? [
                        {
                          value: "",
                          label: t("integrations.new.provider.choose"),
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
                      : t(providerFailure(connections.error))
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
                  {t("integrations.new.addPersonal")}
                </Button>
              ) : null}
            </>
          )}
        </DialogBody>
      ) : null}

      {step.kind === "import" ? (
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
          failure={failureNote}
          onSubmit={(label, access, userId) => {
            addExisting(step, label, access, userId);
          }}
        >
          <p role="status" className="text-sm wrap-break-word">
            {step.account.identity === null
              ? t("integrations.new.found.unknown", { detail: step.detail })
              : t("integrations.new.found", { detail: step.detail })}
          </p>
          {twin === undefined ? null : (
            <p className="text-sm wrap-break-word text-muted-foreground">
              {t("integrations.new.found.twin", {
                name: api.accountName(twin),
              })}
            </p>
          )}
        </AccountForm>
      ) : null}

      {step.kind === "working" ? (
        <DialogBody>
          <p role="status" className="text-sm text-muted-foreground">
            {t(step.text)}
          </p>
        </DialogBody>
      ) : null}

      {step.kind === "waiting" ? (
        <DialogBody>
          <ComposioLink
            url={step.link.url}
            label={t("integrations.signIn", { app: name })}
            primary
          />
        </DialogBody>
      ) : null}

      {step.kind === "failed" ? (
        <>
          <DialogBody>
            <Problem>{failureText(step.failure)}</Problem>
          </DialogBody>
          <DialogFooter>
            {reconnect === null ? (
              <Button
                variant="secondary"
                onClick={() => {
                  abandon();
                  setApp(null);
                  setStep({ kind: "choose" });
                }}
              >
                {t("integrations.signIn.otherApp")}
              </Button>
            ) : null}
            {app === null ? null : (
              <Button
                onClick={() => {
                  begin(app);
                }}
              >
                {t("common.tryAgain")}
              </Button>
            )}
          </DialogFooter>
        </>
      ) : null}

      {step.kind === "ready" && app !== null ? (
        known !== undefined ? (
          <>
            <DialogBody>
              <p role="status" className="text-sm wrap-break-word">
                {t("integrations.signIn.known", {
                  identity: identity ?? "",
                  name: api.accountName(known),
                })}
              </p>
            </DialogBody>
            <DialogFooter>
              <DialogCancel>{t("common.close")}</DialogCancel>
              <Button
                onClick={() => {
                  begin(app);
                }}
              >
                {t("integrations.signIn.otherAccount")}
              </Button>
            </DialogFooter>
          </>
        ) : (
          <AccountForm
            app={app}
            accounts={accounts}
            bots={bots}
            labels={labels}
            botId={botId}
            assignable={reconnect === null}
            existing={null}
            busy={saving}
            failure={failureNote}
            onSubmit={(label, access) => {
              setFailure(null);
              finish(
                step.attempt,
                label,
                access,
                {
                  key: "integrations.added",
                  name: api.accountName({ app: app.slug, label }),
                },
                setFailure,
              );
            }}
          >
            <p role="status" className="text-sm wrap-break-word">
              {identity === null
                ? t("integrations.signIn.done.unknown", { app: name })
                : t("integrations.signIn.done", { identity })}
            </p>
            {reconnect === null ? null : (
              <p className="text-sm wrap-break-word text-warning">
                {t("integrations.signIn.unconfirmed")}
              </p>
            )}
          </AccountForm>
        )
      ) : null}
    </DetailPage>
  );
}
