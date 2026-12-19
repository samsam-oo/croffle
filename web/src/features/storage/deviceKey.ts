/** Device keys are 32 random bytes from the engine, hex encoded (ADR 0007). */
const DEVICE_KEY = /^[0-9a-f]{64}$/;

export function isDeviceKey(value: unknown): value is string {
  return typeof value === "string" && DEVICE_KEY.test(value);
}
