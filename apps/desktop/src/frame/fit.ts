/**
 * Decides how many toolbar buttons fit before the rest move into a More menu.
 *
 * @param widths The width of each button, in order of importance.
 * @param available The width of the toolbar.
 * @param gap The space between two buttons.
 * @param moreWidth The width of the More button.
 * @param pinned How many leading buttons always stay visible.
 * @returns The number of leading buttons to show.
 * @example fitCount([80, 60, 60], 160, 4, 28, 1) // 1: a second button leaves no room for More
 */
export function fitCount(
  widths: readonly number[],
  available: number,
  gap: number,
  moreWidth: number,
  pinned: number
): number {
  const widthOf = (count: number) =>
    widths.slice(0, count).reduce((sum, width) => sum + width, 0) +
    gap * Math.max(0, count - 1)
  if (widthOf(widths.length) <= available) return widths.length
  let count = widths.length - 1
  while (count > pinned && widthOf(count) + gap + moreWidth > available) {
    count -= 1
  }
  return Math.max(count, Math.min(pinned, widths.length))
}
