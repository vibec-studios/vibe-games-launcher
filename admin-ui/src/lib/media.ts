// Prüfung von Bilddateien vor dem Hochladen.

import { formatBytes } from "./format";

export const IMAGE_TYPES = ["image/png", "image/jpeg", "image/webp", "image/gif"];
export const IMAGE_ACCEPT = ".png,.jpg,.jpeg,.webp,.gif,image/png,image/jpeg,image/webp,image/gif";

const EXT = /\.(png|jpe?g|webp|gif)$/i;

export function validateImage(file: File, maxBytes: number): string | null {
  if (!IMAGE_TYPES.includes(file.type) && !EXT.test(file.name)) {
    return `„${file.name}“ ist kein unterstütztes Bild (PNG, JPEG, WebP oder GIF).`;
  }
  if (file.size > maxBytes) {
    return `„${file.name}“ ist zu groß (${formatBytes(file.size)}, erlaubt sind ${formatBytes(maxBytes)}).`;
  }
  return null;
}
