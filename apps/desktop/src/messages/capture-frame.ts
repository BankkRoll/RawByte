import { fill } from "./fill.ts"

/** English text about the proxy that the window needs from the start. The rest is in `capture.ts`. */
export const frameText = {
  "top.on": "Proxy {port}",
  "top.stopped": "All stopped",
  "top.onLabel": "Proxy {port}, on {address}",
  "rail.waiting": "{name}, {count} waiting",

  "off.noProject": "Open a project first.",
  "off.reading": "The state of the proxy is still being read.",
  "off.running": "The proxy already runs.",
  "off.notRunning": "The proxy does not run.",
  "off.starting": "The proxy is starting.",
  "off.stopping": "The proxy is stopping.",
  "off.stopped": "All traffic is stopped. Press Resume first.",
  "off.nothingWaits": "Nothing waits for a decision.",
  "off.chooseItem": "Select a waiting item first.",
  "off.requestOnly": "Only a request has a response.",
  "off.answerOpen": "Send or discard the answer below the message.",
  "off.answering": "The answer is already open.",
  "off.loading": "The content is still being read.",

  "failed.load": "The proxy controls cannot be loaded",
  "failed.start": "The proxy did not start",
  "failed.stop": "The proxy did not stop",
  "failed.stopAll": "Rawbyte could not stop the traffic",
  "failed.resume": "Traffic is still stopped",
  "failed.hold": "The switches were not changed",
  "failed.decide": "The decision did not arrive",
  "failed.set": "The settings were not saved",
  "failed.authority": "The certificate was not replaced",
  "gone.title": "Too late",
  "gone.text": "The item no longer waited, so nothing was decided.",
  "started.title": "The proxy runs",
} as const

/** Names one of these texts. */
export type FrameTextKey = keyof typeof frameText

/**
 * Returns text about the proxy for the frame of the window.
 *
 * @example f("top.on", { port: 8080 })
 */
export function f(
  key: FrameTextKey,
  values: Readonly<Record<string, string | number>> = {}
): string {
  return fill(frameText[key], values)
}
