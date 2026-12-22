import type { Engine } from "../connection";

/**
 * Names the device that caused an event: "you" for this device, otherwise
 * "another device", as devices have no names of their own.
 */
export function actorName(
  actorId: bigint,
  engine: Pick<Engine, "deviceId">,
): string {
  return actorId === engine.deviceId ? "you" : "another device";
}
