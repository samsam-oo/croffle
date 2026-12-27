import { Camera, Copy, Smartphone, UserRoundCog } from "lucide-react";
import {
  useEffect,
  useEffectEvent,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import { renderSVG } from "uqr";

import { Button, Checkbox, Input } from "../../ui";
import { pairingToken } from "../connection/protocol";
import { validUsername } from "./address";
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

function DevicePairingCode({ url }: { readonly url: string }) {
  const qr = useMemo(() => {
    // Keep module edges sharp even when the image fits a fractional width.
    const svg = renderSVG(url, { border: 4, ecc: "M", pixelSize: 1 }).replace(
      "<svg ",
      '<svg shape-rendering="crispEdges" ',
    );
    return `data:image/svg+xml,${encodeURIComponent(svg)}`;
  }, [url]);
  return (
    <>
      <p>
        On your other device, open croffle and choose{" "}
        <strong>Scan QR code</strong>.
      </p>
      <img
        src={qr}
        alt="Device pairing QR code"
        draggable={false}
        className="aspect-square w-2/3 self-center rounded-xl"
      />
      <p>
        Keep this code and link private. Anyone with either can access your
        account.
      </p>
    </>
  );
}

/** Keep the one-use credential only on this page. Never pair the issuer. */
export function PairingLink({
  token,
  username,
  expire,
  close,
}: {
  readonly token: string | null;
  readonly username: string | null;
  readonly expire: () => void;
  readonly close: () => void;
}) {
  const invitation = username === null;
  const onExpire = useEffectEvent(expire);
  useEffect(() => {
    if (token === null) return;
    const timer = window.setTimeout(() => {
      onExpire();
    }, 5 * 60_000);
    return () => {
      window.clearTimeout(timer);
    };
  }, [token]);
  const field = useRef<HTMLInputElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const instructions = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    (heading.current ?? instructions.current)?.focus();
  }, []);
  const [notice, setNotice] = useState("");
  const url = token === null ? "" : `${window.location.origin}/#pair=${token}`;
  const manual = () => {
    field.current?.select();
    setNotice("Automatic copy failed. Copy the selected link.");
  };
  return (
    <div
      className="
        mx-auto flex w-full pairing-width flex-col items-start gap-3
        wrap-anywhere
      "
    >
      {!invitation && (
        <h3
          ref={heading}
          tabIndex={-1}
          className="
            text-lg font-semibold
            focus:outline-none
          "
        >
          Pair another device for @{username}
        </h3>
      )}
      {token === null ? (
        <p role="status">Link expired.</p>
      ) : (
        <>
          {invitation ? (
            <p ref={instructions} tabIndex={-1} className="focus:outline-none">
              Share privately. Anyone with the link can join and choose their
              own username and display name.
            </p>
          ) : (
            <DevicePairingCode url={url} />
          )}
          <p className="text-sm text-muted-foreground">
            One use · Expires in 5 minutes
          </p>
          <Input
            ref={field}
            aria-label={invitation ? "Invitation link" : "Pairing link"}
            readOnly
            value={url}
            autoComplete="off"
            spellCheck={false}
            onFocus={(event) => {
              event.currentTarget.select();
            }}
          />
        </>
      )}
      <div className="flex flex-wrap gap-2">
        {token !== null && (
          <Button
            onClick={() => {
              if ("clipboard" in navigator) {
                navigator.clipboard.writeText(url).then(() => {
                  setNotice("Copied.");
                }, manual);
              } else manual();
            }}
          >
            <Copy aria-hidden="true" className="size-4" /> Copy link
          </Button>
        )}
        <Button variant="secondary" onClick={close}>
          Done
        </Button>
      </div>
      {token !== null && (
        <p
          role="status"
          className="
            text-sm text-muted-foreground
            empty:sr-only
          "
        >
          {notice}
        </p>
      )}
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
        To return to @{username}, you’ll need a new link from another paired
        device.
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

interface FormProps {
  readonly api: PeopleApi;
  readonly done: () => void;
  readonly domain: string | null | undefined;
  readonly onPair: (input: string) => void;
}

export function AccountForm({ domain, api, onPair, done }: FormProps) {
  const me = api.accounts.me;
  const picker = useRef<HTMLInputElement>(null);
  const hint = useId();
  const [original, setOriginal] = useState(me);
  const [name, setName] = useState(me.name);
  const [handle, setHandle] = useState(me.username);
  const [status, setStatus] = useState(me.status);
  // Keep receiving photo changes until this device actually edits the photo.
  const [avatarEdit, setAvatarEdit] = useState<{
    original: string;
    value: string;
  } | null>(null);
  const avatar = avatarEdit?.value ?? me.avatar;
  function editAvatar(value: string) {
    setAvatarEdit({ original: avatarEdit?.original ?? me.avatar, value });
    setPhoto(null);
  }
  const [photo, setPhoto] = useState<"loading" | "invalid" | null>(null);
  const [link, setLink] = useState<{
    token: string | null;
    username: string;
  } | null>(null);
  const [switching, setSwitching] = useState(false);
  const username = handle.trim().replace(/^@/, "").toLowerCase();
  const valid = validUsername(username);
  const busy = api.busy || photo === "loading";
  const missingName = !name.trim();
  const longName = bytes(name.trim()) > 80;
  const longStatus = bytes(status.trim()) > 280;
  const stale =
    original.name !== me.name ||
    original.username !== me.username ||
    original.status !== me.status ||
    (avatarEdit !== null && avatarEdit.original !== me.avatar);
  const unchanged =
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
      if (pair) {
        const { token } = await api.account({ op: "pair" });
        if (token !== undefined) setLink({ token, username: me.username });
        return;
      }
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
        expire={() => {
          setLink({ username: link.username, token: null });
        }}
        close={() => {
          setLink(null);
        }}
      />
    );
  if (switching)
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
      {domain === undefined ? (
        <p role="status" className="text-sm text-muted-foreground">
          Couldn’t load your friend address.
        </p>
      ) : null}
      <form
        className="flex flex-col items-start gap-4"
        onSubmit={(event) => {
          event.preventDefault();
          if (!disabled) void submit();
        }}
      >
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
                cropPhoto(file).then(editAvatar, () => {
                  setPhoto("invalid");
                });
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
                  editAvatar("");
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
        {longName ? (
          <p role="alert" className="text-sm text-destructive">
            Use at most 80 bytes for the display name.
          </p>
        ) : null}
        <div className="flex w-full flex-col gap-2">
          <label className="flex flex-col gap-2 font-medium">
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
          <p id={hint} className="text-sm wrap-anywhere text-muted-foreground">
            {domain && valid
              ? `${username}@${domain}`
              : "3–32 letters (a–z), digits or underscores"}
          </p>
        </div>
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
        {stale ? (
          <>
            <p role="alert">
              Your profile changed elsewhere. Copy your edits before reloading.
            </p>
            <Button
              variant="secondary"
              disabled={busy}
              onClick={() => {
                setOriginal(me);
                setName(me.name);
                setHandle(me.username);
                setStatus(me.status);
                setAvatarEdit(null);
                setPhoto(null);
              }}
            >
              Reload profile
            </Button>
          </>
        ) : (
          <Button type="submit" disabled={disabled}>
            Save profile
          </Button>
        )}
      </form>
      <div className="mt-4 flex flex-wrap gap-2">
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
          <UserRoundCog aria-hidden="true" className="size-4" /> Change account
        </Button>
      </div>
    </>
  );
}
