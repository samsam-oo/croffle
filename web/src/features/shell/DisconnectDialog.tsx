import { LogOut } from "lucide-react";
import { useRef, useState } from "react";

import { inAndroidApp } from "../../android";
import { inDesktopApp } from "../../desktop";
import { t } from "../../i18n";
import { canChangeServer } from "../../server";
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
} from "../../ui";
import { useLocalAction } from "../chat/manageLocal";
import { navigate } from "./navigation";

interface Props {
  /** The name of the node the app runs on this computer, or null for none. */
  readonly node: string | null;
  readonly onDisconnect: () => void;
}

/** The standalone control, also available after an account is suspended. */
export function DisconnectDialog(props: Props) {
  return useDisconnect(props).dialog;
}

/**
 * Forgets this browser's or app's device key after confirmation; the engine
 * keeps the device, and the node linked with it, until it is revoked.
 * Only the button moves into Settings. Keep the local action and confirmation
 * mounted even with Settings closed or the window changing size.
 */
export function useDisconnect({
  node,
  onDisconnect,
  mobile = false,
}: Props & { readonly mobile?: boolean }) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const inApp = inAndroidApp() || canChangeServer() || inDesktopApp();
  // A bot may bring the question up; only the user answers it.
  useLocalAction("open_disconnect", () => {
    navigate("settings", null, "replace");
    setOpen(true);
  });
  // Inside Settings, a DialogTrigger would toggle Settings itself.
  const listButton = mobile ? (
    <Button
      ref={button}
      variant="ghost"
      aria-haspopup="dialog"
      onClick={() => {
        setOpen(true);
      }}
      className="
        w-full justify-start gap-3 rounded-xl bg-sidebar-raised px-3 py-3
        text-base text-destructive
        hover:text-destructive
        active:text-destructive
      "
    >
      <LogOut aria-hidden="true" className="size-4" />
      {t("shell.disconnect")}
    </Button>
  ) : null;
  const dialog = (
    <Dialog open={open} onOpenChange={setOpen}>
      {mobile ? null : (
        <DialogTrigger asChild>
          <Button
            variant="ghost"
            size="icon"
            aria-label={t("shell.disconnect")}
          >
            <LogOut aria-hidden="true" className="size-4" />
          </Button>
        </DialogTrigger>
      )}
      <DialogContent
        {...(node === null ? { "aria-describedby": undefined } : {})}
        onCloseAutoFocus={(event) => {
          if (button.current !== null) {
            event.preventDefault();
            button.current.focus({ preventScroll: true });
          }
        }}
      >
        <DialogHeader>
          <DialogTitle>
            {t(inApp ? "shell.disconnect.app" : "shell.disconnect.browser")}
          </DialogTitle>
          {node === null ? null : (
            <DialogDescription>
              {t("shell.disconnect.node", { node })}
            </DialogDescription>
          )}
        </DialogHeader>
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="secondary">{t("shell.cancel")}</Button>
          </DialogClose>
          <Button variant="destructive" onClick={onDisconnect}>
            {t("shell.disconnect")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
  return { listButton, dialog };
}
