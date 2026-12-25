import * as React from "react"

import { App } from "@/app"

import { createMemoryChat, type MemoryChat } from "./agent/memory-chat"
import {
  MODELS,
  QUESTION,
  REPLAY_CONFIRMATION,
  SCOPE_CONFIRMATION,
} from "./agent/sample-messages"
import { createMemorySource, type MemorySource } from "./traffic/memory-source"

declare global {
  /** Lets the browser suite add traffic while it runs. */
  var rawbyteLab: MemorySource | undefined
  /** Lets the browser suite act as the engine behind the agent. */
  var rawbyteChat: MemoryChat | undefined
  /** Things that the browser suite can let the agent ask. */
  var rawbyteSamples: typeof SAMPLES | undefined
}

const SAMPLES = {
  replay: REPLAY_CONFIRMATION,
  scope: SCOPE_CONFIRMATION,
  question: QUESTION,
  models: MODELS,
}

/** Reads a number such as `rows=1000` from the address. */
function numberIn(name: string, fallback: number): number {
  const found = new RegExp(`\\b${name}=(\\d+)`).exec(window.location.hash)
  return found ? Number(found[1]) : fallback
}

/**
 * The whole app with made-up traffic, at `#lab`. `#lab?rows=500&total=0` sets the number of rows and
 * makes the source unable to count them. `chat=hostile` opens another conversation, and `messages=9`
 * sets the length of the long one.
 */
export default function LabApp() {
  const [source] = React.useState(() =>
    createMemorySource({
      count: numberIn("rows", 1_000_000),
      hasTotal: numberIn("total", 1) === 1,
    })
  )
  const [chat] = React.useState(() =>
    createMemoryChat({
      first: /\bchat=(\w+)/.exec(window.location.hash)?.[1] ?? "run",
      length: numberIn("messages", 5_000),
    })
  )
  React.useEffect(() => {
    globalThis.rawbyteChat = chat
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
  return <App traffic={source} chat={chat} />
}
