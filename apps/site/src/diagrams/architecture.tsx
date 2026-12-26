import { Column } from "./chain.tsx"
import { Box, Drawing, Line, type Diagram } from "./drawing.tsx"

const CALLERS = [
  "Window",
  "Command line",
  "MCP client",
  "Agent",
  "Pack, script",
]
const PARTS = ["Project storage", "HTTP client", "Secrets"]
const CALLER = 120
const PART = 200

/** How the parts of Rawbyte depend on each other. */
export const architecture: Diagram = {
  text: "The window, the command line, an MCP client, the agent, and a pack or script all send commands. Each passes the check of commands and permissions and reaches the engine. The engine uses project storage, secrets and the HTTP client. The HTTP client reaches a target only through the gate.",
  drawing: (
    <>
      <Drawing size="wide" width={660} height={398}>
        {CALLERS.map((name, index) => {
          const x = index * (CALLER + 15)
          return (
            <g key={name}>
              <Box x={x} y={0} width={CALLER} height={40} name={name} />
              <Line points={`${x + 60.5},40 ${x + 60.5},68`} head="down" />
            </g>
          )
        })}
        <Box
          x={0}
          y={68}
          width={660}
          height={58}
          name="Commands and permissions"
          lines={["one table for every caller"]}
        />
        <Line points="330.5,126 330.5,154" head="down" />
        <Box x={230} y={154} width={PART} height={40} name="Engine" />
        <Line points="330.5,194 330.5,230" head="down" />
        <Line points="330.5,212.5 100.5,212.5 100.5,230" head="down" />
        <Line points="330.5,212.5 560.5,212.5 560.5,230" head="down" />
        {PARTS.map((name, index) => (
          <Box
            key={name}
            x={index * (PART + 30)}
            y={230}
            width={PART}
            height={40}
            name={name}
          />
        ))}
        <Line points="330.5,270 330.5,298" head="down" />
        <Box x={230} y={298} width={PART} height={40} tone="main" name="Gate" />
        <Line points="330.5,338 330.5,358" head="down" />
        <Box x={230} y={358} width={PART} height={40} name="Target" />
      </Drawing>
      <Column
        steps={[
          {
            name: "Anything that asks",
            lines: [
              "window, command line, MCP client,",
              "agent, pack or script",
            ],
          },
          {
            name: "Commands and permissions",
            lines: ["one table for every caller"],
          },
          { name: "Engine", lines: ["with project storage and secrets"] },
          { name: "HTTP client", lines: ["announces each request"] },
          { name: "Gate", lines: ["the only way out"], tone: "main" },
          { name: "Target", lines: [] },
        ]}
      />
    </>
  ),
}
