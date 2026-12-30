import type { PlainKey } from "../../i18n";
import type { ImportedChat } from "./botImport";

export interface HermesHistory {
  chats: ImportedChat[];
  /** Keys, as the worker does not know the language of the app. */
  warnings: PlainKey[];
}

/** Only the explicit history preview loads SQLite. The worker owns the database
 * and its memory, and can be stopped even while SQLite is inside a query. */
export async function readHermesHistory(file: File): Promise<HermesHistory> {
  if (file.size > 64 * 1024 * 1024) {
    return { chats: [], warnings: ["bots.hermes.large"] };
  }
  try {
    const worker = new Worker(
      new URL("./hermesHistory.worker.ts", import.meta.url),
      {
        type: "module",
      },
    );
    let timer: number | undefined;
    try {
      return await new Promise<HermesHistory>((resolve, reject) => {
        timer = window.setTimeout(() => {
          resolve({ chats: [], warnings: ["bots.hermes.slow"] });
        }, 30_000);
        worker.onmessage = ({ data }: MessageEvent<HermesHistory>) => {
          resolve(data);
        };
        worker.onerror = worker.onmessageerror = () => {
          reject(new Error("History reader failed"));
        };
        worker.postMessage(file);
      });
    } finally {
      window.clearTimeout(timer);
      worker.terminate();
    }
  } catch {
    return { chats: [], warnings: ["bots.hermes.reader"] };
  }
}
