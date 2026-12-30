/** Read marks and chat file transfer over the shared, authenticated RPC link. */
import { create } from "@bufbuild/protobuf";

import {
  RpcDownloadSchema,
  RpcListFilesSchema,
  RpcMarkReadSchema,
  RpcUploadSchema,
} from "../../generated/croffle/v1/rpc_pb";
import type { ChatFile, ReadMark, SentFile } from "./types";
import { invalid, RequestError } from "./http";
import {
  MAX_FILE_BYTES,
  MAX_FILE_NAME,
  MAX_FILE_TEXT_BYTES,
  MAX_IMAGES,
  isUploadId,
} from "./protocol";
import type { RpcClient, RpcRequest } from "./rpc";
import { rpcFor, RpcError } from "./rpc";

const SHORT_LIMIT_MS = 15_000;
const TRANSFER_LIMIT_MS = 180_000;
const CHUNK_BYTES = 48 * 1024;
const MAX_INT64 = 2n ** 63n - 1n;
const ERROR_STATUS: Readonly<Record<string, number>> = {
  invalid: 400,
  unauthorized: 401,
  forbidden: 403,
  not_found: 404,
  conflict: 409,
  limited: 429,
  timeout: 408,
  unavailable: 503,
};

/** Keep the existing consumer error contract, including pairing revocation. */
async function call(
  client: RpcClient,
  request: RpcRequest,
  timeoutMs: number,
  signal?: AbortSignal,
) {
  try {
    return await client.call(request, {
      timeoutMs,
      ...(signal === undefined ? {} : { signal }),
    });
  } catch (error) {
    if (!(error instanceof RpcError)) throw error;
    throw new RequestError(ERROR_STATUS[error.code] ?? 0, error.code);
  }
}

function checkCursor(cursor: bigint): void {
  if (cursor <= 0n || cursor > MAX_INT64) throw invalid();
}

/** Upload the original followed by extracted UTF-8 text, without base64. */
export async function uploadFile(key: string, file: SentFile): Promise<string> {
  const { name, type, data, text = "", truncated = false } = file;
  const extracted = new Blob([text]);
  const token = crypto.getRandomValues(new Uint8Array(16));
  const response = await call(
    rpcFor(key),
    {
      case: "upload",
      value: create(RpcUploadSchema, {
        token,
        name,
        kind: type,
        size: data.size,
        textSize: extracted.size,
        truncated,
      }),
      bytes: new Blob([data, extracted]),
    },
    TRANSFER_LIMIT_MS,
  );
  if (response.case !== "uploaded" || !isUploadId(response.value.id)) {
    throw invalid();
  }
  return response.value.id;
}

/** The ordered file labels of a message; no file bytes are fetched here. */
export async function chatFiles(
  key: string,
  cursor: bigint,
  signal?: AbortSignal,
): Promise<readonly ChatFile[]> {
  checkCursor(cursor);
  const response = await call(
    rpcFor(key),
    { case: "listFiles", value: create(RpcListFilesSchema, { cursor }) },
    SHORT_LIMIT_MS,
    signal,
  );
  if (response.case !== "files" || response.value.files.length > MAX_IMAGES) {
    throw invalid();
  }
  return response.value.files.map(({ name, kind, size, truncated }) => {
    const length = Array.from(name).length;
    if (
      length === 0 ||
      length > MAX_FILE_NAME ||
      (kind !== "text" &&
        kind !== "csv" &&
        kind !== "xlsx" &&
        kind !== "pdf") ||
      size === 0 ||
      size >
        (kind === "text" || kind === "csv"
          ? MAX_FILE_TEXT_BYTES
          : MAX_FILE_BYTES)
    ) {
      throw invalid();
    }
    return { name, type: kind, bytes: size, truncated };
  });
}

/** Download only the original, one bounded range at a time and in order. */
export async function chatFile(
  key: string,
  cursor: bigint,
  index: number,
  signal?: AbortSignal,
): Promise<Blob> {
  checkCursor(cursor);
  if (!Number.isInteger(index) || index < 0 || index >= MAX_IMAGES) {
    throw invalid();
  }
  const client = rpcFor(key);
  const deadline = Date.now() + TRANSFER_LIMIT_MS;
  const chunks: Uint8Array<ArrayBuffer>[] = [];
  let offset = 0;
  let size: number | undefined;
  do {
    const remaining = deadline - Date.now();
    if (remaining <= 0) throw new RequestError(408, "timeout");
    const response = await call(
      client,
      {
        case: "download",
        value: create(RpcDownloadSchema, { cursor, index, offset }),
      },
      remaining,
      signal,
    );
    if (response.case !== "data") throw invalid();
    const range = response.value;
    if (
      range.offset !== offset ||
      range.size === 0 ||
      range.size > MAX_FILE_BYTES ||
      (size !== undefined && range.size !== size) ||
      range.data.length !== Math.min(CHUNK_BYTES, range.size - offset)
    ) {
      throw invalid();
    }
    size = range.size;
    // RPC decoding owns an ArrayBuffer, never a shared-memory byte field.
    chunks.push(range.data as Uint8Array<ArrayBuffer>);
    offset += range.data.length;
  } while (offset < size);
  return new Blob(chunks, { type: "application/octet-stream" });
}

/** Monotone read marks keep the existing chat/room domain representation. */
export async function markRead(key: string, mark: ReadMark): Promise<void> {
  const response = await call(
    rpcFor(key),
    {
      case: "markRead",
      value: create(
        RpcMarkReadSchema,
        "chat" in mark
          ? { chat: BigInt(mark.chat), cursor: mark.cursor }
          : { room: mark.room, count: BigInt(mark.count) },
      ),
    },
    SHORT_LIMIT_MS,
  );
  if (response.case !== "ok") throw invalid();
}
