import { Copy, DoorOpen, Link, QrCode, Share2, X } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { renderSVG } from "uqr";

import { t, type PlainKey } from "../../i18n";
import {
  BottomSheetContent,
  Button,
  Dialog,
  DialogClose,
  DialogContent,
  DialogTitle,
  DialogTrigger,
  Input,
  Tooltip,
} from "../../ui";
import { PlainText } from "../chat/PlainText";
import { navigate } from "../shell/navigation";
import { useWide } from "../shell/useWide";
import { friendInput, friendLink } from "./address";
import { ProfileAvatar } from "./ProfileAvatar";
import type { PeopleApi, User } from "./types";

function FriendPanel({
  title,
  close,
  children,
}: {
  readonly title: string;
  readonly close: () => void;
  readonly children: ReactNode;
}) {
  const wide = useWide();
  const header = (
    <DialogTitle
      className="
        col-start-1 row-start-1 flex min-h-8 items-center pr-12 text-xl
        max-lg:ml-4
      "
    >
      {title}
    </DialogTitle>
  );
  if (wide)
    return (
      <DialogContent
        aria-describedby={undefined}
        className="mcp-dialog-width gap-4 pt-4"
      >
        {header}
        {children}
      </DialogContent>
    );
  return (
    <BottomSheetContent
      aria-describedby={undefined}
      onDismiss={close}
      className="detail-sheet-height"
    >
      <div className="grid min-h-0 grid-cols-1">
        {header}
        <div
          className="
            min-h-0 scroll-bottom overflow-y-auto overscroll-contain px-4 pt-4
          "
        >
          {children}
        </div>
        {/* Keep Close beside the title but after the form in focus order. */}
        <DialogClose asChild>
          <Button
            variant="ghost"
            size="icon"
            aria-label={t("common.close")}
            className="
              col-start-1 row-start-1 mr-2 self-center justify-self-end
              pointer-coarse:mr-0
            "
          >
            <X aria-hidden="true" className="size-4" />
          </Button>
        </DialogClose>
      </div>
    </BottomSheetContent>
  );
}

export function FriendAddress({
  me,
  domain,
}: {
  readonly me: User;
  readonly domain: string;
}) {
  const [open, setOpen] = useState(false);
  const address = `${me.username}@${domain}`;
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <Tooltip label={t("people.address.qr")} align="end">
        {(trigger) => (
          <DialogTrigger asChild>
            <Button {...trigger} variant="ghost" size="icon">
              <QrCode aria-hidden="true" className="size-5" />
            </Button>
          </DialogTrigger>
        )}
      </Tooltip>
      {open ? (
        <FriendPanel
          title={t("people.address.qr")}
          close={() => {
            setOpen(false);
          }}
        >
          <ShareAddress key={address} me={me} address={address} />
        </FriendPanel>
      ) : null}
    </Dialog>
  );
}

function FriendActions({ children }: { readonly children: ReactNode }) {
  return (
    <div className="grid w-full grid-cols-2 gap-2 border-t border-border pt-4">
      {children}
    </div>
  );
}

