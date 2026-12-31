import { Check, Copy } from "lucide-react";
import { useCallback, useLayoutEffect, useMemo, useRef, useState } from "react";

import { inDesktopApp, subscribeShowNode } from "./desktop";
import { useAiState } from "./features/ai/ChatAi";
import { BotPictures } from "./features/bots/BotPictures";

import { forgetManageFlows } from "./features/chat/manageFlow";
import { ConsentPage } from "./features/connect/ConsentPage";
import {
  useEngine,
  type Bot,
  type ChatTree,
  type Engine,
} from "./features/connection";
import { JoinPage } from "./features/pairing/JoinPage";
import { LinkEntry, RetryLink } from "./features/pairing/LinkEntry";
import { PairingPage } from "./features/pairing/PairingPage";
import { SessionEnded } from "./features/pairing/SessionEnded";
import {
  usePairingOffer,
  type OpenedLink,
} from "./features/pairing/usePairingOffer";
import { friendFragment } from "./features/people/address";
import { useQuickChatOpen } from "./features/quickChat/useQuickChatOpen";
import { recipients } from "./features/roster/explorer";
import { NotificationBanner } from "./features/settings/NotificationBanner";
import { NotificationFailureCard } from "./features/settings/NotificationFailureCard";
import { useNotificationOpen } from "./features/settings/notificationOpen";
import { settingsRevisions } from "./features/settings/revisions";
import { TelemetryNotice } from "./features/settings/TelemetryNotice";
import {
  useNotifications,
  type Notifications,
} from "./features/settings/useNotifications";
import { useTelemetry } from "./features/settings/useTelemetry";
import { useQuickChatShortcut } from "./features/settings/useQuickChatShortcut";
import { ConnectionStatus } from "./features/shell/ConnectionStatus";
import { CroffleMark } from "./features/shell/CroffleMark";
import { Controls } from "./features/shell/Controls";
import {
  navigate,
  parseRouteId,
  useCleanAddress,
} from "./features/shell/navigation";
import { ThemeToggle } from "./features/shell/ThemeToggle";
import { Workspace, useOpenChat } from "./features/shell/Workspace";
import { useTheme, type ThemeControls } from "./features/theme/useTheme";
import { t, useLocale } from "./i18n";
import { useEngineLanguage } from "./language";
import { setupTakesPairingLink, useServerReady } from "./server";
import { Button, ContextMenu, Input, WindowDragStrip } from "./ui";

/**
 * The bots of the chat a live alert is about, named as in the chat list, the
 * lead first, or that it is with friends; none while the tree loads or
 * without that chat.
 */
function alertRecipients(
  sessionId: string | undefined,
  tree: ChatTree | null,
  bots: readonly Bot[],
) {
  const id = parseRouteId(sessionId ?? null);
  const chat =
    id === null ? undefined : tree?.chats.find((entry) => entry.id === id);
  return chat === undefined
    ? { names: [], botIds: [] }
    : {
        ...recipients(chat, new Map(bots.map((bot) => [bot.id, bot.name]))),
        friends: chat.room !== undefined,
      };
}

/**
 * `pairingLink` is the `#pair=` value the page was opened with, already
 * removed from the address bar, or null. `connectRequest` is likewise the
 * `#connect=` value: an app waiting for the user's answer. It is kept only
 * here, also while this browser pairs first.
 */
