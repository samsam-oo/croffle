import { Camera, Copy, Smartphone, UserRoundCog } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";

import { Button, Checkbox, Input } from "../../ui";
import { pairingToken } from "../connection/protocol";
import { ProfileAvatar } from "./ProfileAvatar";
import { bytes, type PeopleApi } from "./types";

/** Crop before sending, leaving the original file and its metadata on this device. */
async function cropPhoto(file: File): Promise<string> {
  if (
    file.size > 16 * 1024 * 1024 ||
    !/^image\/(?:jpeg|png|webp)$/.test(file.type)
  )
    throw new Error("Invalid photo");
  const picture = await createImageBitmap(file);
  try {
    const side = Math.min(picture.width, picture.height);
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = Math.min(side, 256);
    const context = canvas.getContext("2d");
    if (!context) throw new Error("No image canvas");
    context.drawImage(
      picture,
      (picture.width - side) / 2,
      (picture.height - side) / 2,
      side,
      side,
      0,
      0,
      canvas.width,
      canvas.height,
    );
    const image = canvas.toDataURL("image/jpeg", 0.85);
    if (
      image.length > 96 * 1024 ||
      !image.startsWith("data:image/jpeg;base64,")
    )
      throw new Error("Invalid photo size");
    return image;
  } finally {
    picture.close();
  }
}

/** Keep the one-use credential only on this page. Never pair the issuer. */
function PairingLink({
  token,
  username,
  invite,
  request,
  close,
}: {
  readonly token: string | null;
  readonly username: string;
  readonly invite: boolean;
  readonly request: PeopleApi | null;
  readonly close: () => void;
}) {
  const field = useRef<HTMLInputElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    heading.current?.focus();
  }, []);
  const [notice, setNotice] = useState("");
  const [sent, setSent] = useState(false);
  const url = token === null ? "" : `${window.location.origin}/#pair=${token}`;
  const manual = () => {
    field.current?.select();
    setNotice("Copy the selected link manually.");
  };
  return (
    <div className="flex flex-col items-start gap-3 wrap-anywhere">
      <h3
        ref={heading}
        tabIndex={-1}
        className="
          text-lg font-semibold
          focus:outline-none
        "
      >
        {invite ? "Invite" : "Your pairing link"} for @{username}
      </h3>
      {token === null ? (
        <p role="status">
          This link has expired.{" "}
          {invite
            ? "If they haven’t signed in yet, use the same username and display name to invite them again."
            : "Create a new one if needed."}
        </p>
      ) : (
        <>
          <p>
            {invite
              ? "Send this link privately. Whoever opens it first gets access to the new account. Have them open it on their device, not yours."
              : "Open only on your other device. Anyone with this link can access your account."}
          </p>
          <p className="text-sm text-muted-foreground">
            One use · Expires in 5 minutes
          </p>
          <Input
            ref={field}
            aria-label="Pairing link"
            readOnly
            value={url}
            autoComplete="off"
            spellCheck={false}
            onFocus={(event) => {
              event.currentTarget.select();
            }}
          />
          <Button
            onClick={() => {
              if ("clipboard" in navigator) {
                navigator.clipboard.writeText(url).then(() => {
                  setNotice("Link copied.");
                }, manual);
              } else manual();
            }}
          >
            <Copy aria-hidden="true" className="size-4" /> Copy link
          </Button>
          <p role="status" className="text-sm text-muted-foreground">
            {notice}
          </p>
        </>
      )}
      {request !== null ? (
        sent ? (
          <p role="status">Friend request sent to @{username}.</p>
        ) : (
          <>
            <p className="text-sm text-muted-foreground">
              Once they join, send a friend request. You can also do this later
              from Add friend.
            </p>
            <Button
              className="max-w-full whitespace-normal"
              disabled={request.busy}
              onClick={() => {
                request.social({ op: "request", username }).then(
                  () => {
                    setSent(true);
                  },
                  () => {
                    // The workspace announces the error. Keep the link for copying.
                  },
                );
              }}
            >
              Send request to @{username}
            </Button>
          </>
        )
      ) : null}
      <Button variant="secondary" onClick={close}>
        Done
      </Button>
    </div>
  );
}

