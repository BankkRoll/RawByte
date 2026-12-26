import * as React from "react"

import { App } from "@/app"
import { EngineStatusContext } from "@/engine/status"
import { PermissionsContext } from "@/permissions/permissions-context"
import { RemovalContext } from "@/removal/removal-context"

import {
  createMemoryDecoder,
  type MemoryDecoder,
} from "./decoder/memory-decoder"
import {
  createMemoryCapture,
  type MemoryCapture,
} from "./capture/memory-capture"
import { CAPTURED_EXCHANGES } from "./capture/samples"
import { AskBar } from "./agent/ask-bar"
import { createMemoryChat, type MemoryChat } from "./agent/memory-chat"
import {
  MODELS,
  QUESTION,
  COVERAGE,
  REVIEWS,
  WAITING_PLAN,
} from "./agent/sample-messages"
import {
  HOSTILE_APPROVAL,
  LONG_APPROVAL,
  REPLAY_APPROVAL,
  SCOPE_APPROVAL,
} from "./approval/samples"
import {
  createMemoryRemoval,
  type MemoryRemoval,
} from "./removal/memory-removal"
import {
  createMemoryPermissions,
  type MemoryPermissions,
} from "./permissions/memory-permissions"
import { createMemoryReplay, type MemoryReplay } from "./replay/memory-replay"
import { LabProjects } from "./projects/lab-projects"
import {
  createMemoryProjects,
  type MemoryProjects,
} from "./projects/memory-projects"
import { createMemorySource, type MemorySource } from "./traffic/memory-source"
import { SHOWCASE_EXCHANGES } from "./traffic/showcase"

declare global {
  /** Lets the browser suite add traffic while it runs. */
  var rawbyteLab: MemorySource | undefined
  /** Lets the browser suite see what Replay stored and sent, and act as another window. */
  var rawbyteReplay: MemoryReplay | undefined
  /** Lets the browser suite act as the engine behind the agent. */
  var rawbyteChat: MemoryChat | undefined
  /** Lets the browser suite act as the proxy and see what was decided. */
  var rawbyteCapture: MemoryCapture | undefined
  /** Lets the browser suite see what the Decoder asks for. */
  var rawbyteDecoder: MemoryDecoder | undefined
  /** Lets the browser suite see what the settings remove. */
  var rawbyteRemoval: MemoryRemoval | undefined
  /** Lets the browser suite see which permissions the settings end. */
  var rawbytePermissions: MemoryPermissions | undefined
  /** Lets the browser suite see and disturb what happens to projects. */
  var rawbyteProjects: MemoryProjects | undefined
  /** Things that the browser suite can let the agent ask. */
  var rawbyteSamples: typeof SAMPLES | undefined
}

const SAMPLES = {
  replay: REPLAY_APPROVAL,
  scope: SCOPE_APPROVAL,
  hostile: HOSTILE_APPROVAL,
  long: LONG_APPROVAL,
  question: QUESTION,
  models: MODELS,
  plan: WAITING_PLAN,
  reviews: REVIEWS,
  coverage: COVERAGE,
}

/** Rows of every project but the first. */
const OTHER_ROWS = 3

/** Reads a number such as `rows=1000` from the address. */
function numberIn(name: string, fallback: number): number {
  const found = new RegExp(`\\b${name}=(\\d+)`).exec(window.location.hash)
  return found ? Number(found[1]) : fallback
}

/**
 * The whole app with made-up traffic, at `#lab`. `#lab?rows=500&total=0` sets the number of rows and
 * makes the source unable to count them. `keys=0` gives a Decoder that takes no keys, as the engine
 * does. `versions=10000` sets the number of versions of the first request in Replay, and
 * `conversations=0` cannot send conversations, as the engine does. `chat=hostile` opens another conversation, `chat=none` has no model, and `messages=9`
 * sets the length of the long one. `ask=1` adds a button for each sample question.
 * `show=1` has only normal traffic and a connected engine, as in the pictures of the app.
 * `proxy=1` starts with a running proxy, and with a WebSocket and a changed request in Traffic.
 * `open=0` starts without an open project, and `projects=0` without any.
 */
