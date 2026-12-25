import type { Part } from "./source.ts"

type ToolPart = Extract<Part, { kind: "tool" }>

/** Parts as they are drawn: tool calls that follow each other share one box. */
export type PartGroup =
  | { kind: "tools"; id: string; parts: ToolPart[] }
  | { kind: "single"; part: Exclude<Part, ToolPart> }

/** Puts neighboring tool calls together and leaves everything else in its order. */
export function groupParts(parts: readonly Part[]): PartGroup[] {
  const groups: PartGroup[] = []
  for (const part of parts) {
    const last = groups.at(-1)
    if (part.kind !== "tool") groups.push({ kind: "single", part })
    else if (last?.kind === "tools") last.parts.push(part)
    else groups.push({ kind: "tools", id: part.id, parts: [part] })
  }
  return groups
}
