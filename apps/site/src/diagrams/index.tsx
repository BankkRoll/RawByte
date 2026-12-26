import { architecture } from "./architecture.tsx"
import { callbacks, findings, intercept, remote } from "./chains.tsx"
import type { Diagram } from "./drawing.tsx"
import { gate } from "./gate.tsx"

const DIAGRAMS: Record<string, Diagram> = {
  architecture,
  callbacks,
  findings,
  gate,
  intercept,
  remote,
}

/**
 * Finds a drawing.
 *
 * @throws {Error} When there is none with this name.
 */
export function diagramOf(name: string): Diagram {
  const diagram = DIAGRAMS[name]
  if (diagram === undefined) {
    throw new Error(
      `unknown diagram ${name}, use one of: ${Object.keys(DIAGRAMS).join(", ")}`
    )
  }
  return diagram
}
