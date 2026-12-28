import {
  VaultError,
  vaultRequest,
  type ControlAction,
  type Item,
  type Provider,
} from "./api";

const PATH = "/api/vault/passkey";

export class PasskeyError extends Error {
  constructor() {
    super("Could not verify your croffle passkey.");
  }
}

export interface PasskeyStatus {
  readonly locked: boolean;
  readonly epoch: number;
  readonly origin: string | null;
}

interface Prompt<T> {
  readonly token: string;
  readonly options: { readonly publicKey: T };
}

interface Registration {
  readonly rp: PublicKeyCredentialRpEntity;
  readonly user: { id: string; name: string; displayName: string };
  readonly challenge: string;
  readonly timeout: number;
  readonly pubKeyCredParams: PublicKeyCredentialParameters[];
}

interface Authentication {
  readonly rpId: string;
  readonly challenge: string;
  readonly timeout: number;
  readonly allowCredentials: { id: string }[];
}

export function supportsPasskeys() {
  const { hostname, protocol } = window.location;
  return (
    window.isSecureContext &&
    (protocol === "https:" || hostname === "localhost") &&
    !/^[\d.]+$|:/.test(hostname) &&
    "PublicKeyCredential" in window &&
    "credentials" in navigator
  );
}

// Convert the WebAuthn binary fields explicitly: older mobile browsers
// implement create/get but not parseCreationOptionsFromJSON or toJSON.
function decode(value: string) {
  const binary = atob(value.replaceAll("-", "+").replaceAll("_", "/"));
  return Uint8Array.from(binary, (byte) => byte.charCodeAt(0));
}

function encode(value: ArrayBuffer) {
  return btoa(String.fromCharCode(...new Uint8Array(value)))
    .replaceAll("+", "-")
    .replaceAll("/", "_")
    .replace(/=+$/, "");
}

function identity(key: PublicKeyCredential) {
  return { type: key.type, id: key.id, rawId: encode(key.rawId) };
}

export function passkeyStatus(engineKey: string, signal: AbortSignal) {
  return vaultRequest<PasskeyStatus>(engineKey, PATH, { op: "status" }, signal);
}

export async function registerPasskey(engineKey: string, signal: AbortSignal) {
  const {
    token,
    options: { publicKey },
  } = await vaultRequest<Prompt<Registration>>(
    engineKey,
    PATH,
    { op: "begin_registration" },
    signal,
  );
  if (publicKey.rp.id !== window.location.hostname) throw new PasskeyError();
  const key = await navigator.credentials.create({
    signal,
    publicKey: {
      rp: publicKey.rp,
      user: { ...publicKey.user, id: decode(publicKey.user.id) },
      challenge: decode(publicKey.challenge),
      timeout: publicKey.timeout,
      pubKeyCredParams: publicKey.pubKeyCredParams,
      attestation: "none",
      authenticatorSelection: {
        residentKey: "required",
        requireResidentKey: true,
        userVerification: "required",
      },
    },
  });
  if (
    !(key instanceof PublicKeyCredential) ||
    !(key.response instanceof AuthenticatorAttestationResponse)
  ) {
    throw new PasskeyError();
  }
  return vaultRequest<PasskeyStatus>(
    engineKey,
    PATH,
    {
      op: "register",
      token,
      credential: {
        ...identity(key),
        response: {
          attestationObject: encode(key.response.attestationObject),
          clientDataJSON: encode(key.response.clientDataJSON),
        },
      },
    },
    signal,
  );
}

async function sign(
  { token, options: { publicKey } }: Prompt<Authentication>,
  signal?: AbortSignal,
) {
  // Only croffle's exact host, never the destination site or a parent domain.
  if (
    !supportsPasskeys() ||
    publicKey.rpId !== window.location.hostname ||
    publicKey.allowCredentials.length !== 1
  ) {
    throw new PasskeyError();
  }
  const key = await navigator.credentials.get({
    ...(signal ? { signal } : {}),
    publicKey: {
      rpId: publicKey.rpId,
      challenge: decode(publicKey.challenge),
      timeout: publicKey.timeout,
      userVerification: "required",
      allowCredentials: publicKey.allowCredentials.map(({ id }) => ({
        type: "public-key",
        id: decode(id),
      })),
    },
  });
  if (
    !(key instanceof PublicKeyCredential) ||
    !(key.response instanceof AuthenticatorAssertionResponse)
  ) {
    throw new PasskeyError();
  }
  const { authenticatorData, clientDataJSON, signature, userHandle } =
    key.response;
  return {
    token,
    credential: {
      ...identity(key),
      response: {
        authenticatorData: encode(authenticatorData),
        clientDataJSON: encode(clientDataJSON),
        signature: encode(signature),
        userHandle: userHandle === null ? null : encode(userHandle),
      },
    },
  };
}

export async function removePasskey(engineKey: string, signal: AbortSignal) {
  const prompt = await vaultRequest<Prompt<Authentication>>(
    engineKey,
    PATH,
    { op: "begin_removal" },
    signal,
  );
  const passkey = await sign(prompt, signal);
  return vaultRequest<PasskeyStatus>(
    engineKey,
    PATH,
    { op: "remove", passkey },
    signal,
  );
}

type Approval =
  | {
      op: "approve";
      id: string;
      origin: string;
      item_id?: string;
      once?: true;
      save?: true;
    }
  | { op: "approve_control"; action: ControlAction; epoch: number }
  | { op: "approve_grant"; epoch: number; item: Item }
  | { op: "approve_grant"; epoch: number; provider: Provider };

/** Bind verification to the reviewed choice, never to the private values. */
export async function approveRequest(
  engineKey: string,
  approval: Approval,
  signal: AbortSignal,
) {
  try {
    const prompt = await vaultRequest<
      Prompt<Authentication> | { required: unknown }
    >(engineKey, PATH, approval, signal);
    signal.throwIfAborted();
    if ("required" in prompt) {
      if (prompt.required !== false) throw new PasskeyError();
      return undefined;
    }
    return await sign(prompt, signal);
  } catch (error) {
    if (error instanceof VaultError && error.status !== 403) throw error;
    // Never surface the authenticator's raw exception or silently downgrade.
    throw new PasskeyError();
  }
}
