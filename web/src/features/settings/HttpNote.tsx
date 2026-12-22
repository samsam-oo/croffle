/**
 * Beside the fields for a key or token: a reminder that plain HTTP does not
 * protect it on the way to the engine. Browsers treat this computer's own
 * address as secure, so nothing shows there or over HTTPS.
 */
export function HttpNote() {
  if (window.isSecureContext || window.location.protocol !== "http:") {
    return null;
  }
  return (
    <p role="note" className="text-xs text-warning">
      HTTP sends credentials unencrypted. Use a trusted network or HTTPS.
    </p>
  );
}
