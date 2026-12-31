import type { ReactNode, RefObject } from "react";

import { t } from "../../i18n";
import { Button, DetailDialog, DialogCancel } from "../../ui";
import { PairingDetails, usePairingCopy } from "../people/AccountForms";

/**
 * A one-use link, to pair a device of `username` or to invite someone. It is
 * gone from the page as soon as this closes, which only its buttons and
 * Escape do.
 */
export function PairingDialog({
  title,
  description,
  token,
  username,
  returnFocus,
  onExpire,
  onClose,
  children,
}: {
  readonly title: string;
  readonly description: string;
  /** Null once the link has expired. */
  readonly token: string | null;
  readonly username: string | null;
  readonly returnFocus: RefObject<HTMLElement | null>;
  readonly onExpire: () => void;
  readonly onClose: () => void;
  /** Shown above the link. */
  readonly children?: ReactNode;
}) {
  const { field, button, status } = usePairingCopy(token);
  return (
    <DetailDialog
      instant
      dismiss="buttons"
      title={title}
      description={description}
      returnFocus={returnFocus}
      onClose={onClose}
      footer={
        token === null ? (
          <Button onClick={onClose}>{t("people.pair.done")}</Button>
        ) : (
          <>
            <DialogCancel>{t("people.pair.done")}</DialogCancel>
            {button}
          </>
        )
      }
    >
      {children}
      <PairingDetails
        token={token}
        username={username}
        field={field}
        expire={onExpire}
      />
      {status}
    </DetailDialog>
  );
}
