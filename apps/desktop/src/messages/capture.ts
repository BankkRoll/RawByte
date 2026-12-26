import { frameText } from "./capture-frame.ts"
import { fill } from "./fill.ts"

/** English text about the proxy and intercept. */
const captureText = {
  ...frameText,

  "stopped.label": "All traffic is stopped",
  "stopped.title": "All traffic to targets is stopped.",
  "stopped.text":
    "Nothing is sent from any tool until you resume. The proxy starts again only when you start it.",
  "stopped.closed": "Connections that were closed: {count}.",
  "stopped.resume": "Resume",
  "stopped.denied": "You did not allow it. Traffic stays stopped.",
  "stopped.question": "Allow target traffic again",

  "closing.label": "Items still wait",
  "closing.title": "{count} waiting items are no longer held.",
  "closing.title.one": "One waiting item is no longer held.",
  "closing.text": "What should happen to them?",
  "closing.edited": "Your changes to them are not sent.",
  "closing.forward": "Forward them",
  "closing.drop": "Drop them",
  "closing.keep": "Keep holding",

  "hold.label": "What waits for a decision",
  "hold.requests": "Requests",
  "hold.responses": "Responses",
  "hold.messages": "WebSocket messages",
  "hold.outside": "Outside the scope",
  "hold.outsideText":
    "Also hold requests outside the scope. Only their method and host are read.",
  "hold.skipped": "Hosts that never wait: {count}",
  "hold.clearSkipped": "Hold them again",

  loading: "the proxy",
  readFailed: "The proxy cannot be read",
  "queue.label": "Waiting items, oldest first",
  "queue.off": "The proxy is off",
  "queue.offText":
    "Start it, then set its address as the proxy of your browser. Requests can wait here before they are sent.",
  "queue.free": "Nothing is held",
  "queue.freeText":
    "Traffic goes on without waiting. Turn intercept on to decide about each request.",
  "queue.empty": "Nothing waits",
  "queue.emptyText":
    "What you hold appears here as soon as it arrives. Everything else goes on.",
  "queue.more": "{count} more wait and appear when these are decided.",
  "queue.leaves": "The browser gives up in about {time}",
  "queue.left": "The browser may have given up",
  "queue.changed": "Changed",

  "kind.request": "Request",
  "kind.response": "Response",
  "kind.message_to_server": "Message to server",
  "kind.message_to_browser": "Message to browser",
  "kind.outside": "Outside the scope",

  "item.changed": "Changed",
  "item.unchanged": "Not changed",
  "item.answering": "Your answer",
  "item.original": "Show original",
  "item.current": "Show changes",
  "item.reset": "Undo all changes",
  "item.skipHost": "Never hold this host",
  "item.outside":
    "This request is outside the scope, so its content is not read. You can forward or drop it.",
  "item.partly":
    "This is only the start, or it cannot be edited exactly. You can forward or drop it.",
  "item.large": "Content above {size} cannot be edited here.",
  "item.http2":
    "HTTP/2 sends fields, not this text. Each line becomes one field, and the body follows the empty line.",
  "item.length":
    "Content-Length says {declared}, but the body has {actual} bytes.",
  "item.fixLength": "Correct it",
  "item.answerText":
    "The browser gets this in place of the server. Nothing is sent to the server.",
  "item.sendAnswer": "Send answer",
  "item.discardAnswer": "Discard answer",
  "item.lostTitle": "This item no longer waits",
  "item.lost":
    "The browser gave up, or somebody else decided. Select another item, so that a key press does not decide about one that you have not seen.",
  "item.failed": "The content cannot be read",
  "item.name": "the waiting item",
  "item.text": "Content as text",
  "item.hex": "Content as hex",

  "settings.title": "Proxy",
  "settings.text":
    "Set this address as the proxy for HTTP and HTTPS in your browser. The proxy accepts connections from this computer only.",
  "settings.on": "Runs on",
  "settings.off": "The proxy does not run.",
  "settings.port": "Port",
  "settings.portText": "Leave it empty to use the last port, or a free one.",
  "settings.portWrong": "Enter a number from 1 to 65535.",
  "settings.copyAddress": "Copy address",
  "settings.unreadable":
    "The saved settings cannot be read. Saving replaces them.",

  "troubles.title": "Failed connections",
  "troubles.none": "No connection failed since the start.",
  "troubles.label": "Failed connections, newest first",

  "pass.title": "Hosts that are not captured",
  "pass.text":
    "Their connections stay encrypted from end to end, also when they are in scope. Write one host in each line, such as pay.example.com or *.example.com.",
  "pass.label": "Hosts, one in each line",
  "pass.save": "Save hosts",
  "pass.saved": "Saved. It applies to new connections.",
  "outside.title": "Count browsing outside the scope",
  "outside.text":
    "Records host, size and time of what you visit outside the scope. The content is never read.",

  "authority.title": "Certificate",
  "authority.text":
    "Your browser has to trust this certificate before HTTPS can be read. Rawbyte never installs it by itself, and the private key stays in the keychain of this computer.",
  "authority.none": "It is created when the proxy starts for the first time.",
  "authority.name": "Name",
  "authority.fingerprint": "SHA-256",
  "authority.until": "Valid until",
  "authority.copyFingerprint": "Copy fingerprint",
  "authority.copy": "Copy certificate",
  "authority.copyText":
    "Save the copied text in a file that ends with .crt, then import that file in the browser that you test with.",
  "authority.replace": "Replace certificate",
  "authority.replacing": "Creating a new certificate",
  "authority.replaced":
    "There is a new certificate. Remove the old one from your browser and import this one.",
  "authority.denied": "You did not allow it. The certificate stays.",
  "authority.question": "Replace the certificate authority",
  "authority.failed": "The certificate cannot be read",
  tryAgain: "Try again",

  "empty.title": "No traffic yet",
  "empty.off":
    "Start the proxy and set its address as the proxy of your browser.",
  "empty.on":
    "The proxy listens on {address}. Set it as the proxy of your browser, then open a page that is in scope.",

  "messages.tab": "WebSocket",
  "messages.label": "Messages of the WebSocket",
  "messages.loading": "the messages",
  "messages.failed": "The messages cannot be read",
  "messages.none": "No message was recorded.",
  "messages.more": "Show more",
  "messages.closed": "The connection is closed.",
  "messages.open": "The connection was not closed when it was last seen.",
  "messages.sent": "To server",
  "messages.received": "To browser",
  "messages.cut": "First {size} shown",
  "messages.partly": "Not stored completely",
  "messages.binary": "Base64",

  "version.label": "Which version to show",
  "version.request": "As written",
  "version.sent": "As sent",
  "version.response": "As received",
  "version.delivered": "As delivered",
  "version.notForAgent":
    "The agent reads the message as it was before the change. Select bytes in that version.",

  "details.outcome": "Ended",
  "details.failure": "Reason",
  "details.interim": "Earlier status",
  "details.trailers": "Fields after the body",
  "details.outside": "Not read because",
  "outcome.complete": "Complete",
  "outcome.interrupted": "Interrupted",
  "outcome.dropped": "Dropped by you",
  "outcome.failed": "Failed",
} as const

type Key = keyof typeof captureText

/** Names one text about the proxy. */
export type CaptureTextKey = Exclude<Key, `${string}.one`>

const isKey = (key: string): key is Key => Object.hasOwn(captureText, key)

/** Whether there is a text with this name. Use it for names that come from the engine. */
export const isCaptureText = (key: string): key is CaptureTextKey => isKey(key)

/**
 * Returns text about the proxy. For a `count` of one it takes the `.one` form, if there is one.
 *
 * @example c("closing.title", { count: 3 })
 */
export function c(
  key: CaptureTextKey,
  values: Readonly<Record<string, string | number>> = {}
): string {
  const single = `${key}.one`
  const isSingle = String(values.count) === "1" && isKey(single)
  return fill(captureText[isSingle ? single : key], values)
}