function SwitchAccount({
  username,
  onPair,
}: {
  readonly username: string;
  readonly onPair: (input: string) => void;
}) {
  const [input, setInput] = useState("");
  const [consent, setConsent] = useState(false);
  const parsed = pairingToken(input, window.location.origin);
  return (
    <form
      className="flex flex-col items-start gap-3"
      onSubmit={(event) => {
        event.preventDefault();
        if (!consent || "error" in parsed) return;
        setInput("");
        setConsent(false);
        onPair(parsed.token);
      }}
    >
      <label className="flex w-full flex-col gap-2 font-medium">
        Other account’s pairing link or token
        <Input
          autoComplete="off"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          value={input}
          required
          onChange={(event) => {
            setInput(event.target.value);
            setConsent(false);
          }}
        />
      </label>
      {input !== "" && "error" in parsed ? (
        <p role="alert" className="text-sm text-destructive">
          {parsed.error}
        </p>
      ) : null}
      <p className="text-sm wrap-anywhere text-muted-foreground">
        You’ll need a new link to return to @{username}. Make sure you can still
        use that account on another device.
      </p>
      <Checkbox
        checked={consent}
        onCheckedChange={setConsent}
        label={`Replace the pairing for @${username} on this device`}
      />
      <Button type="submit" disabled={!consent || "error" in parsed}>
        Change account
      </Button>
    </form>
  );
}

type FormProps = {
  readonly api: PeopleApi;
  readonly done: () => void;
  readonly offerRequest?: boolean;
} & (
  | {
      readonly mode: "profile" | "invite" | "request";
      readonly onPair: (input: string) => void;
    }
  | { readonly mode: "invite"; readonly onPair?: never }
);

