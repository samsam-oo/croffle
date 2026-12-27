type ScanResult =
  { text: string } | { error: "denied" | "unavailable" | "cancelled" };

/** Reuse one bounded canvas across frames; only load the decoder when scanning. */
async function reader(canvas: HTMLCanvasElement, maxSide: number) {
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context) throw new Error("Cannot read camera images.");
  // A static import would ship the QR decoder to every paired web client.
  const { default: decode } = await import("jsqr");
  return (source: CanvasImageSource, width: number, height: number) => {
    const scale = Math.min(1, maxSide / Math.max(width, height));
    const w = Math.round(width * scale);
    const h = Math.round(height * scale);
    if (canvas.width !== w) canvas.width = w;
    if (canvas.height !== h) canvas.height = h;
    context.drawImage(source, 0, 0, w, h);
    const { data } = context.getImageData(0, 0, w, h);
    return (
      decode(data, w, h, { inversionAttempts: "dontInvert" })?.data ?? null
    );
  };
}

/** The caller validates the text. Stopping explicitly never calls onResult. */
export function scanQr(
  video: HTMLVideoElement,
  onResult: (result: ScanResult) => void,
): () => void {
  const controller = new AbortController();
  const { signal } = controller;
  const canvas = document.createElement("canvas");
  let stream: MediaStream | undefined;
  let timer: number | undefined;

  function stop() {
    if (signal.aborted) return;
    controller.abort();
    window.clearTimeout(timer);
    if (stream) {
      for (const track of stream.getTracks()) track.stop();
      if (video.srcObject === stream) video.srcObject = null;
    }
    canvas.width = 0;
  }

  function finish(result: ScanResult) {
    if (signal.aborted) return;
    stop();
    onResult(result);
  }

  const cancel = () => {
    finish({ error: "cancelled" });
  };
  const unavailable = () => {
    finish({ error: "unavailable" });
  };
  document.addEventListener(
    "visibilitychange",
    () => {
      if (document.hidden) cancel();
    },
    { signal },
  );
  window.addEventListener("pagehide", cancel, { signal });

  async function start() {
    stream = await navigator.mediaDevices.getUserMedia({
      video: { facingMode: { ideal: "environment" } },
      audio: false,
    });
    // Permission prompts can outlive the screen that opened them.
    if (signal.aborted) {
      for (const track of stream.getTracks()) track.stop();
      return;
    }
    for (const track of stream.getTracks()) {
      if (track.readyState === "ended") {
        unavailable();
        return;
      }
      track.addEventListener("ended", unavailable, { signal });
    }
    video.addEventListener("error", unavailable, { signal });
    video.addEventListener("ended", unavailable, { signal });
    video.srcObject = stream;
    const [, read] = await Promise.all([video.play(), reader(canvas, 800)]);

    function frame() {
      if (signal.aborted) return;
      let text: string | null = null;
      try {
        if (video.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA) {
          text = read(video, video.videoWidth, video.videoHeight);
        }
      } catch {
        unavailable();
        return;
      }
      if (text !== null) finish({ text });
      else timer = window.setTimeout(frame, 200);
    }
    frame();
  }

  if (document.hidden) queueMicrotask(cancel);
  else
    void start().catch((error: unknown) => {
      if (
        !stream &&
        error instanceof DOMException &&
        error.name === "NotAllowedError"
      ) {
        finish({ error: "denied" });
      } else unavailable();
    });
  return stop;
}

/** Decode the capture locally, honoring the camera's EXIF orientation. */
export async function readQrPhoto(file: File): Promise<string | null> {
  const canvas = document.createElement("canvas");
  let photo: ImageBitmap | undefined;
  try {
    photo = await createImageBitmap(file, { imageOrientation: "from-image" });
    const read = await reader(canvas, 1280);
    return read(photo, photo.width, photo.height);
  } catch {
    return null;
  } finally {
    photo?.close();
    canvas.width = 0;
  }
}
