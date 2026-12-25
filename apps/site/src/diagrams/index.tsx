import type { ReactNode } from "react"

import { Box, Drawing, Line } from "./drawing.tsx"

/** A drawing for wide and narrow pages, with the same content in words. */
interface Diagram {
  text: string
  drawing: ReactNode
}

const SOURCES = ["Browser and proxy", "Replay and Fuzz", "Scanner", "Agent"]
const ROW = 36
const GAP = 12

const gate: Diagram = {
  text: "The browser, Replay, Fuzz, the scanner and the agent all send their requests to the gate. The gate passes a request on to a target in the scope, or blocks it and names the rule.",
  drawing: (
    <>
      <Drawing size="wide" width={660} height={180}>
        {SOURCES.map((name, index) => {
          const y = index * (ROW + GAP)
          return (
            <g key={name}>
              <Box x={0} y={y} width={168} height={ROW} name={name} />
              <Line points={`168,${y + 18.5} 200.5,${y + 18.5} 200.5,90.5`} />
            </g>
          )
        })}
        <Line points="200.5,90.5 232,90.5" head="right" />
        <Box
          x={232}
          y={42}
          width={176}
          height={96}
          tone="main"
          name="Gate"
          lines={["scope and hours", "limits", "every address"]}
        />
        <Line points="408,66.5 440.5,66.5 440.5,42.5 472,42.5" head="right" />
        <Box
          x={472}
          y={14}
          width={188}
          height={58}
          tone="good"
          name="Target in scope"
          lines={["sent and recorded"]}
        />
        <Line
          points="408,114.5 440.5,114.5 440.5,137.5 472,137.5"
          head="right"
          isDotted
        />
        <Box
          x={472}
          y={108}
          width={188}
          height={58}
          tone="bad"
          name="Blocked"
          lines={["with the exact rule"]}
        />
      </Drawing>
      <Drawing size="narrow" width={300} height={334}>
        <Box
          x={0}
          y={0}
          width={300}
          height={76}
          name="Anything that sends"
          lines={["browser, Replay, Fuzz,", "scanner, agent"]}
        />
        <Line points="150.5,76 150.5,104" head="down" />
        <Box
          x={0}
          y={104}
          width={300}
          height={94}
          tone="main"
          name="Gate"
          lines={["scope and hours", "limits", "every address"]}
        />
        <Line points="70.5,198 70.5,242" head="down" />
        <Line points="229.5,198 229.5,242" head="down" isDotted />
        <Box
          x={0}
          y={242}
          width={142}
          height={76}
          tone="good"
          name="In scope"
          lines={["sent and", "recorded"]}
        />
        <Box
          x={158}
          y={242}
          width={142}
          height={76}
          tone="bad"
          name="Blocked"
          lines={["with the", "exact rule"]}
        />
      </Drawing>
    </>
  ),
}

const DIAGRAMS: Record<string, Diagram> = { gate }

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
