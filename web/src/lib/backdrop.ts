import type { Board } from "./types";

type Look = Pick<Board, "color" | "style" | "image_id" | "dim">;

/** The attributes that show the background of a board on any element. */
export const backdrop = ({ color, style, image_id, dim }: Look) => ({
  "data-tone": color,
  "data-style": look({ style, image_id }),
  style: image_id ? `--image: url("/api/images/${image_id}"); --dim: ${dim}%` : undefined,
});

/** The kind of the background, for the text above it. */
export const look = ({ style, image_id }: Pick<Look, "style" | "image_id">) => (image_id ? "image" : style);

/** Makes a photo smaller, because the background of a screen needs no more than this. */
export async function shrink(file: File): Promise<File> {
  const limit = 2560;
  try {
    const picture = await createImageBitmap(file);
    const scale = Math.min(1, limit / Math.max(picture.width, picture.height));
    // An animation would lose its movement.
    if (file.type === "image/gif" || (scale === 1 && file.size < 1_000_000)) return file;
    const canvas = document.createElement("canvas");
    canvas.width = Math.round(picture.width * scale);
    canvas.height = Math.round(picture.height * scale);
    canvas.getContext("2d")!.drawImage(picture, 0, 0, canvas.width, canvas.height);
    const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/webp", 0.85));
    // Some browsers cannot write WebP and return a PNG.
    if (!blob || blob.type !== "image/webp") return file;
    return new File([blob], `${file.name.replace(/\.[^.]*$/, "")}.webp`, { type: blob.type });
  } catch {
    return file;
  }
}
