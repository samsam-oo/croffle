import { Link, QrCode, Share2 } from "lucide-react";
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
  cn,
  CopyButton,
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  Input,
  Tooltip,
  useCopy,
} from "../../ui";
import { PlainText } from "../chat/PlainText";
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
  /** What the browser did not copy, to copy by hand in place of the address. */
  const [manual, setManual] = useState("");
  const share = useCopy(
    async () => {
      try {
        await navigator.share({
          title: t("people.address.shareTitle"),
          url: link,
        });
      } catch (error) {
        return error instanceof DOMException && error.name === "AbortError";
      }
      return true;
    },
    { done: null, failed: t("people.address.shareFailed") },
  );
  return (
    <>
      <DialogBody>
        <div className="flex items-center gap-3">
          <ProfileAvatar name={me.name} avatar={me.avatar} size="lg" />
          {/* The field lies over the name and address, which keep the height. */}
          <div className="relative flex min-w-0 flex-1 items-center">
            <div
              className={cn(
                "flex min-w-0 flex-col gap-0.5 wrap-anywhere",
                manual !== "" && "invisible",
              )}
            >
              <bdi className="text-lg font-semibold">
                <PlainText text={me.name} strict />
              </bdi>
              <bdi dir="ltr" className="text-base text-muted-foreground">
                {address}
              </bdi>
            </div>
            {manual === "" ? null : (
              <Input
                key={manual}
                className="absolute"
                aria-label={t("people.address.copyManually")}
                value={manual}
                readOnly
                autoFocus
                onFocus={(event) => {
                  event.currentTarget.select();
                }}
              />
            )}
          </div>
        </div>
        <img
          src={qr}
          alt={t("people.address.linkOf", { address })}
          className="aspect-square w-2/3 self-center rounded-xl"
        />
      </DialogBody>
      <DialogFooter>
        <CopyButton
          variant="secondary"
          text={address}
          failed={t("people.address.copyFailed")}
          onRefused={() => {
            setManual(address);
          }}
        >
          {t("people.address.copy")}
        </CopyButton>
        <CopyButton
          variant="secondary"
          aria-label={t("people.address.copyFriendLink")}
          text={link}
          icon={Link}
          failed={t("people.address.copyFailed")}
          onRefused={() => {
            setManual(link);
          }}
        >
          {t("people.address.copyLink")}
        </CopyButton>
        {"share" in navigator ? (
          <Button onClick={share.press}>
            <Share2 aria-hidden="true" className="size-4" />{" "}
            {t("people.address.share")}
          </Button>
        ) : null}
        {share.feedback}
      </DialogFooter>
    </>
  );
}

export function FriendRequest({
  api,
  initial,
  domain,
  online,
  sent,
}: {
  readonly api: PeopleApi;
  readonly domain: string | null | undefined;
  readonly initial: string;
  readonly online: boolean;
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
          <Button type="submit" disabled={api.busy || username === null}>
            {t("people.add.send")}
          </Button>
        </DialogFooter>
      </form>
    </FriendPanel>
  );
}
