export interface PixelSize {
  readonly width: number;
  readonly height: number;
}

/** The size a PNG or JPEG states, or null when it is not where it should be. */
export function pixelSize(bytes: Uint8Array<ArrayBuffer>): PixelSize | null {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.length);
  try {
    if (view.getUint8(0) === 0x89) {
      return { width: view.getUint32(16), height: view.getUint32(20) };
    }
    let at = 2;
    for (;;) {
      if (view.getUint8(at) !== 0xff) return null;
      const marker = view.getUint8(at + 1);
      if (marker === 0xff) {
        at += 1;
      } else if (marker === 0x01 || (marker >= 0xd0 && marker <= 0xd8)) {
        at += 2;
      } else if (marker === 0xd9 || marker === 0xda) {
        return null;
      } else if (
        marker >= 0xc0 &&
        marker <= 0xcf &&
        ![0xc4, 0xc8, 0xcc].includes(marker)
      ) {
        return {
          width: view.getUint16(at + 7),
          height: view.getUint16(at + 5),
        };
      } else {
        at += 2 + view.getUint16(at + 2);
      }
    }
  } catch {
    // It ends before.
    return null;
  }
}
