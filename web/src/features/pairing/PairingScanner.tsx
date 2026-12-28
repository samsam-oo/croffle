import { Camera, ScanQrCode } from "lucide-react";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";

import {
  Button,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  Input,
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
  keyNotice,
  children,
}: {
  readonly onPair: (input: string) => void;
  readonly keyNotice: string;
  readonly children: ReactNode;
}) {
  const [scan, setScan] = useState<Scan | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [video, setVideo] = useState<HTMLVideoElement | null>(null);
  const picker = useRef<HTMLInputElement>(null);
  const errorId = useId();

  useEffect(() => {
    if (scan === null) return;
    function fail(message: string) {
      setProblem(message);
      setScan(null);
    }
    function review(text: string | null) {
      if (text === null) {
        fail("Couldn’t read a QR code. Try a clearer photo or paste the link.");
        return;
      }
      const match = PAIRING_CODE.exec(text);
      if (!match) {
        fail("Not a pairing code. Scan the code from Pair another device.");
      } else if (match[1] !== window.location.origin) {
        fail(
          "This code is for a different server. Check the address and try again.",
        );
      } else {
        setScan({ step: "confirm", link: text });
      }
    }

    if (scan.step === "camera") {
      if (!video) return;
      return scanQr(video, (result) => {
        if ("text" in result) review(result.text);
        else if (result.error === "cancelled") setScan(null);
        else if (result.error === "denied") {
          fail(
            "Camera access denied. Allow access and try again, use a photo or paste the link.",
          );
        } else {
          fail("Live camera unavailable. Use a photo or paste the link.");
        }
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
      fail("This code has expired. Get a new code from Pair another device.");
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
        <Problem id={errorId}>{problem}</Problem>
        <div className="flex flex-wrap gap-2">
          <DialogTrigger asChild>
            <Button
              className="flex-1"
              variant={children === null ? "secondary" : "default"}
              aria-describedby={problem ? errorId : undefined}
            >
              <ScanQrCode aria-hidden="true" className="size-4" />
              Scan QR code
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
              aria-label="QR code photo"
              onChange={(event) => {
                const file = event.target.files?.[0];
                event.target.value = "";
                if (file) setScan({ step: "photo", file });
              }}
            />
            <div className="flex flex-col gap-1">
              <Button variant="outline" onClick={() => picker.current?.click()}>
                <Camera aria-hidden="true" className="size-4" />
                Use a photo
              </Button>
              <p className="text-xs text-muted-foreground">
                Photos are read on this device. Keep any saved copy private.
              </p>
            </div>
          </>
        ) : null}
      </div>
      {scan !== null ? (
        <DialogContent className="pairing-width gap-4">
          <DialogHeader>
            <DialogTitle>
              {scan.step === "confirm" ? "Pair this device?" : "Scan QR code"}
            </DialogTitle>
            <DialogDescription role="status" className="wrap-anywhere">
              {scan.step === "confirm" ? (
                <>
                  Only pair with a code from your own device on{" "}
                  <strong>{window.location.origin}</strong>.
                </>
              ) : scan.step === "photo" ? (
                "Reading photo…"
              ) : (
                <>
                  Point the camera at the code from{" "}
                  <strong>Pair another device</strong> on your signed-in device.
                </>
              )}
            </DialogDescription>
          </DialogHeader>
          {scan.step === "camera" ? (
            <video
              ref={setVideo}
              muted
              playsInline
              aria-label="Camera preview"
              className="
                aspect-square w-full rounded-xl bg-surface-sunken object-cover
              "
            />
          ) : null}
          {scan.step === "confirm" ? (
            <p className="text-sm text-muted-foreground">{keyNotice}</p>
          ) : null}
          <DialogFooter>
            <DialogClose asChild>
              <Button variant="outline">Cancel</Button>
            </DialogClose>
            {scan.step === "confirm" ? (
              <Button
                onClick={() => {
                  setScan(null);
                  onPair(scan.link);
                }}
              >
                Pair device
              </Button>
            ) : null}
          </DialogFooter>
        </DialogContent>
      ) : null}
    </Dialog>
  );
}
