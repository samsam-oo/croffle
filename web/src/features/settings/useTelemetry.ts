import { useCallback, useEffect, useRef, useState } from "react";

import * as api from "./api";
import type { TelemetryState } from "./api";

/** Tabs of this origin tell each other about a changed choice. */
const CHANNEL = "croffle-telemetry";

export interface Telemetry {
  /** The engine's choice, or null while unknown or when the engine lacks it. */
  state: TelemetryState | null;
  saving: boolean;
  failed: boolean;
  /** Settings: sets the choice. */
  choose: (enabled: boolean) => void;
  /** First-use question: applies only if no device has answered meanwhile. */
  answer: (enabled: boolean) => void;
  /** Reads the engine's current choice again. */
  refresh: () => void;
}

/** The last known choice and the device key it was read with. */
interface Known {
  key: string;
  value: TelemetryState;
}

/**
 * The engine-wide usage and crash report choice. Nothing is reported before
 * it was answered: then one `app_open` per page load, and one `app_crash`
 * on the first uncaught error or rejection, without any detail of it, after
 * the engine confirms the choice is still on. Opting out stops both at
 * once, here and in other tabs. `revision` is the cursor of the newest
 * telemetry change seen in the event log; when it moves, the choice is read
 * again, so an opt-out on another device applies here too.
 */
export function useTelemetry(
  key: string,
  online: boolean,
  revision = 0n,
): Telemetry {
  const [known, setKnown] = useState<Known | null>(null);
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState(false);
  const channel = useRef<BroadcastChannel | null>(null);
  const sent = useRef({ key: "", open: false, crash: false });
  const ready = key !== "" && online;
  const state = ready && known?.key === key ? known.value : null;

  const refresh = useCallback(() => {
    if (key === "") {
      return;
    }
    api.getTelemetry(key).then(
      (value) => {
        setKnown({ key, value });
      },
      () => {
        setKnown(null);
      },
    );
  }, [key]);

  const stop = useCallback(() => {
    setKnown((current) =>
      current === null
        ? null
        : { key: current.key, value: { ...current.value, enabled: false } },
    );
  }, []);

  useEffect(() => {
    if (!ready) {
      return;
    }
    refresh();
    const tabs = new BroadcastChannel(CHANNEL);
    channel.current = tabs;
    tabs.onmessage = (message: MessageEvent<unknown>) => {
      // Only a stop is applied before the engine confirms it.
      if (message.data === false) {
        stop();
      }
      refresh();
    };
    // Another device may have answered while this page was in the background.
    const visible = () => {
      if (document.visibilityState === "visible") {
        refresh();
      }
    };
    document.addEventListener("visibilitychange", visible);
    return () => {
      channel.current = null;
      tabs.close();
      document.removeEventListener("visibilitychange", visible);
    };
  }, [ready, refresh, stop]);

  useEffect(() => {
    if (ready && revision > 0n) {
      refresh();
    }
  }, [ready, refresh, revision]);

  // Only after an explicit yes, and only to an engine with a report endpoint.
  const active =
    state !== null && state.asked && state.enabled && state.configured;

  useEffect(() => {
    if (!active) {
      return;
    }
    if (sent.current.key !== key) {
      sent.current = { key, open: false, crash: false };
    }
    if (!sent.current.open) {
      sent.current.open = true;
      api.report(key, "app_open").catch(() => undefined);
    }
    const crashed = () => {
      if (sent.current.crash) {
        return;
      }
      sent.current.crash = true;
      // Another device may have opted out since this page read the choice.
      api.getTelemetry(key).then(
        (value) => {
          setKnown({ key, value });
          if (value.asked && value.enabled && value.configured) {
            api.report(key, "app_crash").catch(() => undefined);
          }
        },
        () => undefined,
      );
    };
    window.addEventListener("error", crashed);
    window.addEventListener("unhandledrejection", crashed);
    return () => {
      window.removeEventListener("error", crashed);
      window.removeEventListener("unhandledrejection", crashed);
    };
  }, [active, key]);

  const save = useCallback(
    (enabled: boolean, first: boolean) => {
      if (!enabled) {
        // Stop reporting before the engine answers.
        stop();
      }
      setSaving(true);
      setFailed(false);
      api.setTelemetry(key, enabled, first).then(
        (value) => {
          setKnown({ key, value });
          setSaving(false);
          channel.current?.postMessage(value.enabled);
        },
        () => {
          setSaving(false);
          setFailed(true);
        },
      );
    },
    [key, stop],
  );

  const choose = useCallback(
    (enabled: boolean) => {
      save(enabled, false);
    },
    [save],
  );
  const answer = useCallback(
    (enabled: boolean) => {
      save(enabled, true);
    },
    [save],
  );

  return { state, saving, failed, choose, answer, refresh };
}
