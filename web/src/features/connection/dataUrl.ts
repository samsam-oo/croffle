/**
 * `blob` as a `data:` URL, always in base64. Pictures show by one, as the
 * app's policy allows no `blob:` picture.
 */
export function dataUrl(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === "string") {
        resolve(reader.result);
      } else {
        reject(new Error("unreadable file"));
      }
    };
    reader.onerror = () => {
      reject(new Error("unreadable file"));
    };
    reader.readAsDataURL(blob);
  });
}
