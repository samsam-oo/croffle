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

import {
  BottomSheetContent,
  Button,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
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
  description,
  close,
  children,
}: {
  readonly title: string;
  readonly description: string;
  readonly close: () => void;
  readonly children: ReactNode;
}) {
  const wide = useWide();
  const header = (
    <>
      <DialogTitle
        className="
          col-start-1 row-start-1 flex min-h-8 items-center pr-12 text-xl
          max-lg:ml-4
        "
      >
        {title}
      </DialogTitle>
      <DialogDescription className="sr-only">{description}</DialogDescription>
    </>
  );
  if (wide)
    return (
      <DialogContent className="mcp-dialog-width gap-4 pt-4">
        {header}
        {children}
      </DialogContent>
    );
  return (
    <BottomSheetContent onDismiss={close} className="detail-sheet-height">
      <div className="grid min-h-0 grid-cols-1">
        {header}
        {/* Let the last focus ring extend into the sheet's safe bottom inset. */}
        <div
          className="
            -mb-1 min-h-0 overflow-y-auto overscroll-contain px-4 pt-4 pb-1
          "
        >
          {children}
        </div>
        {/* Keep Close beside the title but after the form in focus order. */}
        <DialogClose asChild>
          <Button
            variant="ghost"
            size="icon"
            aria-label="Close"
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
      <Tooltip label="My QR code" align="end">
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
          title="My QR code"
          description="Scan to add me as a friend. This link can’t pair a device."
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
  const [notice, setNotice] = useState("");
  const [manual, setManual] = useState("");
  async function copy(value: string) {
    setNotice("");
    try {
      await navigator.clipboard.writeText(value);
      setManual("");
      setNotice(value === address ? "Address copied." : "Friend link copied.");
    } catch {
      setManual(value);
      setNotice("Automatic copy failed. Copy the selected text.");
    }
  }
  async function share() {
    setNotice("");
    try {
      await navigator.share({ title: "Add a friend on croffle", url: link });
    } catch (error) {
      if (error instanceof DOMException && error.name === "AbortError") return;
      setNotice("Could not share. Copy the friend link instead.");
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
        alt={`Friend link for ${address}`}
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
          <Copy aria-hidden="true" className="size-4 shrink-0" /> Copy address
        </Button>
        <Button
          variant="secondary"
          aria-label="Copy friend link"
          className="min-w-0 rounded-xl px-2 whitespace-normal"
          onClick={() => {
            void copy(link);
          }}
        >
          <Link aria-hidden="true" className="size-4 shrink-0" /> Copy link
        </Button>
        {"share" in navigator ? (
          <Button
            className="col-span-2 rounded-xl"
            onClick={() => {
              void share();
            }}
          >
            <Share2 aria-hidden="true" className="size-4" /> Share link
          </Button>
        ) : null}
      </FriendActions>
      {manual ? (
        <Input
          key={manual}
          aria-label="Copy manually"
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
        {notice}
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
  const [error, setError] = useState("");
  const username = friendInput(input);
  const invalid = touched && input.trim() !== "" && username === null;
  const remote =
    username?.includes("@") && !(domain && username.endsWith(`@${domain}`));
  // Dismissing a pending request must never close a subsequent dialog.
  const mounted = useRef(false);
  useLayoutEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  return (
    <FriendPanel
      title="Add friend"
      description="Enter a username, address or friend link."
      close={close}
    >
      <form
        className="flex flex-col gap-4"
        onSubmit={(event) => {
          event.preventDefault();
          if (username === null || api.busy) return;
          setError("");
          api.social({ op: "request", username }, setError).then(
            () => {
              if (mounted.current) sent(remote ? username : null);
            },
            () => undefined,
          );
        }}
      >
        <div className="flex flex-col gap-2">
          <Input
            aria-label="Username"
            disabled={api.busy}
            value={input}
            required
            placeholder="Username or name@example.com"
            aria-describedby={hint}
            autoCapitalize="none"
            autoCorrect="off"
            autoComplete="off"
            spellCheck={false}
            aria-invalid={invalid || error !== ""}
            className="rounded-xl"
            onPaste={() => {
              setTouched(true);
            }}
            onBlur={() => {
              setTouched(true);
            }}
            onChange={(event) => {
              const value = event.target.value;
              setError("");
              setInput(
                value.includes("#") ? (friendInput(value) ?? value) : value,
              );
            }}
          />
          <div
            id={hint}
            className="text-sm wrap-anywhere text-muted-foreground"
          >
            {!online ? (
              <p role="alert">Reconnect to send a friend request.</p>
            ) : error || invalid ? (
              <p role="alert" className="text-destructive">
                {error ||
                  "Enter a username, name@example.com or a complete friend link."}
              </p>
            ) : remote ? (
              "They’ll see your name and friend address."
            ) : (
              "You can also paste a friend link."
            )}
          </div>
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
            <DoorOpen aria-hidden="true" className="size-4" /> Join room
          </Button>
          <Button
            type="submit"
            className="min-w-0 rounded-xl px-2 whitespace-normal"
            disabled={api.busy || username === null}
          >
            Send request
          </Button>
        </FriendActions>
      </form>
    </FriendPanel>
  );
}
