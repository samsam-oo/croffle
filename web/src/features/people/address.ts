const USERNAME = /^[a-z0-9_]{3,32}$/;
const LOOPBACK = /^127\.0\.0\.1:([1-9]\d{0,4})$/;
const LABEL = /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/;
const PRIVATE = /(?:^|\.)(?:localhost|local|internal|localdomain|home\.arpa)$/;

/** Match the engine's canonical authorities. Never navigate or fetch a peer. */
export function validDomain(domain: string): boolean {
  const local = LOOPBACK.exec(domain);
  if (local) return Number(local[1]) <= 65535;
  if (
    domain.length > 253 ||
    !domain.includes(".") ||
    PRIVATE.test(domain) ||
    !domain.split(".").every((label) => LABEL.test(label)) ||
    /\.\d+$/.test(domain)
  )
    return false;
  const url = `https://${domain}`;
  return URL.canParse(url) && new URL(url).hostname === domain;
}

export function validUsername(username: string): boolean {
  return USERNAME.test(username);
}

export function qualified(username: string): boolean {
  const at = username.indexOf("@");
  return (
    at > 0 &&
    validUsername(username.slice(0, at)) &&
    validDomain(username.slice(at + 1))
  );
}

export function handle(username: string): string {
  return username.includes("@") ? username : `@${username}`;
}

/** A friend link carries a public address, never a token or the app's current URL. */
export function friendLink(address: string): string {
  const domain = address.slice(address.indexOf("@") + 1);
  const scheme = LOOPBACK.test(domain) ? "http" : "https";
  return `${scheme}://${domain}/chats/people#friend=${address}`;
}

export function friendFragment(hash: string): string | null {
  if (!hash.startsWith("#friend=")) return null;
  const address = hash.slice("#friend=".length);
  return qualified(address) ? address : null;
}

/** A pasted URL must match the address it claims to share, down to the origin. */
export function friendInput(input: string): string | null {
  const value = input.trim();
  const hash = value.indexOf("#");
  if (hash !== -1) {
    const address = friendFragment(value.slice(hash));
    return address !== null && value === friendLink(address) ? address : null;
  }
  if (!/^[A-Za-z0-9_@.:-]+$/.test(value)) return null;
  const username = value.toLowerCase();
  if (qualified(username)) return username;
  const local = username.replace(/^@/, "");
  return validUsername(local) ? local : null;
}