/** A request finds an existing person; an invite creates a separate account. */
export function AccountForm({
  mode,
  api,
  onPair,
  done,
  offerRequest = false,
}: FormProps) {
  const me = api.accounts.me;
  const editing = mode === "profile";
  const adding = mode === "request";
  const picker = useRef<HTMLInputElement>(null);
  const hint = useId();
  const [original, setOriginal] = useState(me);
  const [name, setName] = useState(editing ? me.name : "");
  const [handle, setHandle] = useState(editing ? me.username : "");
  const [status, setStatus] = useState(me.status);
  const [avatar, setAvatar] = useState(me.avatar);
  const [photo, setPhoto] = useState<"loading" | "invalid" | null>(null);
  const [link, setLink] = useState<{
    token: string | null;
    username: string;
  } | null>(null);
  useEffect(() => {
    if (!link?.token) return;
    const timer = window.setTimeout(() => {
      setLink({ username: link.username, token: null });
    }, 5 * 60_000);
    return () => {
      window.clearTimeout(timer);
    };
  }, [link]);
  const [switching, setSwitching] = useState(false);
  const username = handle.trim().replace(/^@/, "").toLowerCase();
  const valid = /^[a-z0-9_]{3,32}$/.test(username);
  const busy = api.busy || photo === "loading";
  const missingName = !adding && !name.trim();
  const longName = bytes(name.trim()) > 80;
  const longStatus = editing && bytes(status.trim()) > 280;
  const stale =
    editing &&
    (original.name !== me.name ||
      original.username !== me.username ||
      original.status !== me.status ||
      original.avatar !== me.avatar);
  const unchanged =
    editing &&
    name.trim() === me.name &&
    username === me.username &&
    status.trim() === me.status &&
    avatar === me.avatar;
  const disabled =
    busy ||
    stale ||
    missingName ||
    longName ||
    longStatus ||
    !valid ||
    unchanged;

  async function submit(pair = false) {
    try {
      if (pair || mode === "invite") {
        const { token } = await api.account(
          pair ? { op: "pair" } : { op: "invite", name: name.trim(), username },
        );
        if (token !== undefined)
          setLink({ token, username: pair ? me.username : username });
        return;
      }
      if (adding) await api.social({ op: "request", username });
      else
        await api.account({
          op: "update",
          name: name.trim(),
          username,
          status: status.trim(),
          avatar,
        });
      done();
    } catch {
      // The workspace shows the refusal; retain all fields for correction.
    }
  }

  if (link !== null)
    return (
      <PairingLink
        {...link}
        invite={!editing}
        request={mode === "invite" && offerRequest ? api : null}
        close={() => {
          if (editing) setLink(null);
          else done();
        }}
      />
    );
  if (switching && onPair)
    return (
      <>
        <SwitchAccount username={me.username} onPair={onPair} />
        <Button
          variant="ghost"
          onClick={() => {
            setSwitching(false);
          }}
        >
          Cancel
        </Button>
      </>
    );
  return (
    <>
      <form
        className="flex flex-col items-start gap-4"
        onSubmit={(event) => {
          event.preventDefault();
          if (!disabled) void submit();
        }}
      >
        {editing ? (
          <>
            <div className="flex w-full items-center gap-3">
              <ProfileAvatar name={name} avatar={avatar} size="xl" />
              <div className="flex flex-col items-start gap-1">
                <Input
                  ref={picker}
                  className="hidden"
                  type="file"
                  aria-label="Profile photo"
                  accept="image/jpeg,image/png,image/webp"
                  disabled={busy}
                  onChange={(event) => {
                    const file = event.target.files?.[0];
                    event.target.value = "";
                    if (!file) return;
                    setPhoto("loading");
                    cropPhoto(file).then(
                      (image) => {
                        setAvatar(image);
                        setPhoto(null);
                      },
                      () => {
                        setPhoto("invalid");
                      },
                    );
                  }}
                />
                <Button
                  variant="secondary"
                  disabled={busy}
                  onClick={() => {
                    picker.current?.click();
                  }}
                >
                  <Camera aria-hidden="true" className="size-4" />
                  {avatar === "" ? "Add photo" : "Change photo"}
                </Button>
                {avatar !== "" ? (
                  <Button
                    variant="ghost"
                    size="sm"
                    disabled={busy}
                    onClick={() => {
                      setAvatar("");
                      setPhoto(null);
                    }}
                  >
                    Remove photo
                  </Button>
                ) : null}
              </div>
            </div>
            {photo === "invalid" ? (
              <p role="alert" className="text-sm text-destructive">
                Choose a JPEG, PNG or WebP up to 16 MB.
              </p>
            ) : null}
          </>
        ) : (
          <p className="text-muted-foreground">
            {adding
              ? "Enter the exact @username of someone who already has an account on this server."
              : "Choose a username and display name for their new account. They’ll sign in with a one-use link. This won’t add them as a friend."}
          </p>
        )}
        {!adding ? (
          <label className="flex w-full flex-col gap-2 font-medium">
            Display name
            <Input
              disabled={busy}
              autoComplete="off"
              value={name}
              maxLength={80}
              required
              aria-invalid={longName}
              onChange={(event) => {
                setName(event.target.value);
              }}
            />
          </label>
        ) : null}
        {longName ? (
          <p role="alert" className="text-sm text-destructive">
            Use at most 80 bytes for the display name.
          </p>
        ) : null}
        <label className="flex w-full flex-col gap-2 font-medium">
          Username
          <Input
            disabled={busy}
            value={handle}
            maxLength={34}
            required
            placeholder="@username"
            aria-describedby={hint}
            autoCapitalize="none"
            autoCorrect="off"
            autoComplete="off"
            spellCheck={false}
            aria-invalid={handle !== "" && !valid}
            onChange={(event) => {
              setHandle(event.target.value);
            }}
          />
        </label>
        <p id={hint} className="-mt-3 text-sm text-muted-foreground">
          3–32 letters (a–z), digits or underscores
        </p>
        {editing ? (
          <label className="flex w-full flex-col gap-2 font-medium">
            Status
            <Input
              disabled={busy}
              value={status}
              autoComplete="off"
              maxLength={280}
              aria-invalid={longStatus}
              placeholder="What’s on your mind?"
              onChange={(event) => {
                setStatus(event.target.value);
              }}
            />
            {longStatus ? (
              <span role="alert" className="text-sm text-destructive">
                Use at most 280 bytes for your status.
              </span>
            ) : null}
          </label>
        ) : null}
        {stale ? (
          <>
            <p role="alert">
              Your profile changed elsewhere. Copy any edits to keep before
              reloading.
            </p>
            <Button
              variant="secondary"
              disabled={busy}
              onClick={() => {
                setOriginal(me);
                setName(me.name);
                setHandle(me.username);
                setStatus(me.status);
                setAvatar(me.avatar);
                setPhoto(null);
              }}
            >
              Reload profile
            </Button>
          </>
        ) : (
          <Button type="submit" disabled={disabled}>
            {editing
              ? "Save profile"
              : adding
                ? "Send request"
                : "Create invite"}
          </Button>
        )}
        {mode === "invite" ? (
          <p className="text-sm text-muted-foreground">
            Link expired before first sign-in? The original inviter can enter
            the same name and username to create another.
          </p>
        ) : null}
      </form>
      {editing ? (
        <div className="mt-4 flex flex-wrap gap-2">
          <p className="w-full text-sm text-muted-foreground">
            Pair only your own devices. Anyone with your pairing link gets
            access to your account.
          </p>
          <Button
            variant="secondary"
            disabled={busy}
            onClick={() => {
              void submit(true);
            }}
          >
            <Smartphone aria-hidden="true" className="size-4" /> Pair another
            device
          </Button>
          <Button
            variant="ghost"
            disabled={busy}
            onClick={() => {
              setSwitching(true);
            }}
          >
            <UserRoundCog aria-hidden="true" className="size-4" /> Change
            account
          </Button>
        </div>
      ) : null}
    </>
  );
}
