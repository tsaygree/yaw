// A display row's preview box (DESIGN.md §9.5). Pure.
import type { DisplaySize } from '../contract/generated/DisplaySize';

/** A box of the row's height in the display's shape; 16:9 when the size isn't known. */
export function previewBox(size: DisplaySize | null, height = 27): { width: number; height: number } {
  const shape = size ?? { width: 16, height: 9 };
  return { width: Math.round((height * shape.width) / shape.height), height };
}
