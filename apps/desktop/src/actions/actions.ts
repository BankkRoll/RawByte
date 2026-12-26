/**
 * Every action of the interface, once.
 *
 * The command palette, shortcuts, toolbars and menus all read this list, so an action has one name,
 * one shortcut and one reason when it is unavailable.
 */
import type { MessageKey } from "@/messages"

import type { Chord, Platform } from "./chords.ts"

/** The headings that group actions in the palette and in the shortcut settings. */
export const ACTION_GROUPS = [
  "go",
  "view",
  "tabs",
  "project",
  "scope",
  "proxy",
  "traffic",
  "intercept",
  "message",
  "replay",
  "map",
  "identities",
  "fuzz",
  "scanner",
  "flows",
  "rules",
  "findings",
  "coverage",
  "packs",
  "callbacks",
  "browser",
  "decoder",
  "agent",
] as const

/** Names one group of actions. */
export type ActionGroup = (typeof ACTION_GROUPS)[number]

type ActionDefinition = {
  id: `${string}.${string}`
  group: ActionGroup
  /** The built-in shortcut, or one per system where a system keeps the usual one for itself. */
  keys?: Chord | Readonly<Record<Platform, Chord>>
  /** Limits a shortcut that would otherwise get in the way. The default is `anywhere`. */
  when?: "anywhere" | "not-typing" | "intercept-queue"
  /** Local actions change only the window. All others are carried out by the engine. */
  needs?: "engine"
}

const engine = { needs: "engine" } as const

