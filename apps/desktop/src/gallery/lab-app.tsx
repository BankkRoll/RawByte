import * as React from "react"

import { App } from "@/app"
import { PermissionsContext } from "@/permissions/permissions-context"
import { RemovalContext } from "@/removal/removal-context"

import {
  createMemoryDecoder,
  type MemoryDecoder,
} from "./decoder/memory-decoder"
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
import { createMemorySource, type MemorySource } from "./traffic/memory-source"

declare global {
  /** Lets the browser suite add traffic while it runs. */
  var rawbyteLab: MemorySource | undefined
  /** Lets the browser suite act as the engine behind the agent. */
  var rawbyteChat: MemoryChat | undefined
  /** Lets the browser suite see what the Decoder asks for. */
  var rawbyteDecoder: MemoryDecoder | undefined
  /** Lets the browser suite see what the settings remove. */
  var rawbyteRemoval: MemoryRemoval | undefined
  /** Lets the browser suite see which permissions the settings end. */
  var rawbytePermissions: MemoryPermissions | undefined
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

/** Reads a number such as `rows=1000` from the address. */
function numberIn(name: string, fallback: number): number {
  const found = new RegExp(`\\b${name}=(\\d+)`).exec(window.location.hash)
  return found ? Number(found[1]) : fallback
}

/**
 * The whole app with made-up traffic, at `#lab`. `#lab?rows=500&total=0` sets the number of rows and
 * makes the source unable to count them. `keys=0` gives a Decoder that takes no keys, as the engine
 * does. `chat=hostile` opens another conversation, `chat=none` has no model, and `messages=9`
 * sets the length of the long one. `ask=1` adds a button for each sample question.
 */
export default function LabApp() {
  const [source] = React.useState(() =>
    createMemorySource({
      count: numberIn("rows", 1_000_000),
      hasTotal: numberIn("total", 1) === 1,
    })
  )
  const [chat] = React.useState(() => {
    const first = /\bchat=(\w+)/.exec(window.location.hash)?.[1] ?? "run"
    return first === "none"
      ? null
      : createMemoryChat({ first, length: numberIn("messages", 5_000) })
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
  const app = <App traffic={source} chat={chat} decoder={decoder} />
  return (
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
  )
}