export default function App({
  pairingLink = null,
  connectRequest = null,
  notificationLink = null,
}: {
  readonly pairingLink?: string | null;
  readonly connectRequest?: string | null;
  readonly notificationLink?: string | null;
}) {
  // Another language renders everything again and keeps what is open.
  useLocale();
  useCleanAddress();
  useServerReady();
  const engine = useEngine();
  useEngineLanguage(engine);
  const theme = useTheme();
  const shortcutProblem = useQuickChatShortcut(
    engine.key !== "" &&
      engine.status !== "unpaired" &&
      engine.status !== "pairing" &&
      engine.status !== "suspended" &&
      engine.status !== "replaced",
  );
  const offer = usePairingOffer(engine, pairingLink);
  const notifications = useNotifications(
    engine.key,
    engine.status === "online",
  );
  // A link opened before pairing waits for the first key only. After that,
  // remount the whole workspace, even if every numeric ID happens to match.
  // Use a local generation rather than the secret as a React key.
  const [session, setSession] = useState({ key: engine.key, generation: 0 });
  if (session.key !== engine.key) {
    setSession({
      key: engine.key,
      generation: session.generation + (session.key === "" ? 0 : 1),
    });
  }
  useLayoutEffect(() => {
    if (session.generation === 0) return;
    forgetManageFlows(session.key);
    navigate("chat", null, "replace");
    navigate("settings", null, "replace");
  }, [session.generation, session.key]);

  return (
    <>
      <BotPictures key={session.generation} engine={engine}>
        <Session
          engine={engine}
          theme={theme}
          offer={offer}
          notifications={notifications}
          shortcutProblem={shortcutProblem}
          connectRequest={session.generation === 0 ? connectRequest : null}
          notificationLink={session.generation === 0 ? notificationLink : null}
        />
      </BotPictures>
      <ContextMenu />
    </>
  );
}

/** A shared address may open on the other person's server. Never ask for
 * pairing credentials there to send a request from a different server. */
function FriendAddress({ address }: { readonly address: string }) {
  const [state, setState] = useState<"ready" | "copied" | "manual">("ready");
  async function copy() {
    try {
      await navigator.clipboard.writeText(address);
      setState("copied");
    } catch {
      setState("manual");
    }
  }
  return (
    <main
      className="
        flex min-h-0 flex-1 overflow-y-auto edge-top edge-right edge-bottom
        edge-left px-6 py-12
      "
    >
      <div
        className="
          m-auto flex w-full pairing-width flex-col items-center gap-5
          text-center
        "
      >
        <CroffleMark size="lg" />
        <div className="flex w-full flex-col gap-2">
          <h1 className="text-2xl font-semibold tracking-tight">
            {t("app.friend.title")}
          </h1>
          <bdi
            dir="ltr"
            className="text-lg font-medium wrap-anywhere select-all"
          >
            {address}
          </bdi>
          <p className="text-sm text-muted-foreground">
            {t("app.friend.hint")}
          </p>
        </div>
        {state === "manual" ? (
          <Input
            aria-label={t("app.friend.copyManually")}
            autoFocus
            readOnly
            value={address}
            onFocus={(event) => {
              event.currentTarget.select();
            }}
          />
        ) : (
          <Button
            aria-live="polite"
            className="w-full rounded-xl text-base"
            onClick={() => {
              void copy();
            }}
          >
            {state === "copied" ? (
              <>
                <Check aria-hidden="true" className="size-4" />{" "}
                {t("app.friend.copied")}
              </>
            ) : (
              <>
                <Copy aria-hidden="true" className="size-4" />{" "}
                {t("app.friend.copy")}
              </>
            )}
          </Button>
        )}
      </div>
    </main>
  );
}

function NodePairingNotice() {
  const [requested, setRequested] = useState(false);
  useLayoutEffect(
    () =>
      subscribeShowNode(() => {
        setRequested(true);
      }),
    [],
  );
  return requested ? (
    <p role="status" className="px-6 py-3 text-center text-sm">
      {t("app.pairFirst")}
    </p>
  ) : null;
}

