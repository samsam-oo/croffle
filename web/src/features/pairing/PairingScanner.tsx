import { Camera, ScanQrCode } from "lucide-react";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  Dialog,
  DialogBody,
  DialogCancel,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  Input,
  usePhoneLayout,
} from "../../ui";
import { Problem } from "../settings/Problem";
import { readQrPhoto, scanQr } from "./scan";

type Scan =
  | { step: "camera" }
  | { step: "photo"; file: File }
  | { step: "confirm"; link: string };

/** Only the exact link shown by Pair another device, never a bare token or a navigation. */
const PAIRING_CODE = /^(https?:\/\/[^/\s?#@\\]+)\/#pair=[0-9a-fA-F]{64}$/u;

export function PairingScanner({
  onPair,
  children,
}: {
  readonly onPair: (input: string) => void;
  readonly children: ReactNode;
}) {
  const [scan, setScan] = useState<Scan | null>(null);
  const [problem, setProblem] = useState<PlainKey | null>(null);
  const [video, setVideo] = useState<HTMLVideoElement | null>(null);
  const picker = useRef<HTMLInputElement>(null);
  const errorId = useId();
  const phone = usePhoneLayout();

  useEffect(() => {
    if (scan === null) return;
    function fail(reason: PlainKey) {
      setProblem(reason);
      setScan(null);
    }
    function review(text: string | null) {
      if (text === null) {
        fail("pairing.scan.unreadable");
        return;
      }
      const match = PAIRING_CODE.exec(text);
      if (!match) {
        fail("pairing.scan.wrongCode");
      } else if (match[1] !== window.location.origin) {
        fail("pairing.scan.otherServer");
      } else {
        setScan({ step: "confirm", link: text });
      }
    }

    if (scan.step === "camera") {
      if (!video) return;
      return scanQr(video, (result) => {
        if ("text" in result) review(result.text);
        else if (result.error === "cancelled") setScan(null);
        else if (result.error === "denied") fail("pairing.scan.denied");
        else fail("pairing.scan.unavailable");
      });
    }
    if (scan.step === "photo") {
      let cancelled = false;
      void readQrPhoto(scan.file).then((text) => {
        if (!cancelled) review(text);
      });
      return () => {
        cancelled = true;
      };
    }
    // The server counts from issue. Bound the lifetime of an unconfirmed scan too.
    const timer = window.setTimeout(() => {
      fail("pairing.scan.expired");
    }, 5 * 60_000);
    return () => {
      window.clearTimeout(timer);
    };
  }, [scan, video]);

  return (
    <Dialog
      instant
      open={scan !== null}
      onOpenChange={(open) => {
        setScan(open ? { step: "camera" } : null);
      }}
    >
      <div className="flex flex-col gap-3">
        <Problem id={errorId}>{problem && t(problem)}</Problem>
        <div className="flex flex-wrap gap-2">
          <DialogTrigger asChild>
            <Button
              className="flex-1"
              variant={children === null ? "secondary" : "default"}
              aria-describedby={problem ? errorId : undefined}
            >
              <ScanQrCode aria-hidden="true" className="size-4" />
              {t("pairing.scan")}
            </Button>
          </DialogTrigger>
          {children}
        </div>
        {problem ? (
          <>
            <Input
              ref={picker}
              className="hidden"
              type="file"
              accept="image/*"
              capture="environment"
              aria-label={t("pairing.scan.photo")}
              onChange={(event) => {
                const file = event.target.files?.[0];
                event.target.value = "";
                if (file) setScan({ step: "photo", file });
              }}
            />
            <Button variant="outline" onClick={() => picker.current?.click()}>
              <Camera aria-hidden="true" className="size-4" />
              {t("pairing.scan.usePhoto")}
            </Button>
          </>
        ) : null}
      </div>
      {scan !== null ? (
        <DialogContent
          {...(scan.step === "camera" ? { "aria-describedby": undefined } : {})}
          size={scan.step === "confirm" ? "confirm" : "form"}
          dismiss="buttons"
        >
          <DialogHeader>
            <DialogTitle>
              {scan.step === "confirm"
                ? t("pairing.scan.confirm")
                : t("pairing.scan")}
            </DialogTitle>
            {scan.step === "camera" ? null : (
              <DialogDescription role="status" className="wrap-anywhere">
                {scan.step === "confirm"
                  ? window.location.origin
                  : t("pairing.scan.reading")}
              </DialogDescription>
            )}
          </DialogHeader>
          {scan.step === "camera" ? (
            <DialogBody>
              <video
                ref={setVideo}
                muted
                playsInline
                aria-label={t("pairing.scan.camera")}
                className="
                  aspect-square w-full rounded-xl bg-surface-sunken object-cover
                "
              />
            </DialogBody>
          ) : null}
          {/* A sheet that only cancels has its Close for that. */}
          {phone && scan.step !== "confirm" ? null : (
            <DialogFooter>
              <DialogCancel />
              {scan.step === "confirm" ? (
                <Button
                  onClick={() => {
                    setScan(null);
                    onPair(scan.link);
                  }}
                >
                  {t("pairing.pair")}
                </Button>
              ) : null}
            </DialogFooter>
          )}
        </DialogContent>
      ) : null}
    </Dialog>
  );
}
