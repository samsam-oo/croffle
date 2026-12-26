import { useEffect, useEffectEvent, useRef, useState } from "react";
import { takePairingFragment, type Engine } from "../connection";

interface Offer {
  readonly link: string;
  /**
   * waiting: the stored key is still loading or connecting.
   * auto: no key is stored, or the engine refused the stored one, so the link
   * is redeemed without asking.
   * confirm: a key is stored; replacing it needs the user's consent.
   */
  readonly stage: "waiting" | "auto" | "confirm";
}

export interface PairingOffer {
  /** True while a pairing link waits for consent to replace the stored key. */
  readonly needsConsent: boolean;
  readonly accept: () => void;
  readonly dismiss: () => void;
}

export interface OpenedLink extends PairingOffer {
  /** True until the link was used or dropped, also while it needs consent. */
  readonly pending: boolean;
}

/**
 * Handles a pairing link the page was opened with (already stripped from the
 * URL). Without a stored key it pairs once; with a stored key it asks first.
 */
export function usePairingOffer(
  engine: Pick<Engine, "status" | "error" | "linkNeed" | "pair">,
  link: string | null,
): OpenedLink {
  const { status, error, linkNeed, pair } = engine;
  const [offer, setOffer] = useState<Offer | null>(() =>
    link === null ? null : { link, stage: "waiting" },
  );
  const redeemed = useRef<Offer | null>(null);

  // Opening an invitation on the same path can change only the fragment;
  // the bootstrap code does not run again in that case.
  const onOpen = useEffectEvent(() => {
    const next = takePairingFragment();
    // Never queue a second redemption behind a retry, cancellation or signup.
    if (next === null || status === "pairing" || status === "replaced") return;
    if (status === "unpaired") {
      // A refusal on screen belongs to the previous link, not this one.
      pair(next);
    } else {
      setOffer({ link: next, stage: "waiting" });
    }
  });
  useEffect(() => {
    const opened = () => {
      onOpen();
    };
    window.addEventListener("hashchange", opened);
    return () => {
      window.removeEventListener("hashchange", opened);
    };
  }, []);

  if (offer !== null && status === "replaced") {
    setOffer(null);
  } else if (offer?.stage === "waiting") {
    if (status === "unpaired") setOffer({ link: offer.link, stage: "auto" });
    else if (
      status === "online" ||
      status === "offline" ||
      status === "suspended"
    )
      setOffer({ link: offer.link, stage: "confirm" });
  } else if (offer?.stage === "auto") {
    // A malformed link is refused without ever pairing.
    if (status !== "unpaired" || linkNeed === "refused") setOffer(null);
  } else if (offer?.stage === "confirm" && status === "unpaired") {
    // The key it would replace is gone. Refused by the engine, which is an
    // error, the link is what the device needs; a user who disconnected does
    // not want to be paired again.
    setOffer(error === null ? null : { link: offer.link, stage: "auto" });
  }

  useEffect(() => {
    if (offer?.stage !== "auto") {
      redeemed.current = null;
      return;
    }
    if (redeemed.current === offer) return;
    redeemed.current = offer;
    pair(offer.link);
  }, [offer, pair]);

  return {
    pending: offer !== null,
    needsConsent: offer?.stage === "confirm",
    accept: () => {
      if (offer?.stage !== "confirm") return;
      setOffer(null);
      pair(offer.link);
    },
    dismiss: () => {
      setOffer(null);
    },
  };
}
