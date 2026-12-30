import { invoke } from "@tauri-apps/api/core";
import { useEffect, useSyncExternalStore } from "react";

import { useT } from "../../i18n";
import { quickChatPlatform, shortcutBindings, useShortcuts } from "../../ui";

let refused = false;
const listeners = new Set<() => void>();

function setRefused(next: boolean): void {
  if (refused === next) return;
  refused = next;
  for (const notify of listeners) notify();
}

function subscribe(notify: () => void): () => void {
  listeners.add(notify);
  return () => {
    listeners.delete(notify);
  };
}

/** The same refusal in the main alert and beside the shortcut's row. */
export function useQuickChatShortcutError(): string | null {
  const t = useT();
  const failed = useSyncExternalStore(subscribe, () => refused);
  return failed && quickChatPlatform() !== null
    ? t("shortcuts.quickChat.refused")
    : null;
}

/** Called once by the paired main app, never by the secondary window. */
export function useQuickChatShortcut(enabled: boolean): string | null {
  useShortcuts();
  const platform = quickChatPlatform();
  const binding = shortcutBindings("quickChat")[0];
  const code = binding?.code ?? null;
  const ctrl =
    binding?.ctrl === true || (platform === "windows" && binding?.mod === true);
  const meta = platform === "macos" && binding?.mod === true;
  const alt = binding?.alt === true;
  const shift = binding?.shift === true;

  useEffect(() => {
    setRefused(false);
    if (!enabled || platform === null) return;
    let current = true;
    void invoke("set_quick_chat_shortcut", {
      binding: code === null ? null : { code, ctrl, alt, shift, meta },
    }).then(
      () => {
        if (current) setRefused(false);
      },
      () => {
        if (current) setRefused(true);
      },
    );
    return () => {
      current = false;
    };
  }, [enabled, platform, code, ctrl, alt, shift, meta]);

  const error = useQuickChatShortcutError();
  return enabled ? error : null;
}