const DEFINITIONS = [
  { id: "go.traffic", group: "go", keys: "Mod+1" },
  { id: "go.replay", group: "go", keys: "Mod+2" },
  { id: "go.map", group: "go", keys: "Mod+3" },
  { id: "go.identities", group: "go", keys: "Mod+4" },
  { id: "go.fuzz", group: "go", keys: "Mod+5" },
  { id: "go.scanner", group: "go", keys: "Mod+6" },
  { id: "go.flows", group: "go", keys: "Mod+7" },
  { id: "go.rules", group: "go", keys: "Mod+8" },
  { id: "go.findings", group: "go", keys: "Mod+9" },
  { id: "go.coverage", group: "go" },
  { id: "go.packs", group: "go" },
  { id: "go.callbacks", group: "go" },
  { id: "go.browser", group: "go" },
  { id: "go.decoder", group: "go" },
  { id: "go.project", group: "go" },
  { id: "go.scope", group: "go" },
  { id: "go.settings", group: "go", keys: "Mod+," },
  { id: "go.agent", group: "go" },

  { id: "view.palette", group: "view", keys: "Mod+K" },
  { id: "view.rail", group: "view", keys: "Mod+B" },
  { id: "view.railHidden", group: "view" },
  { id: "view.agent", group: "view", keys: "Mod+J" },
  { id: "view.themeDark", group: "view" },
  { id: "view.themeLight", group: "view" },
  { id: "view.themeSystem", group: "view" },
  { id: "view.density", group: "view" },

  { id: "tabs.new", group: "tabs", keys: "Mod+T" },
  { id: "tabs.close", group: "tabs", keys: "Mod+W" },
  { id: "tabs.next", group: "tabs", keys: "Mod+PageDown" },
  { id: "tabs.previous", group: "tabs", keys: "Mod+PageUp" },
  { id: "tabs.splitRight", group: "tabs" },
  { id: "tabs.splitDown", group: "tabs" },
  { id: "tabs.nextPane", group: "tabs", keys: "F6" },
  { id: "tabs.moveToNextPane", group: "tabs" },

  { id: "project.new", group: "project", ...engine },
  { id: "project.open", group: "project", ...engine },
  { id: "project.import", group: "project", ...engine },
  { id: "project.close", group: "project", ...engine },
  { id: "project.search", group: "project", keys: "Mod+Shift+F", ...engine },
  { id: "project.backUp", group: "project", ...engine },
  {
    id: "project.undo",
    group: "project",
    keys: "Mod+Z",
    when: "not-typing",
    ...engine,
  },
  {
    id: "project.redo",
    group: "project",
    keys: "Mod+Shift+Z",
    when: "not-typing",
    ...engine,
  },

  { id: "scope.add", group: "scope", ...engine },
  { id: "scope.exclude", group: "scope", ...engine },
  { id: "scope.import", group: "scope", ...engine },
  { id: "scope.testUrl", group: "scope", ...engine },
  {
    id: "scope.stopAll",
    group: "scope",
    // Windows opens Task Manager with Ctrl+Shift+Esc and never passes the keys to an app.
    keys: {
      windows: "Mod+Shift+Backspace",
      macos: "Mod+Shift+Escape",
      linux: "Mod+Shift+Escape",
    },
    ...engine,
  },

  { id: "proxy.start", group: "proxy", ...engine },
  { id: "proxy.stop", group: "proxy", ...engine },
  { id: "proxy.addListener", group: "proxy", ...engine },
  { id: "proxy.installCertificate", group: "proxy", ...engine },

  {
    id: "traffic.query",
    group: "traffic",
    keys: "/",
    when: "not-typing",
    ...engine,
  },
  { id: "traffic.pause", group: "traffic", ...engine },
  { id: "traffic.saveView", group: "traffic", ...engine },
  { id: "traffic.group", group: "traffic", ...engine },
  { id: "traffic.columns", group: "traffic", ...engine },
  { id: "traffic.export", group: "traffic", ...engine },
  {
    id: "traffic.compare",
    group: "traffic",
    keys: "Mod+Shift+C",
    ...engine,
  },
  { id: "traffic.latest", group: "traffic", ...engine },
  { id: "traffic.tag", group: "traffic", ...engine },
  { id: "traffic.color", group: "traffic", ...engine },
  { id: "traffic.comment", group: "traffic", ...engine },
  { id: "traffic.copyUrl", group: "traffic", ...engine },
  { id: "traffic.copyCurlBash", group: "traffic", ...engine },
  { id: "traffic.copyCurlCmd", group: "traffic", ...engine },
  { id: "traffic.copyCurlPowerShell", group: "traffic", ...engine },
  { id: "traffic.toReplay", group: "traffic", keys: "Mod+R", ...engine },
  { id: "traffic.toFuzz", group: "traffic", keys: "Mod+I", ...engine },
  { id: "traffic.askAgent", group: "traffic", ...engine },

  {
    id: "intercept.toggle",
    group: "intercept",
    keys: "Mod+Shift+I",
    ...engine,
  },
  {
    id: "intercept.forward",
    group: "intercept",
    keys: "F",
    when: "intercept-queue",
    ...engine,
  },
  {
    id: "intercept.drop",
    group: "intercept",
    keys: "D",
    when: "intercept-queue",
    ...engine,
  },
  { id: "intercept.editResponse", group: "intercept", ...engine },
  { id: "intercept.answer", group: "intercept", ...engine },
  { id: "intercept.forwardAll", group: "intercept", ...engine },

  { id: "message.find", group: "message", keys: "Mod+F", ...engine },
  { id: "message.findNext", group: "message", keys: "F3", ...engine },
  { id: "message.findPrevious", group: "message", keys: "Shift+F3", ...engine },
  { id: "message.wrap", group: "message", ...engine },
  { id: "message.showHidden", group: "message", ...engine },
  { id: "message.stack", group: "message", ...engine },
  { id: "message.toDecoder", group: "message", ...engine },
  { id: "message.askRequest", group: "message", ...engine },
  { id: "message.askResponse", group: "message", ...engine },
  { id: "message.askSelection", group: "message", ...engine },
  { id: "message.saveEvidence", group: "message", keys: "Mod+E", ...engine },

  { id: "replay.send", group: "replay", keys: "Mod+Enter", ...engine },
  { id: "replay.cancel", group: "replay", ...engine },
  { id: "replay.new", group: "replay", ...engine },
  { id: "replay.duplicate", group: "replay", ...engine },
  { id: "replay.restore", group: "replay", ...engine },
  { id: "replay.compare", group: "replay", ...engine },
  { id: "replay.groupSend", group: "replay", ...engine },

  { id: "map.group", group: "map", ...engine },
  { id: "map.fit", group: "map", ...engine },
  { id: "map.compare", group: "map", ...engine },
  { id: "map.export", group: "map", ...engine },

  { id: "identities.add", group: "identities", ...engine },
  { id: "identities.testLogin", group: "identities", ...engine },
  { id: "identities.refresh", group: "identities", ...engine },
  { id: "identities.runMatrix", group: "identities", ...engine },
  { id: "identities.recheck", group: "identities", ...engine },
  { id: "identities.exportMatrix", group: "identities", ...engine },

  { id: "fuzz.start", group: "fuzz", ...engine },
  { id: "fuzz.calibrate", group: "fuzz", ...engine },
  { id: "fuzz.pause", group: "fuzz", ...engine },
  { id: "fuzz.stop", group: "fuzz", ...engine },

  { id: "scanner.new", group: "scanner", ...engine },
  { id: "scanner.pause", group: "scanner", ...engine },
  { id: "scanner.stop", group: "scanner", ...engine },
  { id: "scanner.schedule", group: "scanner", ...engine },

  { id: "flows.run", group: "flows", ...engine },
  { id: "flows.record", group: "flows", ...engine },
  { id: "flows.addStep", group: "flows", ...engine },
  { id: "flows.export", group: "flows", ...engine },

  { id: "rules.new", group: "rules", ...engine },
  { id: "rules.import", group: "rules", ...engine },
  { id: "rules.export", group: "rules", ...engine },

  { id: "findings.create", group: "findings", ...engine },
  { id: "findings.requestReview", group: "findings", ...engine },
  { id: "findings.confirm", group: "findings", ...engine },
  { id: "findings.export", group: "findings", ...engine },

  { id: "coverage.start", group: "coverage", ...engine },
  { id: "coverage.exportGaps", group: "coverage", ...engine },

  { id: "packs.install", group: "packs", ...engine },
  { id: "packs.update", group: "packs", ...engine },

  { id: "callbacks.createMarker", group: "callbacks", ...engine },
  { id: "callbacks.testListener", group: "callbacks", ...engine },

  { id: "browser.open", group: "browser", ...engine },
  { id: "browser.record", group: "browser", ...engine },
  { id: "browser.screenshot", group: "browser", ...engine },

  { id: "decoder.addStep", group: "decoder", ...engine },
  { id: "decoder.detect", group: "decoder", ...engine },
  { id: "decoder.swap", group: "decoder", ...engine },
  { id: "decoder.compare", group: "decoder", ...engine },
  { id: "decoder.openChain", group: "decoder", ...engine },
  { id: "decoder.save", group: "decoder", ...engine },

  { id: "agent.ask", group: "agent", ...engine },
  { id: "agent.review", group: "agent", keys: "Mod+Shift+A", ...engine },
] as const satisfies readonly ActionDefinition[]

