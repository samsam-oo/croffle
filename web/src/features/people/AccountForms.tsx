import { Camera, Copy, Smartphone, UserRoundCog } from "lucide-react";
import {
  useEffect,
  useEffectEvent,
  useId,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";
import { renderSVG } from "uqr";

import { t, tx, type PlainKey } from "../../i18n";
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
        {tx("people.pair.scan", {
          button: <strong>{t("people.pair.scan.button")}</strong>,
        })}
      </p>
      <img
        src={qr}
        alt={t("people.pair.qr")}
        draggable={false}
        className="aspect-square w-2/3 self-center rounded-xl"
      />
    </>
  );
}

/** What copies a one-use link, for beside or below its `PairingDetails`. */
export function usePairingCopy(token: string | null) {
  const field = useRef<HTMLInputElement>(null);
  const [notice, setNotice] = useState<PlainKey | null>(null);
  const manual = () => {
    field.current?.select();
    setNotice("people.pair.copyFailed");
  };
  return {
    field,
    button: token !== null && (
      <Button
        onClick={() => {
          if ("clipboard" in navigator) {
            navigator.clipboard.writeText(pairingUrl(token)).then(() => {
              setNotice("people.pair.copied");
            }, manual);
          } else manual();
        }}
      >
        <Copy aria-hidden="true" className="size-4" /> {t("people.pair.copy")}
      </Button>
    ),
    status: token !== null && (
      <p
        role="status"
        className="
          text-sm text-muted-foreground
          empty:sr-only
        "
      >
        {notice && t(notice)}
      </p>
    ),
  };
}

function pairingUrl(token: string): string {
  return `${window.location.origin}/#pair=${token}`;
}

/** Keep the one-use credential only on this page. Never pair the issuer. */
export function PairingDetails({
  token,
  username,
  field,
  expire,
}: {
  readonly token: string | null;
  /** Whose device it pairs; null for an invitation. */
  readonly username: string | null;
  readonly field: RefObject<HTMLInputElement | null>;
  readonly expire: () => void;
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
  const heading = useRef<HTMLHeadingElement>(null);
  const limits = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    (heading.current ?? limits.current)?.focus();
  }, []);
  const url = token === null ? "" : pairingUrl(token);
  return (
    <>
      {!invitation && (
        <h3
          ref={heading}
          tabIndex={-1}
          className="
            text-lg font-semibold
            focus:outline-none
          "
        >
          {t("people.pair.for", { username })}
        </h3>
      )}
      {token === null ? (
        <p role="status">{t("people.pair.expired")}</p>
      ) : (
        <>
          {invitation ? null : <DevicePairingCode url={url} />}
          <p
            ref={limits}
            tabIndex={-1}
            className="
              text-sm text-muted-foreground
              focus:outline-none
            "
          >
            {t("people.pair.limits")}
          </p>
          <Input
            ref={field}
            aria-label={t(
              invitation ? "people.pair.invitation" : "people.pair.link",
            )}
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
    </>
  );
}

function PairingLink({
  token,
  username,
  expire,
  close,
}: {
  readonly token: string | null;
  readonly username: string;
  readonly expire: () => void;
  readonly close: () => void;
}) {
  const { field, button, status } = usePairingCopy(token);
  return (
    <div
      className="
        mx-auto flex w-full pairing-width flex-col items-start gap-3
        wrap-anywhere
      "
    >
      <PairingDetails
        token={token}
        username={username}
        field={field}
        expire={expire}
      />
      <div className="flex flex-wrap gap-2">
        {button}
        <Button variant="secondary" onClick={close}>
          {t("people.pair.done")}
        </Button>
      </div>
      {status}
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
        {t("people.switch.link")}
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
      <Checkbox
        checked={consent}
        onCheckedChange={setConsent}
        label={t("people.switch.consent", { username })}
      />
      <Button type="submit" disabled={!consent || "error" in parsed}>
        {t("people.switch")}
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
          {t("people.cancel")}
        </Button>
      </>
    );
  return (
    <>
      {domain === undefined ? (
        <p role="status" className="text-sm text-muted-foreground">
          {t("people.address.failed")}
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
              aria-label={t("people.profile.photo")}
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
              {t(
                avatar === ""
                  ? "people.profile.photo.add"
                  : "people.profile.photo.change",
              )}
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
                {t("people.profile.photo.remove")}
              </Button>
            ) : null}
          </div>
        </div>
        {photo === "invalid" ? (
          <p role="alert" className="text-sm text-destructive">
            {t("people.profile.photo.invalid")}
          </p>
        ) : null}
        <label className="flex w-full flex-col gap-2 font-medium">
          {t("people.profile.name")}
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
            {t("people.profile.nameTooLong")}
          </p>
        ) : null}
        <div className="flex w-full flex-col gap-2">
          <label className="flex flex-col gap-2 font-medium">
            {t("people.profile.username")}
            <Input
              disabled={busy}
              value={handle}
              maxLength={34}
              required
              placeholder={t("people.profile.username.placeholder")}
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
              : t("people.profile.username.hint")}
          </p>
        </div>
        <label className="flex w-full flex-col gap-2 font-medium">
          {t("people.profile.status")}
          <Input
            disabled={busy}
            value={status}
            autoComplete="off"
            maxLength={280}
            aria-invalid={longStatus}
            onChange={(event) => {
              setStatus(event.target.value);
            }}
          />
          {longStatus ? (
            <span role="alert" className="text-sm text-destructive">
              {t("people.profile.statusTooLong")}
            </span>
          ) : null}
        </label>
        {stale ? (
          <>
            <p role="alert">{t("people.profile.changed")}</p>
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
              {t("people.profile.reload")}
            </Button>
          </>
        ) : (
          <Button type="submit" disabled={disabled}>
            {t("people.profile.save")}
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
          <Smartphone aria-hidden="true" className="size-4" />{" "}
          {t("people.pair")}
        </Button>
        <Button
          variant="ghost"
          disabled={busy}
          onClick={() => {
            setSwitching(true);
          }}
        >
          <UserRoundCog aria-hidden="true" className="size-4" />{" "}
          {t("people.switch")}
        </Button>
      </div>
    </>
  );
}
