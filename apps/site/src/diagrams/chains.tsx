import { Column, Row, type Step } from "./chain.tsx"
import type { Diagram } from "./drawing.tsx"

function chain(text: string, steps: readonly Step[]): Diagram {
  return {
    text,
    drawing: (
      <>
        <Row steps={steps} />
        <Column steps={steps} />
      </>
    ),
  }
}

/** The states of a finding. */
export const findings = chain(
  "A lead becomes reproduced, then challenged, then confirmed and finally reported. Only a person makes the step to confirmed.",
  [
    { name: "Lead", lines: ["looks wrong"] },
    { name: "Reproduced", lines: ["shown again"] },
    { name: "Challenged", lines: ["under doubt"] },
    { name: "Confirmed", lines: ["by a person"], tone: "main" },
    { name: "Reported", lines: ["handed over"] },
  ]
)

/** The way of a marker from a request to an event. */
export const callbacks = chain(
  "Rawbyte sends a request with a marker to the target. The target contacts your listener at the address in the marker. Rawbyte gets the event and names the request that caused it.",
  [
    { name: "Request", lines: ["Rawbyte sends", "a marker"] },
    { name: "Target", lines: ["contacts the", "address in it"] },
    { name: "Your listener", lines: ["records the", "contact"], tone: "main" },
    { name: "Event", lines: ["names the", "exact request"] },
  ]
)

/** Where intercept holds a message. */
export const intercept = chain(
  "The client talks to the proxy, which records the messages and can hold them. From there they pass the gate and reach the server. Responses come back the same way.",
  [
    { name: "Client", lines: ["browser, phone", "or program"] },
    { name: "Proxy", lines: ["records, and", "can hold"], tone: "main" },
    { name: "Gate", lines: ["checks scope", "and limits"] },
    { name: "Server", lines: ["gets what", "you forward"] },
  ]
)

/** Which machine sends the traffic with a remote engine. */
export const remote = chain(
  "The app on your desktop controls the engine on your server over an encrypted connection. The engine checks scope, limits and Stop, and sends the requests to the target.",
  [
    { name: "Your desktop", lines: ["controls it over an", "encrypted link"] },
    {
      name: "Engine on your server",
      lines: ["enforces scope,", "limits and Stop"],
      tone: "main",
    },
    { name: "Target", lines: ["gets requests from", "the server only"] },
  ]
)
