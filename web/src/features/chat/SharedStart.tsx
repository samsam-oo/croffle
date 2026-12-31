import { useEffect, useId, useMemo, useState } from "react";

import { t, type PlainKey } from "../../i18n";
import { Button, cn, Input } from "../../ui";
import type { ChatTree } from "../connection";
import { openThread, roomInArchive } from "../people/People";
import { olderServers, suggestChat, type ChatSuggestion } from "../people/api";
import { freshChat, type PeopleApi, type Seat } from "../people/types";
import { ExistingChat } from "./ExistingChat";
import type { FriendPick, Recipients } from "./recipients";
import { byteLength } from "./text";

interface Audience {
  readonly engineKey: string;
  readonly members: readonly Seat[];
}

/** Only opens a conversation. There is no access to the private composer. */
export function SharedStart({
  engineKey,
  tree,
  people,
  picks,
  bots,
  unavailable,
  online,
  onBack,
  name,
  onName,
}: {
  readonly engineKey: string;
  readonly tree: ChatTree | undefined;
  readonly people: PeopleApi;
  readonly picks: readonly FriendPick[];
  readonly bots: Recipients;
  readonly unavailable: boolean;
  readonly online: boolean;
  readonly onBack: (() => void) | undefined;
  readonly name: string;
  readonly onName: (name: string) => void;
}) {
  const titleError = useId();
  // Use the checked IDs, not contact objects replaced by directory polls.
  const others = useMemo(
    () =>
      picks
        .filter(({ botId }) => botId === null)
        .map(({ owner: user }) => ({
          user,
          bot_ids: picks.flatMap(({ owner, botId }) =>
            owner === user && botId !== null ? [botId] : [],
          ),
        })),
    [picks],
  );
  const group = others.length > 1;
  const title = group ? name.trim() : "";
  const tooLong = title !== "" && byteLength(title) > 120;
  const me = people.accounts.me.id;
  const audience = useMemo<Audience | null>(
    () =>
      online && !unavailable
        ? { engineKey, members: [{ user: me, bot_ids: bots }, ...others] }
        : null,
    [engineKey, me, bots, others, online, unavailable],
  );
  const [match, setMatch] = useState<{
    audience: Audience;
    room: ChatSuggestion;
  } | null>(null);
  const [error, setError] = useState<{
    audience: Audience;
    /** What the directory says of it; null when it says nothing. */
    message: string | null;
    /** The key of that message, which follows the language. */
    key?: PlainKey | undefined;
  } | null>(null);

  useEffect(() => {
    if (!audience) return;
    const controller = new AbortController();
    void suggestChat(audience.engineKey, audience.members, controller.signal)
      .then((room) => {
        if (room && !controller.signal.aborted) setMatch({ audience, room });
      })
      .catch(() => {
        // An unavailable suggestion never blocks starting a new chat.
        if (!controller.signal.aborted) setMatch(null);
      });
    return () => {
      controller.abort();
    };
  }, [audience]);

  const suggestion = match?.audience === audience ? match.room : null;
  const archived = useMemo(
    () => suggestion !== null && roomInArchive(tree, suggestion.id),
    [tree, suggestion],
  );

  function start() {
    if (!audience) return;
    setError(null);
    void people
      .social(freshChat(others, bots, title), (message, key) => {
        setError({ audience, message, key });
      })
      .catch((reason: unknown) => {
        const names = olderServers(reason);
        setError((current) =>
          names
            ? { audience, message: t("people.expand.older", { names }) }
            : (current ?? { audience, message: null }),
        );
      });
  }

  return (
    <div
      className="
        flex min-w-0 shrink-0 flex-col gap-2 border-t border-border px-4 py-3
        text-sm
        phone-stage:py-1
        recipient-short:gap-1 recipient-short:py-1
      "
    >
      {group ? (
        <Input
          compact
          aria-label={t("composer.shared.name")}
          placeholder={t("composer.shared.name")}
          value={name}
          onChange={(event) => {
            setError(null);
            onName(event.target.value);
          }}
          autoComplete="off"
          maxLength={120}
          disabled={people.busy}
          aria-invalid={tooLong}
          aria-describedby={tooLong ? titleError : undefined}
        />
      ) : null}
      {tooLong ? (
        <p id={titleError} role="alert" className="text-destructive">
          {t("composer.shared.nameTooLong")}
        </p>
      ) : null}
      {unavailable ? (
        <p role="alert" className="text-destructive">
          {t("composer.shared.botGone")}
        </p>
      ) : error?.audience === audience ? (
        <p role="alert" className="text-destructive">
          {error.key === undefined
            ? (error.message ?? t("composer.shared.failed"))
            : t(error.key)}
        </p>
      ) : null}
      {suggestion !== null && !archived ? (
        <ExistingChat
          title={suggestion.title}
          disabled={people.busy}
          onOpen={() => {
            openThread(suggestion.id);
          }}
        />
      ) : null}
      <div className={cn("grid gap-2", onBack && "grid-cols-2")}>
        {onBack ? (
          <Button
            variant="secondary"
            disabled={online && people.busy}
            onClick={onBack}
          >
            {t("composer.recipients.cancel")}
          </Button>
        ) : null}
        <Button
          className="min-w-0 px-2 whitespace-normal"
          disabled={!audience || people.busy || tooLong}
          onClick={start}
        >
          {t("composer.shared.start")}
        </Button>
      </div>
    </div>
  );
}
