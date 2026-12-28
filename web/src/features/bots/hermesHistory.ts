import type { ImportedChat } from "./botImport";

export interface HermesHistory {
  chats: ImportedChat[];
  warnings: string[];
}

export const INVALID_HERMES_DATABASE =
  "Could not read the Hermes database. Use an intact state.db from a consistent SQLite backup or turn off chat history.";

export function hermesJournalProblem(source: "node" | "desktop app"): string {
  return `state.db changed or its journal couldn't be read safely. Stop writes and retry. If writes have stopped, update the ${source}, use a consistent SQLite backup or turn off chat history.`;
}

export const LARGE_HERMES_HINT =
  "For state.db over 64 MiB and up to 8 GiB, select a connected node by name or a detected bot under Local in the desktop app. Turn on Include chat history to preview recent chats.";

/** Only the explicit history preview loads SQLite. The worker owns the database
 * and its memory, and can be stopped even while SQLite is inside a query. */
export async function readHermesHistory(file: File): Promise<HermesHistory> {
  if (file.size > 64 * 1024 * 1024) {
    return { chats: [], warnings: [`Skipped database. ${LARGE_HERMES_HINT}`] };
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
          resolve({
            chats: [],
            warnings: [
              "Reading the database took too long. Export fewer chats instead.",
            ],
          });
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
    return {
      chats: [],
      warnings: ["Could not open the Hermes history reader."],
    };
  }
}
