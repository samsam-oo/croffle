import { Copy, DoorOpen, Link, QrCode, Share2 } from "lucide-react";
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
  Button,
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  Input,
  Tooltip,
} from "../../ui";
import { PlainText } from "../chat/PlainText";
import { navigate } from "../shell/navigation";
import { friendInput, friendLink } from "./address";
import { ProfileAvatar } from "./ProfileAvatar";
import type { PeopleApi, User } from "./types";

function FriendPanel({
  title,
  dirty = false,
  children,
}: {
  readonly title: string;
  readonly dirty?: boolean;
  readonly children: ReactNode;
}) {
  return (
    <DialogContent aria-describedby={undefined} dirty={dirty}>
      <DialogHeader>
        <DialogTitle>{title}</DialogTitle>
      </DialogHeader>
      {children}
    </DialogContent>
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
        <FriendPanel title={t("people.address.qr")}>
          <ShareAddress key={address} me={me} address={address} />
        </FriendPanel>
      ) : null}
    </Dialog>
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
    <>
      <DialogBody>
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
      </DialogBody>
      <DialogFooter>
        <Button
          variant="secondary"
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
          onClick={() => {
            void copy(link);
          }}
        >
          <Link aria-hidden="true" className="size-4 shrink-0" />{" "}
          {t("people.address.copyLink")}
        </Button>
        {"share" in navigator ? (
          <Button
            onClick={() => {
              void share();
            }}
          >
            <Share2 aria-hidden="true" className="size-4" />{" "}
            {t("people.address.share")}
          </Button>
        ) : null}
      </DialogFooter>
    </>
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
    <FriendPanel title={t("people.add")} dirty={input !== initial && !api.busy}>
      <form
        className="contents"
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
        <DialogBody className="gap-2">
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
        </DialogBody>
        <DialogFooter>
          <Button
            variant="secondary"
            onClick={() => {
              close();
              navigate("chat", "people/join");
            }}
          >
            <DoorOpen aria-hidden="true" className="size-4" />{" "}
            {t("people.room.join")}
          </Button>
          <Button type="submit" disabled={api.busy || username === null}>
            {t("people.add.send")}
          </Button>
        </DialogFooter>
      </form>
    </FriendPanel>
  );
}
