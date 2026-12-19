import { isDeviceKey } from "./deviceKey";

/**
 * Browser vault: the device key as AES-GCM ciphertext in IndexedDB, next to
 * the non-extractable wrapping key that sealed it. Script on this origin can
 * still ask the browser to decrypt; the vault only keeps the key material
 * out of reach of storage dumps and exports.
 */
export const VAULT_DATABASE = "croffle";
export const VAULT_STORE = "credentials";
export const WRAPPING_ENTRY = "wrapping-key";
export const SEALED_ENTRY = "device-key";

const ALGORITHM = "AES-GCM";
const IV_BYTES = 12;
const ASSOCIATED_DATA = new TextEncoder().encode("croffle device key v1");

interface Sealed {
  iv: Uint8Array<ArrayBuffer>;
  data: Uint8Array<ArrayBuffer>;
}

const UNREADABLE = "The saved device key is unreadable.";

function request<T>(pending: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    pending.onsuccess = () => {
      resolve(pending.result);
    };
    pending.onerror = () => {
      reject(new Error("Browser storage failed.", { cause: pending.error }));
    };
  });
}

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const pending = indexedDB.open(VAULT_DATABASE, 1);
    pending.onupgradeneeded = () => {
      pending.result.createObjectStore(VAULT_STORE);
    };
    pending.onsuccess = () => {
      const database = pending.result;
      // Another tab upgrading or deleting the database must not wait on us.
      database.onversionchange = () => {
        database.close();
      };
      resolve(database);
    };
    pending.onerror = () => {
      reject(
        new Error("Browser storage is unavailable.", { cause: pending.error }),
      );
    };
  });
}

function committed(transaction: IDBTransaction): Promise<void> {
  return new Promise((resolve, reject) => {
    transaction.oncomplete = () => {
      resolve();
    };
    transaction.onerror = transaction.onabort = () => {
      reject(
        new Error("Browser storage failed.", { cause: transaction.error }),
      );
    };
  });
}

async function write(apply: (store: IDBObjectStore) => void): Promise<void> {
  const database = await open();
  try {
    const transaction = database.transaction(VAULT_STORE, "readwrite");
    apply(transaction.objectStore(VAULT_STORE));
    await committed(transaction);
  } finally {
    database.close();
  }
}

/** Copies stored bytes; a structured clone may come from another realm. */
function bytes(value: unknown): Uint8Array<ArrayBuffer> | null {
  if (
    !ArrayBuffer.isView(value) ||
    Object.prototype.toString.call(value) !== "[object Uint8Array]"
  ) {
    return null;
  }
  return new Uint8Array(
    value.buffer,
    value.byteOffset,
    value.byteLength,
  ).slice();
}

function unseal(value: unknown): Sealed | null {
  if (typeof value !== "object" || value === null) return null;
  const fields = value as Partial<Record<keyof Sealed, unknown>>;
  const iv = bytes(fields.iv);
  const data = bytes(fields.data);
  return iv?.length === IV_BYTES && data !== null ? { iv, data } : null;
}

function isWrappingKey(value: unknown): value is CryptoKey {
  return (
    value instanceof CryptoKey &&
    value.algorithm.name === ALGORITHM &&
    !value.extractable &&
    value.usages.includes("decrypt")
  );
}

export async function loadSealed(): Promise<string | null> {
  const database = await open();
  let wrapping: unknown;
  let sealed: unknown;
  try {
    const store = database
      .transaction(VAULT_STORE, "readonly")
      .objectStore(VAULT_STORE);
    [wrapping, sealed] = await Promise.all([
      request<unknown>(store.get(WRAPPING_ENTRY)),
      request<unknown>(store.get(SEALED_ENTRY)),
    ]);
  } finally {
    database.close();
  }
  if (wrapping === undefined && sealed === undefined) return null;
  const contents = unseal(sealed);
  if (!isWrappingKey(wrapping) || contents === null) {
    throw new Error(UNREADABLE);
  }
  let plain: ArrayBuffer;
  try {
    plain = await crypto.subtle.decrypt(
      { name: ALGORITHM, iv: contents.iv, additionalData: ASSOCIATED_DATA },
      wrapping,
      contents.data,
    );
  } catch (cause) {
    throw new Error(UNREADABLE, { cause });
  }
  const key = new TextDecoder().decode(plain);
  if (!isDeviceKey(key)) throw new Error(UNREADABLE);
  return key;
}

/** Seals `key` under a fresh wrapping key and replaces both entries. */
export async function saveSealed(key: string): Promise<void> {
  const wrapping = await crypto.subtle.generateKey(
    { name: ALGORITHM, length: 256 },
    false,
    ["encrypt", "decrypt"],
  );
  const iv = crypto.getRandomValues(new Uint8Array(IV_BYTES));
  const data = new Uint8Array(
    await crypto.subtle.encrypt(
      { name: ALGORITHM, iv, additionalData: ASSOCIATED_DATA },
      wrapping,
      new TextEncoder().encode(key),
    ),
  );
  const sealed: Sealed = { iv, data };
  await write((store) => {
    store.put(wrapping, WRAPPING_ENTRY);
    store.put(sealed, SEALED_ENTRY);
  });
}

export async function clearSealed(): Promise<void> {
  await write((store) => {
    store.delete(WRAPPING_ENTRY);
    store.delete(SEALED_ENTRY);
  });
}
