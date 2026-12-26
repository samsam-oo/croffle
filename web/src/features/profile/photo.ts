/** Only the square crop travels to the engine, never the source or metadata. */
export async function profilePhoto(file: File): Promise<string> {
  if (
    file.size > 16 * 1024 * 1024 ||
    !/^image\/(?:jpeg|png|webp)$/.test(file.type)
  ) {
    throw new Error("Choose a JPEG, PNG or WebP up to 16 MB.");
  }
  const image = await createImageBitmap(file);
  try {
    const canvas = document.createElement("canvas");
    const side = Math.min(image.width, image.height);
    canvas.width = canvas.height = Math.min(side, 256);
    const context = canvas.getContext("2d");
    if (context === null) throw new Error("Cannot resize this photo.");
    context.drawImage(
      image,
      (image.width - side) / 2,
      (image.height - side) / 2,
      side,
      side,
      0,
      0,
      canvas.width,
      canvas.height,
    );
    const prefix = "data:image/jpeg;base64,";
    // A detailed 256px photo can exceed the 32 KiB limit at high quality.
    for (const quality of [0.86, 0.7, 0.5, 0.35]) {
      const url = canvas.toDataURL("image/jpeg", quality);
      if (!url.startsWith(prefix)) break;
      const encoded = url.slice(prefix.length);
      const padding = encoded.endsWith("==")
        ? 2
        : encoded.endsWith("=")
          ? 1
          : 0;
      if ((encoded.length / 4) * 3 - padding <= 32 * 1024) return encoded;
    }
    throw new Error("Cannot fit this photo within 32 KiB.");
  } finally {
    image.close();
  }
}
