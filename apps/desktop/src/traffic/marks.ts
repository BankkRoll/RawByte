import type { Color } from "@rawbyte/protocol"

/** The colors that a request can be marked with. */
export const MARK_COLORS = [
  "red",
  "orange",
  "yellow",
  "green",
  "blue",
  "purple",
  "gray",
] as const satisfies readonly Color[]

/** Names one color mark. */
export type MarkColor = (typeof MARK_COLORS)[number]

/** The class that fills an element with a color mark. */
export const MARK_FILLS: Readonly<Record<MarkColor, string>> = {
  red: "bg-method-delete",
  orange: "bg-severity-high",
  yellow: "bg-warning",
  green: "bg-success",
  blue: "bg-info",
  purple: "bg-method-other",
  gray: "bg-muted-foreground",
}

/** Whether a stored color is one that the interface can show. */
export function isMarkColor(color: string | null): color is MarkColor {
  return MARK_COLORS.some((known) => known === color)
}
