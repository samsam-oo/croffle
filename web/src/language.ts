import { useEffect } from "react";
import { RpcMethod } from "./generated/croffle/v1/rpc_pb";

import type { Engine } from "./features/connection";
import { request } from "./features/connection/http";
import { useLocale } from "./i18n";

/**
 * Tells the engine the language for its alerts to this device: whenever the
 * connection is up again, and with each change. An engine from before that
 * refuses it, and its alerts stay English.
 */
export function useEngineLanguage({
  status,
  key,
}: Pick<Engine, "status" | "key">): void {
  const language = useLocale();
  const online = status === "online" && key !== "";
  useEffect(() => {
    if (!online) return;
    request(RpcMethod.ALERT_POLICY_SET, key, { language }).catch(
      () => undefined,
    );
  }, [online, key, language]);
}