function ShareAddress({
  me,
  address,
}: {
  readonly me: User;
  readonly address: string;
}) {
  const link = friendLink(address);
  const qr = useMemo(() => {
    const svg = renderSVG(link, { border: 4, ecc: "M" });
    return `data:image/svg+xml,${encodeURIComponent(svg)}`;
  }, [link]);
  const [notice, setNotice] = useState<PlainKey | null>(null);
  const [manual, setManual] = useState("");
  async function copy(value: string) {
    setNotice(null);
    try {
      await navigator.clipboard.writeText(value);
      setManual("");
      setNotice(
        value === address
          ? "people.address.copied"
          : "people.address.linkCopied",
      );
    } catch {
      setManual(value);
      setNotice("people.address.copyFailed");
    }
  }
  async function share() {
    setNotice(null);
    try {
      await navigator.share({
        title: t("people.address.shareTitle"),
        url: link,
      });
    } catch (error) {
      if (error instanceof DOMException && error.name === "AbortError") return;
      setNotice("people.address.shareFailed");
    }
  }
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <div className="flex items-center gap-3">
        <ProfileAvatar name={me.name} avatar={me.avatar} size="lg" />
        <div className="flex min-w-0 flex-col gap-0.5 wrap-anywhere">
          <bdi className="text-lg font-semibold">
            <PlainText text={me.name} strict />
          </bdi>
          <bdi dir="ltr" className="text-base text-muted-foreground">
            {address}
          </bdi>
        </div>
      </div>
      <img
        src={qr}
        alt={t("people.address.linkOf", { address })}
        className="aspect-square w-2/3 self-center rounded-xl"
      />
      <FriendActions>
        <Button
          variant="secondary"
          className="min-w-0 rounded-xl px-2 whitespace-normal"
          onClick={() => {
            void copy(address);
          }}
        >
          <Copy aria-hidden="true" className="size-4 shrink-0" />{" "}
          {t("people.address.copy")}
        </Button>
        <Button
          variant="secondary"
          aria-label={t("people.address.copyFriendLink")}
          className="min-w-0 rounded-xl px-2 whitespace-normal"
          onClick={() => {
            void copy(link);
          }}
        >
          <Link aria-hidden="true" className="size-4 shrink-0" />{" "}
          {t("people.address.copyLink")}
        </Button>
        {"share" in navigator ? (
          <Button
            className="col-span-2 rounded-xl"
            onClick={() => {
              void share();
            }}
          >
            <Share2 aria-hidden="true" className="size-4" />{" "}
            {t("people.address.share")}
          </Button>
        ) : null}
      </FriendActions>
      {manual ? (
        <Input
          key={manual}
          aria-label={t("people.address.copyManually")}
          value={manual}
          readOnly
          autoFocus
          onFocus={(event) => {
            event.currentTarget.select();
          }}
        />
      ) : null}
      <p
        role="status"
        className="
          text-center text-sm text-muted-foreground
          empty:sr-only
        "
      >
        {notice && t(notice)}
      </p>
    </div>
  );
}

export function FriendRequest({
  api,
  initial,
  domain,
  online,
  close,
  sent,
}: {
  readonly api: PeopleApi;
  readonly domain: string | null | undefined;
  readonly initial: string;
  readonly online: boolean;
  readonly close: () => void;
  readonly sent: (queued: string | null) => void;
}) {
  const hint = useId();
  const [input, setInput] = useState(initial);
  const [touched, setTouched] = useState(false);
  const [error, setError] = useState<PlainKey | null>(null);
  const username = friendInput(input);
  const invalid = touched && input.trim() !== "" && username === null;
  const remote =
    username?.includes("@") && !(domain && username.endsWith(`@${domain}`));
  const note = !online ? (
    <p role="alert">{t("people.add.offline")}</p>
  ) : error || invalid ? (
    <p role="alert" className="text-destructive">
      {t(error ?? "people.add.hint")}
    </p>
  ) : null;
  // Dismissing a pending request must never close a subsequent dialog.
  const mounted = useRef(false);
  useLayoutEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  return (
    <FriendPanel title={t("people.add")} close={close}>
      <form
        className="flex flex-col gap-4"
        onSubmit={(event) => {
          event.preventDefault();
          if (username === null || api.busy) return;
          setError(null);
          api
            .social(
              { op: "request", username },
              (_, key = "people.problem.unconfirmed") => {
                setError(key);
              },
            )
            .then(
              () => {
                if (mounted.current) sent(remote ? username : null);
              },
              () => undefined,
            );
        }}
      >
        <div className="flex flex-col gap-2">
          <Input
            aria-label={t("people.profile.username")}
            disabled={api.busy}
            value={input}
            required
            placeholder={t("people.add.placeholder")}
            aria-describedby={note === null ? undefined : hint}
            autoCapitalize="none"
            autoCorrect="off"
            autoComplete="off"
            spellCheck={false}
            aria-invalid={invalid || error !== null}
            className="rounded-xl"
            onPaste={() => {
              setTouched(true);
            }}
            onBlur={() => {
              setTouched(true);
            }}
            onChange={(event) => {
              const value = event.target.value;
              setError(null);
              setInput(
                value.includes("#") ? (friendInput(value) ?? value) : value,
              );
            }}
          />
          {note === null ? null : (
            <div
              id={hint}
              className="text-sm wrap-anywhere text-muted-foreground"
            >
              {note}
            </div>
          )}
        </div>
        <FriendActions>
          <Button
            variant="secondary"
            className="min-w-0 rounded-xl px-2 whitespace-normal"
            onClick={() => {
              close();
              navigate("chat", "people/join");
            }}
          >
            <DoorOpen aria-hidden="true" className="size-4" />{" "}
            {t("people.room.join")}
          </Button>
          <Button
            type="submit"
            className="min-w-0 rounded-xl px-2 whitespace-normal"
            disabled={api.busy || username === null}
          >
            {t("people.add.send")}
          </Button>
        </FriendActions>
      </form>
    </FriendPanel>
  );
}
