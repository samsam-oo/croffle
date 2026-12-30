import { RpcError } from "../features/connection/rpc";
import { RpcMethod } from "../generated/croffle/v1/rpc_pb";
import { domainFixture, type FixtureOptions } from "../preview/domainFixtures";

export const unavailableFixture: typeof fetch = () =>
  Promise.reject(new RpcError("unavailable"));

/**
 * Runs only an explicitly installed, memory-only fixture function. These
 * request-shaped records preserve existing UI fixture data, not HTTP/auth
 * coverage. Real transport and codec tests bypass this mock in setup.ts.
 */
export async function invokeFixture(
  fixture: typeof fetch,
  key: string,
  method: RpcMethod,
  options: FixtureOptions = {},
) {
  const { verb, path, body } = domainFixture(method, options);
  const headers = new Headers({
    Accept: "application/json",
    Authorization: `Bearer ${key}`,
  });
  if (body !== undefined)
    headers.set(
      "Content-Type",
      typeof body === "string" ? "application/json" : body.type,
    );
  if (options.etag) headers.set("If-None-Match", options.etag);
  if (options.scopes !== undefined)
    headers.set("X-Croffle-Scopes", String(options.scopes));
  const deadline = AbortSignal.timeout(options.timeoutMs ?? 30_000);
  const signal =
    options.signal === undefined
      ? deadline
      : AbortSignal.any([options.signal, deadline]);
  if (signal.aborted) throw new RpcError("cancelled");
  const response = await fixture(path, {
    method: verb,
    headers,
    ...(body === undefined ? {} : { body }),
    mode: "same-origin",
    credentials: "same-origin",
    cache: "no-store",
    redirect: "error",
    referrerPolicy:
      method === RpcMethod.VAULT_REQUESTS_CHANGE ||
      method === RpcMethod.VAULT_REQUESTS_GET ||
      method === RpcMethod.VAULT_GET ||
      method === RpcMethod.VAULT_CHANGE
        ? "strict-origin"
        : "no-referrer",
    signal,
  });
  const max = options.maxBytes ?? 128 * 1024 * 1024;
  if (Number(response.headers.get("Content-Length") ?? "0") > max)
    throw new RpcError("invalid");
  const reader = response.body?.getReader();
  const parts: Uint8Array[] = [];
  let size = 0;
  if (reader !== undefined) {
    try {
      for (
        let next = await reader.read();
        !next.done;
        next = await reader.read()
      ) {
        size += next.value.byteLength;
        if (size > max) {
          await reader.cancel();
          throw new RpcError("invalid");
        }
        parts.push(next.value);
      }
    } finally {
      reader.releaseLock();
    }
  }
  const bytes = new Uint8Array(size);
  let offset = 0;
  for (const part of parts) {
    bytes.set(part, offset);
    offset += part.byteLength;
  }
  const type = response.headers.get("Content-Type")?.split(";")[0] ?? "";
  // ImageDownload is a raw RPC method even when an older fixture record has
  // no HTTP Content-Type. Describe its bytes as opaque; the real image adapter
  // must still identify PNG/JPEG from their signature.
  const mime =
    method === RpcMethod.IMAGE_DOWNLOAD
      ? type || "application/octet-stream"
      : type === "application/octet-stream"
        ? type
        : "";
  return {
    status: response.status,
    raw: mime === "" ? new TextDecoder().decode(bytes) : "",
    etag: response.headers.get("ETag") ?? "",
    browser: response.headers.get("X-Croffle-Browser") === "1",
    mime,
    bytes,
  };
}
