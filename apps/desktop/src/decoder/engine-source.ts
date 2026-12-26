/** Connects the Decoder to the engine. */
import {
  type CallOptions,
  type Client,
  EngineError,
  type ProjectId,
  type Result,
} from "@rawbyte/protocol"

import { d } from "@/messages/decoder"
import { writeBytes } from "@/traffic/copy/write-bytes"
import { joinBytes } from "@/traffic/format/bytes"
import { readBytes } from "@/traffic/message-document"

import type { ChainStore, DecoderSource, RunRequest, RunResult } from "./source"

/** The limits of `transform.run`, which `transform.list` names too. */
const MAX_INPUT = 16_777_216
const MAX_STEPS = 32
/** Most bytes in one message to and from the engine. */
const PIECE = 1_048_576
/** The engine looks only at this much, and whether more follows changes what it says. */
const EXAMINED = 65_536

const contentOf = (bytes: Uint8Array) => ({
  base64: writeBytes(bytes, "base64"),
})

const isGone = (error: unknown) =>
  error instanceof EngineError && error.details.code === "not_found"

/** The run whose outputs the engine still holds. */
type HeldRun = {
  input: Uint8Array
  /** The steps as text, one for each, to tell whether a later request is about the same run. */
  steps: readonly string[]
  id: number | null
}

/**
 * Makes a source from a connection.
 *
 * @param client The engine.
 * @param project The open project. Chains can only be saved in one.
 */
export function engineDecoder(
  client: Pick<Client, "call">,
  project: ProjectId | null = null
): DecoderSource {
  const optionsOf = (signal?: AbortSignal): CallOptions => ({
    ...(project === null ? {} : { project }),
    signal,
  })
  let heldInput: { input: Uint8Array; id: number } | null = null
  let heldRun: HeldRun | null = null

  /** Hands a large input over in pieces. */
  const hold = async (
    input: Uint8Array,
    signal: AbortSignal
  ): Promise<number> => {
    if (heldInput?.input === input) return heldInput.id
    let id: number | null = null
    for (let at = 0; at < input.length; at += PIECE) {
      const piece = contentOf(input.subarray(at, at + PIECE))
      const held: Result<"transform.hold"> = await client.call(
        "transform.hold",
        { held: id, at, piece },
        optionsOf(signal)
      )
      id = held.data.held
    }
    heldInput = { input, id: id ?? 0 }
    return heldInput.id
  }

  const runOnce = async (
    { input, steps, keys }: RunRequest,
    signal: AbortSignal
  ): Promise<RunResult> => {
    const start =
      input.length > PIECE
        ? { held: await hold(input, signal) }
        : contentOf(input)
    const { data } = await client.call(
      "transform.run",
      { input: start, steps: [...steps], keys: [...keys] },
      optionsOf(signal)
    )
    const texts = steps.map((step) => JSON.stringify(step))
    heldRun = { input, steps: texts, id: data.run }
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

  const run: DecoderSource["run"] = async (request, signal) => {
    try {
      return await runOnce(request, signal)
    } catch (error) {
      // The engine holds an input only for a while.
      if (!isGone(error) || heldInput?.input !== request.input) throw error
      heldInput = null
      return runOnce(request, signal)
    }
  }

  /** Finds the run that a request belongs to. */
  const runOf = ({ input, steps }: RunRequest): number | null =>
    heldRun?.input === input &&
    steps.every((step, at) => heldRun?.steps[at] === JSON.stringify(step))
      ? heldRun.id
      : null

  const readRun = async (
    id: number,
    step: number,
    offset: number,
    length: number,
    signal: AbortSignal
  ): Promise<Uint8Array> => {
    const pieces: Uint8Array[] = []
    const end = offset + length
    let at = offset
    while (at < end) {
      const wanted = Math.min(PIECE, end - at)
      const { data } = await client.call(
        "transform.read",
        { run: id, step, offset: at, length: wanted },
        optionsOf(signal)
      )
      const bytes = readBytes(data.output.untrusted_content)
      pieces.push(bytes)
      at += bytes.length
      if (bytes.length < wanted) break
    }
    return joinBytes(pieces)
  }

  return {
    maxInput: MAX_INPUT,
    maxSteps: MAX_STEPS,
    acceptsKeys: true,
    chains: project === null ? null : chainStore(client, project),
    list: async (signal) => {
      const { data } = await client.call(
        "transform.list",
        {},
        optionsOf(signal)
      )
      return data.transforms
    },
    run,
    read: async (request, offset, length, signal) => {
      const step = request.steps.length - 1
      const known = runOf(request)
      if (known !== null) {
        try {
          return await readRun(known, step, offset, length, signal)
        } catch (error) {
          if (!isGone(error)) throw error
        }
      }
      // A signature or cipher can use random values, so a second run would give other bytes than
      // those on the screen.
      if (request.keys.length > 0) throw new Error(d("output.gone"))
      const { failure } = await run(request, signal)
      if (failure) throw new Error(failure.reason)
      const again = runOf(request)
      if (again === null) throw new Error(d("output.tooLarge"))
      return readRun(again, step, offset, length, signal)
    },
    suggest: async (input, signal) => {
      const { data } = await client.call(
        "transform.suggest",
        { input: contentOf(input.subarray(0, EXAMINED + 1)) },
        optionsOf(signal)
      )
      return data.suggestions
    },
  }
}

function chainStore(
  client: Pick<Client, "call">,
  project: ProjectId
): ChainStore {
  return {
    list: async (signal) => {
      const { data } = await client.call("chain.list", {}, { project, signal })
      return data.chains.map(({ saved_at: savedAt, ...chain }) => ({
        ...chain,
        savedAt,
      }))
    },
    versions: async (id, signal) => {
      const { data } = await client.call(
        "chain.versions",
        { id: chainId(id) },
        { project, signal }
      )
      return data.versions.map(({ saved_at: savedAt, ...version }) => ({
        ...version,
        savedAt,
      }))
    },
    get: async (id, version, signal) => {
      const { data } = await client.call(
        "chain.get",
        { id: chainId(id), version },
        { project, signal }
      )
      return data
    },
    save: async ({ id, name, after, steps }) => {
      const { data } = await client.call(
        "chain.save",
        {
          id: id === null ? null : chainId(id),
          name,
          after,
          steps: steps.map(({ transform, params, on }) => ({
            transform,
            params: { ...params },
            on,
          })),
        },
        { project }
      )
      return data
    },
  }
}

/** The engine checks the rest of an identifier itself. */
const chainId = (id: string): `chn_${string}` =>
  `chn_${id.replace(/^chn_/, "")}`