function Session({
  engine,
  theme: appearance,
  offer,
  notifications,
  shortcutProblem,
  connectRequest,
  notificationLink,
}: {
  readonly engine: Engine;
  readonly theme: ThemeControls;
  readonly offer: OpenedLink;
  readonly notifications: Notifications;
  readonly shortcutProblem: string | null;
  readonly connectRequest: string | null;
  readonly notificationLink: string | null;
}) {
  const [connecting, setConnecting] = useState(connectRequest);
  const { status } = engine;
  const unpaired = status === "unpaired" || status === "pairing";
  const openingLink = status === "pairing" || offer.pending;
  const friend =
    unpaired &&
    !openingLink &&
    connecting === null &&
    window.location.pathname === "/chats/people"
      ? friendFragment(window.location.hash)
      : null;
  const revisions = useMemo(
    () => settingsRevisions(engine.events),
    [engine.events],
  );
  const telemetry = useTelemetry(
    engine.key,
    status === "online",
    revisions.telemetry,
  );
  const notificationOpen = useNotificationOpen(
    engine,
    notifications.platform,
    notificationLink,
  );
  // An answer still on its way must not go to a pairing that came after it.
  const latestKey = useRef(engine.key);
  useLayoutEffect(() => {
    latestKey.current = engine.key;
    return () => {
      latestKey.current = "";
    };
  }, [engine.key]);
  const isCurrent = useCallback((key: string) => latestKey.current === key, []);
  useQuickChatOpen(engine);
  const chat = useOpenChat(engine);
  const { banner } = notifications;
  const alertChat = banner?.session_id;
  const bannerRecipients = useMemo(
    () => alertRecipients(alertChat, chat.tree, engine.bots),
    [alertChat, chat.tree, engine.bots],
  );
  const ai = useAiState(
    engine.key,
    status === "online",
    revisions.ai,
    revisions.aiRuns,
    engine.bots,
  );

  return (
    <div
      className="
        relative app-viewport flex flex-col overflow-clip bg-background
        font-sans text-foreground
      "
    >
      {shortcutProblem !== null ? (
        <p role="alert" className="px-6 py-3 text-sm text-destructive">
          {shortcutProblem}
        </p>
      ) : null}
      {engine.linkRetry ? (
        <RetryLink attempt={engine.linkRetry} />
      ) : engine.invitation ? (
        <JoinPage invitation={engine.invitation} />
      ) : status === "suspended" || status === "replaced" ? (
        <SessionEnded engine={engine} offer={offer} />
      ) : friend !== null ? (
        <FriendAddress key={friend} address={friend} />
      ) : unpaired && connecting === null && setupTakesPairingLink() ? (
        <LinkEntry
          pairing={openingLink}
          need={engine.linkNeed ?? null}
          error={engine.error}
        />
      ) : unpaired ? (
        <PairingPage
          pairing={openingLink}
          error={engine.error}
          connecting={connecting !== null}
          onPair={engine.pair}
          corner={
            <ThemeToggle
              choice={appearance.choice}
              onToggle={appearance.toggleTheme}
            />
          }
        />
      ) : connecting !== null ? (
        <ConsentPage
          deviceKey={engine.key}
          request={connecting}
          onLeave={(url) => {
            // Replaces this page, so Back never returns to a used request.
            window.location.replace(url);
          }}
          onClose={() => {
            setConnecting(null);
          }}
        />
      ) : engine.key === "" ? (
        // The stored key still loads: whether this browser is paired, and so
        // which page to show, is not known yet.
        <ConnectionStatus status={status} />
      ) : (
        <Workspace
          engine={engine}
          offer={offer}
          ai={ai}
          chat={chat}
          appBadge={notifications.appBadge}
          prompt={<TelemetryNotice telemetry={telemetry} />}
          controls={(botId, people, peopleNotice) => (
            <Controls
              engine={engine}
              people={people}
              peopleNotice={peopleNotice}
              telemetry={telemetry}
              notifications={notifications}
              aiRevision={revisions.ai}
              approvalsRevision={revisions.approvals}
              permissionsRevision={revisions.permissions}
              askingRevision={revisions.asking}
              learningRevision={revisions.learning}
              imagesRevision={revisions.images}
              mcpRevision={revisions.mcp}
              integrationsRevision={revisions.integrations}
              channelsRevision={revisions.channels}
              botId={botId}
              onAccountsChanged={() => {
                void ai.reload();
              }}
              theme={appearance}
            />
          )}
        />
      )}
      {banner !== null ? (
        <NotificationBanner
          alert={banner}
          dismiss={() => {
            notifications.dismiss(banner);
          }}
          hold={(held) => {
            notifications.hold(banner, held);
          }}
          {...bannerRecipients}
          engine={engine}
          isCurrent={isCurrent}
        />
      ) : null}
      <NotificationFailureCard {...notificationOpen} />
      {unpaired && inDesktopApp() ? <NodePairingNotice /> : null}
      <WindowDragStrip />
    </div>
  );
}
