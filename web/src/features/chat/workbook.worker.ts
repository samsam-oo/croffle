import { NoWorkbookError, WorkbookError, workbookText } from "./asking/xlsx";
import type { WorkbookAnswer, WorkbookQuestion } from "./extract";

/** Most bytes unpacked from one workbook; a sheet only as far as it is read. */
const MAX_UNPACKED = 64 * 1024 * 1024;

async function read({
  bytes,
  limit,
}: WorkbookQuestion): Promise<WorkbookAnswer> {
  try {
    return { text: await workbookText(bytes, limit, MAX_UNPACKED) };
  } catch (error) {
    return error instanceof WorkbookError && !(error instanceof NoWorkbookError)
      ? { problem: error.problem }
      : {};
  }
}

self.onmessage = ({ data }: MessageEvent<WorkbookQuestion>) => {
  void read(data).then((answer) => {
    self.postMessage(answer);
  });
};
