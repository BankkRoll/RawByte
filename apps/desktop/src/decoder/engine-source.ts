/** Connects the Decoder to the engine. */
import type { Client } from "@rawbyte/protocol"

import { writeBytes } from "@/traffic/copy/write-bytes"
import { joinBytes } from "@/traffic/format/bytes"
import { readBytes } from "@/traffic/message-document"

import type { DecoderSource, RunRequest } from "./source"

/** The limits of `transform.run`. */
const MAX_INPUT = 1_048_576
const MAX_STEPS = 32
/** Most bytes that a run returns of its last step. */
const RETURNED = 262_144
/** The engine looks only at this much, and whether more follows changes what it says. */
const EXAMINED = 65_536
/** The transform that keeps a range of bytes. */
const RANGE = "slice"

const contentOf = (bytes: Uint8Array) => ({
  base64: writeBytes(bytes, "base64"),
})

/**
 * Makes a source from a connection.
 *
 * NOTE: The engine cannot take keys or store chains, and the source says so. The screen then explains
 * it at the control.
 */
export function engineDecoder(client: Pick<Client, "call">): DecoderSource {
  const run = async (
    { input, steps }: RunRequest,
    signal: AbortSignal
  ): ReturnType<DecoderSource["run"]> => {
    const { data } = await client.call("transform.run", {
      input: contentOf(input),
      steps: [...steps],
    })
    signal.throwIfAborted()
    return {
      steps: data.steps.map(({ transform, size, cut, output }) => ({
        transform,
        size,
        isCut: cut,
        bytes: readBytes(output.untrusted_content),
      })),
      failure: data.failure,
    }
  }

  return {
    maxInput: MAX_INPUT,
    // One place is kept for the step that reads a range.
    maxSteps: MAX_STEPS - 1,
    acceptsKeys: false,
    chains: null,
    list: async (signal) => {
      const { data } = await client.call("transform.list", {})
      signal.throwIfAborted()
      return data.transforms
    },
    run,
    read: async (request, offset, length, signal) => {
      const pieces: Uint8Array[] = []
      const end = offset + length
      let at = offset
      while (at < end) {
        const until = Math.min(end, at + RETURNED)
        const wanted = until - at
        const range = {
          transform: RANGE,
          params: { start: at, end: until },
        }
        const { steps, failure } = await run(
          { ...request, steps: [...request.steps, range] },
          signal
        )
        if (failure) throw new Error(failure.reason)
        const bytes = steps.at(-1)?.bytes ?? new Uint8Array()
        pieces.push(bytes)
        at += bytes.length
        if (bytes.length < wanted) break
      }
      return joinBytes(pieces)
    },
    suggest: async (input, signal) => {
      const { data } = await client.call("transform.suggest", {
        input: contentOf(input.subarray(0, EXAMINED + 1)),
      })
      signal.throwIfAborted()
      return data.suggestions
    },
  }
}
