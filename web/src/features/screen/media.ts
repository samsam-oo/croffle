import { create, type MessageInitShape, toBinary } from "@bufbuild/protobuf";

import { RpcMediaOpenSchema } from "../../generated/croffle/v1/rpc_pb";

/** Typed opening only; the selected stream retains its own bounded protocol. */
export const MEDIA_PROTOCOL = "croffle.media.v1";

/** Media credentials and targets never travel in a URL. */
export function mediaUrl(base: string): string {
  const url = new URL("/rpc/media", base);
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  return url.href;
}

export function mediaOpenFrame(
  key: string,
  stream: Exclude<
    MessageInitShape<typeof RpcMediaOpenSchema>["stream"],
    undefined | { case: undefined }
  >,
): Uint8Array<ArrayBuffer> {
  return toBinary(
    RpcMediaOpenSchema,
    create(RpcMediaOpenSchema, { key, stream }),
  );
}
