import { Check, Ellipsis, MessageCircle } from "lucide-react";
import { useMemo, useRef, useState } from "react";

import { t, tx } from "../../i18n";
import {
  Button,
  Dialog,
  SettingsGroup,
  SettingsSection,
  SettingsSelect,
  Tooltip,
  useQuickActions,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { PickerChoice, PickerFrame, usePickerSearch } from "../chat/Picker";
import { reveal } from "../chat/text";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import { searchKey } from "../roster/TreeDialogModel";
import { useWide } from "../shell/useWide";
import { handle } from "./address";
import { BotAccess, type Choice } from "./BotAccess";
import { ConfirmEnding, endings, type AskedEnding } from "./ContactActions";
import { PersonHeading } from "./ProfileAvatar";
import {
  MAX_ROOM_BOTS,
  type Contact,
  type PeopleApi,
  type SocialAction,
} from "./types";

interface Props {
  readonly api: PeopleApi;
  readonly contact: Contact;
  readonly bots: readonly Bot[];
  readonly done: () => void;
}

function MoreActions({
  contact,
  disabled,
  onConfirm,
}: {
  readonly contact: Contact;
  readonly disabled: boolean;
  readonly onConfirm: (op: AskedEnding["op"]) => void;
}) {
  const { open, menu } = useQuickActions();
  const trigger = useRef<HTMLButtonElement>(null);
  const [asked, setAsked] = useState<AskedEnding | null>(null);
  return (
    <>
      <Tooltip label={t("people.contact.more")}>
        {(props) => (
          <Button
            {...props}
            ref={trigger}
            variant="ghost"
            size="icon"
            aria-haspopup="menu"
            disabled={disabled}
            onClick={(event) => {
              open(event, () =>
                endings(contact, (op) => {
                  setAsked({ contact, op });
                }),
              );
            }}
          >
            <Ellipsis aria-hidden="true" className="size-5" />
          </Button>
        )}
      </Tooltip>
      {menu}
      <ConfirmEnding
        asked={asked}
        disabled={disabled}
        onConfirm={({ op }) => {
          onConfirm(op);
        }}
        onClose={() => {
          setAsked(null);
        }}
        onReturnFocus={() => {
          trigger.current?.focus({ preventScroll: true });
        }}
      />
    </>
  );
}

/** Also used by the sender picker, where labels must be plain strings. */
function botNames(bots: readonly Pick<Bot, "id" | "name">[]) {
  return botLabels(
    bots.map(({ id, name }) => ({
      id,
      name: reveal(name, true)
        .map((part) => (part.hidden ? part.code : part.text))
        .join(""),
    })),
  );
}

function ShareBots({
  api,
  contact,
  choices,
}: Pick<Props, "api" | "contact"> & { readonly choices: readonly Choice[] }) {
  const wide = useWide();
  const trigger = useRef<HTMLButtonElement>(null);
  const [selected, setSelected] = useState<readonly Choice[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const filter = usePickerSearch(wide, selected?.length ?? 0);
  if (selected === null && choices.length === 0) return null;

  // Never silently submit a subset or substitute a newly numbered namesake.
  const sameChoice = (a: Choice, b: Choice) =>
    a.id === b.id && a.name === b.name && a.label === b.label;
  const stale =
    selected?.some((bot) => !choices.some((item) => sameChoice(item, bot))) ??
    false;
  const term = selected ? searchKey(filter.query) : "";
  const matches =
    filter.selectedOnly && selected
      ? selected
      : !term
        ? choices
        : choices.filter(({ label }) => searchKey(label).includes(term));
  const hidden =
    !filter.selectedOnly && (term || stale)
      ? selected?.filter(
          (bot) => !matches.some((item) => sameChoice(item, bot)),
        )
      : null;
  function cancel() {
    if (!api.busy) setSelected(null);
  }
  function rows(items: readonly Choice[], selection: readonly Choice[]) {
    return items.map((bot) => {
      const checked = selection.some((item) => sameChoice(item, bot));
      return (
        <PickerChoice
          key={bot.id}
          label={bot.label}
          avatar={<BotAvatar name={bot.name} botId={bot.id} />}
          checked={checked}
          disabled={
            api.busy || stale || (!checked && selection.length >= MAX_ROOM_BOTS)
          }
          onSelect={() => {
            setSelected(
              checked
                ? selection.filter(({ id }) => id !== bot.id)
                : [...selection, bot],
            );
            if (filter.selectedOnly) filter.continueSearch();
          }}
        />
      );
    });
  }
  async function share(selection: readonly Choice[]) {
    setProblem(null);
    try {
      await api.social(
        {
          op: "grant",
          user: contact.id,
          bot_ids: selection.map(({ id }) => id),
        },
        setProblem,
      );
      setSelected((current) => (current === selection ? null : current));
    } catch {
      // `setProblem` tells why here; keep the selection for review.
    }
  }
  return (
    <>
      {choices.length > 0 ? (
        <Button
          ref={trigger}
          variant="secondary"
          className="rounded-full px-6"
          aria-haspopup="dialog"
          disabled={api.busy}
          onClick={() => {
            filter.searchFor("");
            setProblem(null);
            setSelected([]);
          }}
        >
          {t("people.share")}
        </Button>
      ) : null}
      <Dialog
        open={selected !== null}
        onOpenChange={(shown) => {
          if (!shown) cancel();
        }}
      >
        {selected ? (
          <PickerFrame
            title={t("people.share.title", {
              person: handle(contact.username),
            })}
            count={
              <span role="status">
                {t("people.share.count", {
                  count: selected.length,
                  limit: MAX_ROOM_BOTS,
                })}
              </span>
            }
            group={t("people.share.bots")}
            wide={wide}
            disabled={api.busy}
            rowCount={choices.length}
            searchLabel={t("people.share.search")}
            filter={filter}
            onBack={cancel}
            trigger={trigger}
            rows={
              <>
                {matches.length > 0 ? (
                  <ul aria-label={t("people.share.mine")}>
                    {rows(matches, selected)}
                  </ul>
                ) : (
                  <p
                    role="status"
                    className="
                      px-2 py-4 text-center text-base text-muted-foreground
                    "
                  >
                    {t(
                      choices.length
                        ? "people.share.noMatch"
                        : "people.share.none",
                    )}
                  </p>
                )}
                {hidden?.length ? (
                  <>
                    <p className="px-2 py-1 text-base text-muted-foreground">
                      {t("people.share.selected")}
                    </p>
                    <ul aria-label={t("people.share.selected")}>
                      {rows(hidden, selected)}
                    </ul>
                  </>
                ) : null}
              </>
            }
          >
            <div
              className="
                shrink-0 border-t border-border px-4 py-3
                phone-stage:py-1
                recipient-short:max-lg:py-0
              "
            >
              {stale && !api.busy ? (
                <p role="alert" className="pb-2 text-base text-destructive">
                  {t("people.share.changed")}
                </p>
              ) : problem !== null ? (
                <p role="alert" className="pb-2 text-base text-destructive">
                  {problem}
                </p>
              ) : null}
              <div className="grid grid-cols-2 gap-2">
                <Button
                  className="text-base"
                  variant="secondary"
                  disabled={api.busy}
                  onClick={cancel}
                >
                  {t("people.cancel")}
                </Button>
                <Button
                  className="text-base"
                  disabled={api.busy || stale || selected.length === 0}
                  onClick={() => {
                    void share(selected);
                  }}
                >
                  {t("people.share.confirm")}
                </Button>
              </div>
            </div>
          </PickerFrame>
        ) : null}
      </Dialog>
    </>
  );
}

function FriendBots({
  api,
  contact,
  available,
  ask,
}: Pick<Props, "api" | "contact"> & {
  readonly available: readonly Choice[];
  readonly ask: (remote: number, sending: number | null) => void;
}) {
  const [sender, setSender] = useState<number | null>(null);
  const [selected, setSelected] = useState<readonly Choice[] | null>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const names = useMemo(() => botNames(contact.bots), [contact.bots]);
  const multiple = sender === null && contact.bots.length >= 2;
  // A revoked sender must not silently turn a delegated question into my own.
  const missing = sender !== null && !available.some(({ id }) => id === sender);
  // A refresh must not shrink the audience or renumber a selected namesake.
  const stale =
    selected !== null &&
    (!multiple ||
      selected.some(
        ({ id, name, label }) =>
          names.get(id) !== label ||
          !contact.bots.some((bot) => bot.id === id && bot.name === name),
      ));
  function askTogether(bots: readonly Choice[]) {
    const bot_ids = bots.map(({ id }) => id).sort((a, b) => a - b);
    // Keep the choices available if the workspace reports a refusal.
    api
      .social({
        op: "chat",
        direct: true,
        title: "",
        members: [{ user: contact.id, bot_id: null, bot_ids }],
        bot_id: null,
      })
      .catch(() => undefined);
  }
  return (
    <>
      {contact.bots.length > 0 || selected !== null ? (
        <SettingsSection
          title={
            sender === null
              ? t("people.ask.private", { person: handle(contact.username) })
              : t("people.share.by", { person: handle(contact.username) })
          }
        >
          <SettingsGroup layout="list">
            {available.length > 0 || missing ? (
              <div className="flex flex-wrap items-center gap-2 px-1 text-sm">
                <span className="font-medium">{t("people.ask.as")}</span>
                <SettingsSelect
                  aria-label={t("people.ask.as")}
                  disabled={api.busy || selected !== null}
                  value={sender ?? ""}
                  options={[
                    { value: "", label: t("people.ask.as.myself") },
                    ...available.map(({ id, label }) => ({ value: id, label })),
                    ...(missing
                      ? [
                          {
                            value: sender,
                            label: t("people.ask.as.gone"),
                            disabled: true,
                          },
                        ]
                      : []),
                  ]}
                  onValueChange={(value) => {
                    setSender(value === "" ? null : Number(value));
                  }}
                />
                {missing ? (
                  <p role="alert" className="text-destructive">
                    {t("people.ask.as.goneNote")}
                  </p>
                ) : null}
              </div>
            ) : null}
            {multiple || selected !== null ? (
              <div
                role="group"
                aria-label={t("people.ask.several")}
                className="flex flex-col gap-2"
                onKeyDown={(event) => {
                  if (selected !== null && event.key === "Escape") {
                    event.stopPropagation();
                    setSelected(null);
                    toggle.current?.focus();
                  }
                }}
              >
                <Button
                  ref={toggle}
                  variant="secondary"
                  className="self-start rounded-full"
                  aria-expanded={selected !== null}
                  disabled={api.busy}
                  onClick={() => {
                    setSelected(selected === null ? [] : null);
                  }}
                >
                  {t(
                    selected === null ? "people.ask.several" : "people.cancel",
                  )}
                </Button>
                {selected !== null ? (
                  <>
                    {stale ? (
                      <p role="alert" className="text-sm text-destructive">
                        {t("people.ask.changed")}
                      </p>
                    ) : null}
                    <div
                      className="
                        flex flex-col gap-1
                        lg:max-h-screen lg:overflow-y-auto
                      "
                    >
                      {contact.bots.map(({ id, name }) => {
                        const label = names.get(id) ?? name;
                        const pressed = selected.some((bot) => bot.id === id);
                        return (
                          <Button
                            key={id}
                            variant={pressed ? "secondary" : "ghost"}
                            className="
                              shrink-0 gap-3 text-left whitespace-normal
                            "
                            aria-pressed={pressed}
                            disabled={
                              api.busy ||
                              stale ||
                              (!pressed && selected.length >= MAX_ROOM_BOTS)
                            }
                            onClick={() => {
                              setSelected(
                                pressed
                                  ? selected.filter((bot) => bot.id !== id)
                                  : [...selected, { id, name, label }],
                              );
                            }}
                          >
                            <BotAvatar name={name} />
                            <bdi className="min-w-0 flex-1 wrap-anywhere">
                              {label}
                            </bdi>
                            {pressed ? (
                              <Check aria-hidden="true" className="size-4" />
                            ) : null}
                          </Button>
                        );
                      })}
                    </div>
                    <Button
                      disabled={api.busy || stale || selected.length < 2}
                      onClick={() => {
                        askTogether(selected);
                      }}
                    >
                      {selected.length < 2
                        ? t("people.ask.start")
                        : t("people.ask.startWith", { count: selected.length })}
                    </Button>
                  </>
                ) : null}
              </div>
            ) : null}
            {selected === null
              ? contact.bots.map(({ id, name }) => {
                  const label = names.get(id) ?? name;
                  return (
                    <Button
                      key={id}
                      variant="ghost"
                      className="
                        w-full gap-3 rounded-xl px-1 py-2 text-left
                        whitespace-normal text-foreground
                      "
                      disabled={api.busy || missing}
                      onClick={() => {
                        ask(id, sender);
                      }}
                    >
                      <BotAvatar name={name} size="lg" />
                      <span className="min-w-0 flex-1 text-base wrap-anywhere">
                        {tx("people.ask.bot", { name: <bdi>{label}</bdi> })}
                      </span>{" "}
                      <span
                        className="
                          shrink-0 rounded-full bg-secondary px-3 py-1
                          text-secondary-foreground
                        "
                      >
                        {sender === null ? "1:1" : t("people.ask.shared")}
                      </span>
                    </Button>
                  );
                })
              : null}
          </SettingsGroup>
        </SettingsSection>
      ) : null}
      <BotAccess api={api} contact={contact} available={available} />
    </>
  );
}

export function ContactDetail({ api, contact, bots, done }: Props) {
  const { id: user, relation } = contact;
  const { choices, available } = useMemo(() => {
    const choices: Choice[] = [];
    const available: Choice[] = [];
    if (relation === "friend") {
      const mine = botNames(bots);
      const shared = new Set(contact.sharing.map(({ bot_id }) => bot_id));
      for (const { id, name } of bots) {
        const list = shared.has(id) ? available : choices;
        list.push({ id, name, label: mine.get(id) ?? name });
      }
    }
    return { choices, available };
  }, [bots, contact.sharing, relation]);
  async function act(action: SocialAction) {
    try {
      await api.social(action);
      if (action.op !== "accept" && action.op !== "chat") done();
    } catch {
      // The workspace shows the failure. Destructive actions ask again on retry.
    }
  }
  function chat(remote: number | null, sending: number | null) {
    void act({
      op: "chat",
      title: "",
      members: [{ user, bot_id: remote }],
      bot_id: sending,
      ...(remote !== null && sending === null ? { direct: true } : {}),
    });
  }
  return (
    <>
      <PersonHeading person={contact} />
      <div className="flex flex-wrap items-center justify-center gap-2">
        {relation === "friend" ? (
          <>
            <Button
              className="rounded-full px-6"
              disabled={api.busy}
              onClick={() => {
                chat(null, null);
              }}
            >
              <MessageCircle aria-hidden="true" className="size-4" />{" "}
              {t("people.message")}
            </Button>
            <ShareBots api={api} contact={contact} choices={choices} />
          </>
        ) : relation === "incoming" ? (
          <>
            <Button
              disabled={api.busy}
              onClick={() => {
                void act({ op: "accept", user });
              }}
            >
              {t("people.accept")}
            </Button>
            <Button
              variant="secondary"
              disabled={api.busy}
              onClick={() => {
                void act({ op: "reject", user });
              }}
            >
              {t("people.decline")}
            </Button>
          </>
        ) : (
          <Button
            variant="secondary"
            disabled={api.busy}
            onClick={() => {
              void act({
                op: relation === "blocked" ? "unblock" : "remove",
                user,
              });
            }}
          >
            {t(
              relation === "blocked"
                ? "people.unblock"
                : "people.cancelRequest",
            )}
          </Button>
        )}
        {relation !== "blocked" ? (
          <MoreActions
            contact={contact}
            disabled={api.busy}
            onConfirm={(op) => {
              void act({ op, user });
            }}
          />
        ) : null}
      </div>
      {relation === "friend" ? (
        <FriendBots
          api={api}
          contact={contact}
          available={available}
          ask={chat}
        />
      ) : null}
    </>
  );
}