export default function LabApp() {
  const isShowcase = numberIn("show", 0) === 1
  const isCapturing = numberIn("proxy", 0) === 1
  const [capture] = React.useState(() =>
    createMemoryCapture({ isRunning: isCapturing || isShowcase })
  )
  React.useEffect(() => {
    globalThis.rawbyteCapture = capture
    return () => {
      globalThis.rawbyteCapture = undefined
    }
  }, [capture])
  const [otherCapture] = React.useState(() => createMemoryCapture({}))
  const [source] = React.useState(() =>
    createMemorySource({
      count: numberIn("rows", 1_000_000),
      ...(isShowcase && { exchanges: SHOWCASE_EXCHANGES }),
      ...(isCapturing && { exchanges: CAPTURED_EXCHANGES }),
      hasTotal: numberIn("total", 1) === 1,
    })
  )
  const [{ replay, traffic }] = React.useState(() =>
    createMemoryReplay({
      traffic: source,
      versions: numberIn("versions", 0),
      ...(numberIn("conversations", 1) === 0 && { conversations: [] }),
    })
  )
  React.useEffect(() => {
    globalThis.rawbyteReplay = replay
    return () => {
      globalThis.rawbyteReplay = undefined
    }
  }, [replay])
  const [chat] = React.useState(() => {
    const first = /\bchat=(\w+)/.exec(window.location.hash)?.[1] ?? "run"
    return first === "none"
      ? null
      : createMemoryChat({
          first,
          length: numberIn("messages", 5_000),
          isShowcase,
        })
  })
  const [decoder] = React.useState(() =>
    createMemoryDecoder({ hasKeys: numberIn("keys", 1) === 1 })
  )
  React.useEffect(() => {
    globalThis.rawbyteDecoder = decoder
    return () => {
      globalThis.rawbyteDecoder = undefined
    }
  }, [decoder])
  const [projects] = React.useState(() =>
    createMemoryProjects({
      isEmpty: numberIn("projects", 1) === 0,
      isOpen: numberIn("open", 1) === 1,
    })
  )
  React.useEffect(() => {
    globalThis.rawbyteProjects = projects
    return () => {
      globalThis.rawbyteProjects = undefined
    }
  }, [projects])
  const [other] = React.useState(() =>
    createMemoryReplay({ traffic: createMemorySource({ count: OTHER_ROWS }) })
  )
  const [permissions] = React.useState(createMemoryPermissions)
  React.useEffect(() => {
    globalThis.rawbytePermissions = permissions
    return () => {
      globalThis.rawbytePermissions = undefined
    }
  }, [permissions])
  const [removal] = React.useState(createMemoryRemoval)
  React.useEffect(() => {
    globalThis.rawbyteRemoval = removal
    return () => {
      globalThis.rawbyteRemoval = undefined
    }
  }, [removal])
  React.useEffect(() => {
    globalThis.rawbyteChat = chat ?? undefined
    globalThis.rawbyteSamples = SAMPLES
    return () => {
      globalThis.rawbyteSamples = undefined
      globalThis.rawbyteChat = undefined
    }
  }, [chat])
  React.useEffect(() => {
    globalThis.rawbyteLab = source
    return () => {
      globalThis.rawbyteLab = undefined
    }
  }, [source])
  const app = (
    <LabProjects
      projects={projects}
      first={{ traffic, replay, capture }}
      other={{ ...other, capture: otherCapture }}
      none={{ traffic: null, replay: null, capture: null }}
    >
      {(sources) => <App {...sources} chat={chat} decoder={decoder} />}
    </LabProjects>
  )
  return (
    <EngineStatusContext value={isShowcase ? "connected" : null}>
      <PermissionsContext value={permissions}>
        <RemovalContext value={removal}>
          {chat && numberIn("ask", 0) === 1 ? (
            <div className="flex h-dvh flex-col">
              <AskBar chat={chat} />
              <div className="min-h-0 flex-1 [&_.h-dvh]:h-full!">{app}</div>
            </div>
          ) : (
            app
          )}
        </RemovalContext>
      </PermissionsContext>
    </EngineStatusContext>
  )
}
