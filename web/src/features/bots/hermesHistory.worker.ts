import { readHermesSnapshot } from "./hermesDatabase";

self.onmessage = ({ data }: MessageEvent<File>) => {
  void readHermesSnapshot(data).then((result) => {
    self.postMessage(result);
  });
};
