import type { Engine } from "../connection";

/**
 * Names the device that caused an event: "you" for this device, otherwise
 * its ID, marked when it has been revoked since.
 */
export function actorName(
  actorId: bigint,
  engine: Pick<Engine, "deviceId" | "devices">,
): string {
  if (actorId === engine.deviceId) {
    return "you";
  }
  const revoked = engine.devices.some(
    (device) => BigInt(device.id) === actorId && device.revoked,
  );
  const name = `device ${actorId.toString()}`;
  return revoked ? `${name} (revoked)` : name;
}