type Definition = (typeof DEFINITIONS)[number]

/** Names one action. */
export type ActionId = Definition["id"]

/** Actions that the window carries out by itself. Each one needs a handler. */
export type LocalActionId = Exclude<Definition, { needs: "engine" }>["id"]

/** One entry of the action list. */
export type Action = ActionDefinition & { id: ActionId }

/** Every action, in the order that the palette shows. */
export const ACTIONS: readonly Action[] = DEFINITIONS

const BY_ID: ReadonlyMap<string, Action> = new Map(
  ACTIONS.map((action) => [action.id, action])
)

/** The action that stops all target traffic. Its shortcut can change but never be removed. */
export const STOP_ACTION = "scope.stopAll" satisfies ActionId

/** Whether text names an action. Use it for ids that come from outside the list. */
export function isActionId(value: string): value is ActionId {
  return BY_ID.has(value)
}

/** Whether the window carries an action out by itself. */
export function isLocal(id: ActionId): id is LocalActionId {
  return BY_ID.get(id)?.needs === undefined
}

/** Returns the message that names an action. */
export function actionTitle(id: ActionId): MessageKey {
  return `action.${id}`
}

/** Returns the built-in shortcut of an action on one system. */
export function defaultChord(action: Action, platform: Platform): Chord | null {
  if (action.keys === undefined) return null
  return typeof action.keys === "string" ? action.keys : action.keys[platform]
}
