import { readFile } from "node:fs/promises";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { HELLO, pdfFile, THANKS } from "../../test/pdf";
import { ExtractError } from "./extract";
import { pdfText } from "./pdf";

interface PdfWorkerModule {
  readonly WorkerMessageHandler: {
    readonly initializeFromPort: (port: MessagePort) => void;
  };
}

/** It has no types of its own. */
const WORKER = "pdfjs-dist/legacy/build/pdf.worker.min.mjs";

/** PDF.js's own worker on this thread, which has none, behind a real port. */
class LocalWorker {
  static ended = 0;
  readonly #ports = new MessageChannel();
  readonly postMessage = this.#ports.port1.postMessage.bind(this.#ports.port1);

  constructor() {
    const loading = import(
      /* @vite-ignore */ WORKER
    ) as Promise<PdfWorkerModule>;
    void loading.then(({ WorkerMessageHandler }) => {
      WorkerMessageHandler.initializeFromPort(this.#ports.port2);
    });
  }

  addEventListener(kind: string, listener: (event: Event) => void) {
    this.#ports.port1.addEventListener(kind, listener);
    this.#ports.port1.start();
  }

  removeEventListener(kind: string, listener: (event: Event) => void) {
    this.#ports.port1.removeEventListener(kind, listener);
  }

  terminate() {
    LocalWorker.ended += 1;
    this.#ports.port1.close();
  }
}

const read = (bytes: Uint8Array<ArrayBuffer>) =>
  pdfText(bytes, new AbortController().signal);

beforeEach(() => {
  LocalWorker.ended = 0;
  vi.stubGlobal("Worker", LocalWorker);
  vi.stubGlobal("fetch", async (path: string) => {
    // The dev server adds a query, the build a hash.
    const [, name = ""] = /\/cmaps\/([\w-]+\.bcmap)/u.exec(path) ?? [];
    return new Response(
      await readFile(`node_modules/pdfjs-dist/cmaps/${name}`),
    );
  });
});

describe("pdfText", () => {
  it("reads Korean text whose characters only a CMap file tells", async () => {
    expect(await read(pdfFile([[HELLO, THANKS]]))).toEqual({
      text: "안녕하세요\n감사합니다",
      truncated: false,
    });
    expect(LocalWorker.ended).toBe(1);
  });

  it("says which page a text is from and skips those without any", async () => {
    expect((await read(pdfFile([[HELLO], [], [THANKS]]))).text).toBe(
      "Page 1:\n안녕하세요\n\nPage 3:\n감사합니다",
    );
  });

  it.each<[string, Uint8Array<ArrayBuffer>, RegExp]>([
    ["one without text", pdfFile([[]]), /no text.*screenshot/u],
    [
      "one with a password",
      pdfFile([[HELLO]], { locked: true }),
      /password.*copy without one/u,
    ],
    [
      "a damaged one",
      Uint8Array.from(new TextEncoder().encode("%PDF-1.4\nnothing")),
      /could not be read/u,
    ],
  ])("says what to do about %s", async (_, bytes, problem) => {
    await expect(read(bytes)).rejects.toThrow(problem);
    expect(LocalWorker.ended).toBe(1);
  });

  it("ends the worker as soon as the file is removed", async () => {
    const removed = new AbortController();
    const reading = pdfText(pdfFile([[HELLO]]), removed.signal);
    removed.abort();
    await expect(reading).rejects.toBeInstanceOf(ExtractError);
    expect(LocalWorker.ended).toBe(1);
  });
});
