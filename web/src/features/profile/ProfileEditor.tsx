import { Camera } from "lucide-react";
import { useId, useImperativeHandle, useRef, useState, type Ref } from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
  Textarea,
  cn,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { byteLength } from "../chat/text";
import { RequestError } from "../connection/http";
import { LookPicker } from "./LookPicker";
import {
  loadProfile,
  MAX_DOCUMENT_BYTES,
  profileProblem,
  saveProfile,
  type Profile,
} from "./api";
import { profilePhoto } from "./photo";

/** The most characters of a bio. */
const MAX_BIO = 160;

/** The draft and the version it came from stay together even when a live
 * reload changes the profile behind the form. Only a deliberate reload
 * replaces the draft. */
export function ProfileEditor({
  ref,
  engineKey,
  botId,
  profile,
  onCancel,
  onSaved,
  onReload,
}: {
  readonly ref: Ref<() => void>;
  readonly engineKey: string;
  readonly botId: number;
  readonly profile: Profile;
  readonly onCancel: () => void;
  readonly onSaved: (profile: Profile) => void;
  readonly onReload: (profile: Profile) => void;
}) {
  const [base, setBase] = useState(profile);
  const [name, setName] = useState(profile.name);
  const [bio, setBio] = useState(profile.bio);
  const [soul, setSoul] = useState(profile.soul.content);
  const [photo, setPhoto] = useState(profile.photo);
  const [look, setLook] = useState(profile.look);
  // The name the choices are drawn for: not each one while typing another.
  const [drawnName, setDrawnName] = useState(profile.name);
  const [busy, setBusy] = useState<"photo" | "save" | "reload" | null>(null);
  const [error, setError] = useState<PlainKey | null>(null);
  const [refused, setRefused] = useState(false);
  const [discard, setDiscard] = useState(false);
  const picker = useRef<HTMLInputElement>(null);
  const nameId = useId();
  const bioId = useId();
  const soulId = useId();
  const trimmed = name.trim();
  const dirty =
    trimmed !== base.name ||
    bio.trim() !== base.bio ||
    soul !== base.soul.content ||
    photo !== base.photo ||
    look !== base.look;
  const stale = refused || base.soul.version !== profile.soul.version;
  const nameProblem: PlainKey | null = !trimmed
    ? "profile.name.missing"
    : Array.from(trimmed).length > 64
      ? "profile.name.long"
      : /\p{Cc}/u.test(trimmed)
        ? "profile.name.control"
        : null;
  const bioSize = Array.from(bio).length;
  const soulSize = byteLength(soul);
  const disabled =
    busy !== null ||
    stale ||
    !dirty ||
    nameProblem !== null ||
    bioSize > MAX_BIO ||
    soulSize > MAX_DOCUMENT_BYTES;

  function cancel() {
    if (busy === "save" || busy === "reload") return;
    if (dirty) setDiscard(true);
    else onCancel();
  }
  useImperativeHandle(ref, () => cancel);

  async function choose(file: File) {
    setBusy("photo");
    setError(null);
    try {
      setPhoto(await profilePhoto(file));
    } catch {
      setError("profile.photo.refused");
    } finally {
      setBusy(null);
    }
  }

  async function reload() {
    setBusy("reload");
    setError(null);
    try {
      const latest = await loadProfile(engineKey, botId);
      setName(latest.name);
      setBio(latest.bio);
      setSoul(latest.soul.content);
      setPhoto(latest.photo);
      setLook(latest.look);
      setDrawnName(latest.name);
      setBase(latest);
      setRefused(false);
      onReload(latest);
    } catch (reason) {
      setError(profileProblem(reason));
    } finally {
      setBusy(null);
    }
  }

  async function submit() {
    setBusy("save");
    setError(null);
    try {
      const saved = await saveProfile(engineKey, botId, {
        name: trimmed,
        bio: bio.trim(),
        soul,
        photo,
        look,
        version: base.soul.version,
      });
      onSaved(saved);
    } catch (reason) {
      if (reason instanceof RequestError && reason.status === 409) {
        setRefused(true);
      } else {
        setError(profileProblem(reason));
      }
      setBusy(null);
    }
  }

  return (
    <form
      className="flex min-h-0 flex-1 flex-col"
      onSubmit={(event) => {
        event.preventDefault();
        if (!disabled) void submit();
      }}
    >
      <div
        className="
          flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto overscroll-contain
          px-5 py-4
        "
      >
        <div className="flex items-center gap-4">
          <BotAvatar
            name={trimmed || base.name}
            photo={photo}
            look={look}
            size="xl"
            alive
          />
          <div className="flex min-w-0 flex-col items-start gap-1">
            <Input
              type="file"
              ref={picker}
              className="hidden"
              aria-label={t("profile.photo.upload")}
              accept="image/jpeg,image/png,image/webp"
              disabled={busy !== null}
              onChange={(event) => {
                const file = event.currentTarget.files?.[0];
                event.currentTarget.value = "";
                if (file) void choose(file);
              }}
            />
            <Button
              variant="secondary"
              disabled={busy !== null}
              onClick={() => {
                picker.current?.click();
              }}
            >
              <Camera aria-hidden="true" className="size-4" />
              {t(
                busy === "photo"
                  ? "profile.photo.preparing"
                  : "profile.photo.change",
              )}
            </Button>
            {photo !== "" && (
              <Button
                variant="ghost"
                size="sm"
                disabled={busy !== null}
                onClick={() => {
                  setPhoto("");
                  setError(null);
                }}
              >
                {t("profile.photo.reset")}
              </Button>
            )}
          </div>
        </div>
        {photo === "" && (
          <LookPicker
            name={drawnName}
            look={look}
            disabled={busy === "save" || busy === "reload"}
            onChange={setLook}
          />
        )}
        <div className="flex flex-col gap-2">
          <label htmlFor={nameId} className="text-sm font-medium">
            {t("profile.name")}
          </label>
          <Input
            id={nameId}
            autoComplete="off"
            value={name}
            readOnly={busy === "save" || busy === "reload"}
            aria-invalid={nameProblem !== null}
            aria-describedby={
              nameProblem === null ? undefined : `${nameId}-error`
            }
            onChange={(event) => {
              setName(event.target.value);
            }}
            onBlur={() => {
              setDrawnName(trimmed || base.name);
            }}
          />
          {nameProblem !== null && (
            <p id={`${nameId}-error`} className="text-xs text-destructive">
              {t(nameProblem)}
            </p>
          )}
        </div>
        <div className="flex flex-col gap-2">
          <label htmlFor={bioId} className="text-sm font-medium">
            {t("profile.bio")}
          </label>
          <Input
            id={bioId}
            autoComplete="off"
            value={bio}
            readOnly={busy === "save" || busy === "reload"}
            aria-invalid={bioSize > MAX_BIO}
            aria-describedby={`${bioId}-count`}
            onChange={(event) => {
              setBio(event.target.value);
            }}
          />
          <p
            id={`${bioId}-count`}
            className={cn(
              "text-right text-xs tabular-nums",
              bioSize > MAX_BIO ? "text-destructive" : "text-muted-foreground",
            )}
          >
            {t("profile.characters", { used: bioSize, max: MAX_BIO })}
          </p>
        </div>
        <div className="flex flex-col gap-2">
          <label htmlFor={soulId} className="text-sm font-medium">
            {t("profile.soul")}
          </label>
          <Textarea
            id={soulId}
            value={soul}
            rows={6}
            className="max-h-full"
            readOnly={busy === "save" || busy === "reload"}
            aria-invalid={soulSize > MAX_DOCUMENT_BYTES}
            aria-describedby={`${soulId}-count`}
            onChange={(event) => {
              setSoul(event.target.value);
            }}
          />
          <p
            id={`${soulId}-count`}
            className={cn(
              "text-right text-xs tabular-nums",
              soulSize > MAX_DOCUMENT_BYTES
                ? "text-destructive"
                : "text-muted-foreground",
            )}
          >
            {t("profile.bytes", { used: soulSize, max: MAX_DOCUMENT_BYTES })}
          </p>
        </div>
      </div>
      <div className="flex shrink-0 flex-col gap-3 px-5 pt-3 safe-bottom">
        {stale && busy !== "save" && (
          <div
            role="alert"
            className="flex flex-wrap items-center gap-2 text-sm"
          >
            <p>{t("profile.stale")}</p>
            <Button
              variant="outline"
              size="sm"
              disabled={busy !== null}
              onClick={() => {
                void reload();
              }}
            >
              {t("profile.stale.reload")}
            </Button>
          </div>
        )}
        {error !== null && (
          <p role="alert" className="text-sm text-destructive">
            {t(error)}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <Button
            variant="ghost"
            disabled={busy === "save" || busy === "reload"}
            onClick={cancel}
          >
            {t("profile.cancel")}
          </Button>
          <Button type="submit" disabled={disabled}>
            {t(busy === "save" ? "profile.saving" : "profile.save")}
          </Button>
        </div>
      </div>
      <Dialog open={discard} onOpenChange={setDiscard}>
        <DialogContent aria-describedby={undefined}>
          <DialogHeader>
            <DialogTitle>{t("profile.discard.question")}</DialogTitle>
          </DialogHeader>
          <DialogFooter>
            <Button
              variant="secondary"
              onClick={() => {
                setDiscard(false);
              }}
            >
              {t("profile.discard.keep")}
            </Button>
            <Button variant="destructive" onClick={onCancel}>
              {t("profile.discard")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </form>
  );
}
