import { t } from "../../i18n";
import type { Engine } from "../connection";

/**
 * Names the device that caused an event, in the language of the app: "you"
 * for this device, otherwise "another device", as devices have no names of
 * their own.
 */
export function actorName(
  actorId: bigint,
  engine: Pick<Engine, "deviceId">,
): string {
  return t(actorId === engine.deviceId ? "chat.actor.you" : "chat.actor.other");
}
