/**
 * A Decoder without an engine, for the browser suite and the unit tests.
 *
 * It has a few transforms of each kind. They behave like the ones of the engine, but only as far as
 * the screen needs it.
 */
import type {
  Argument,
  ChainContent,
  DecoderSource,
  Param,
  RunRequest,
  StepResult,
  Suggestion,
  Transform,
} from "@/decoder/source"
import { bytesOf, exactTextOf, textOf } from "@/traffic/format/bytes"
import { writeBytes } from "@/traffic/copy/write-bytes"
import { readHex } from "@/decoder/hex"

const RETURNED_LAST = 262_144
const RETURNED_BEFORE = 8_192

type Values = Readonly<Record<string, Argument>>
type Work = (
  input: Uint8Array,
  params: Values,
  key: string
) => Uint8Array | Promise<Uint8Array>
type Tool = Transform & { work: Work }

const param = (
  name: string,
  kind: Param["kind"],
  summary: string,
  rest: Partial<Param> = {}
): Param => ({
  name,
  kind,
  summary,
  min: null,
  max: null,
  options: [],
  required: false,
  default: null,
  ...rest,
})

const tool = (
  name: string,
  group: string,
  summary: string,
  work: Work,
  rest: Partial<Transform> = {}
): Tool => ({
  name,
  group,
  summary,
  work,
  accepts: "any_bytes",
  aliases: [],
  params: [],
  inverse: null,
  legacy: null,
  is_guess: false,
  lossy: rest.inverse === undefined,
  ...rest,
})

const fail = (reason: string): never => {
  throw new Error(reason)
}

const strictText = (input: Uint8Array) =>
  exactTextOf(input) ?? fail("the input is not valid UTF-8 text")

function decodeBase64(input: Uint8Array): Uint8Array {
  try {
    return Uint8Array.from(atob(textOf(input)), (letter) =>
      letter.charCodeAt(0)
    )
  } catch {
    return fail("a character does not belong to the Base64 alphabet")
  }
}

const digest = (name: string): Work => {
  return async (input) => {
    const hash = await crypto.subtle.digest(name, new Uint8Array(input))
    return bytesOf(writeBytes(new Uint8Array(hash), "hex").replaceAll(" ", ""))
  }
}

const KEY = param("key", "key", "Name of the secret that holds the key", {
  required: true,
})

const TOOLS: readonly Tool[] = [
  tool(
    "base64_decode",
    "encoding",
    "Decode Base64",
    (input) => decodeBase64(input),
    { aliases: ["unbase64"], accepts: "format", inverse: "base64_encode" }
  ),
  tool(
    "base64_encode",
    "encoding",
    "Encode as Base64",
    (input) => bytesOf(writeBytes(input, "base64")),
    { aliases: ["base64"], inverse: "base64_decode" }
  ),
  tool(
    "hex_decode",
    "encoding",
    "Decode pairs of hexadecimal digits",
    (input) => {
      const read = readHex(textOf(input))
      return "bytes" in read
        ? read.bytes
        : fail("a character is no hexadecimal digit")
    },
    { accepts: "format", inverse: "hex_encode" }
  ),
  tool(
    "hex_encode",
    "encoding",
    "Encode as hexadecimal digits",
    (input) => bytesOf(writeBytes(input, "hex").replaceAll(" ", "")),
    { aliases: ["hex"], inverse: "hex_decode" }
  ),
  tool(
    "url_decode",
    "encoding",
    "Undo percent encoding",
    (input) => {
      try {
        return bytesOf(decodeURIComponent(strictText(input)))
      } catch {
        return fail("a percent sign is not followed by two hexadecimal digits")
      }
    },
    { inverse: "url_encode" }
  ),
  tool(
    "url_encode",
    "encoding",
    "Encode for a URL",
    (input) => bytesOf(encodeURIComponent(strictText(input))),
    { aliases: ["url"], accepts: "text", inverse: "url_decode" }
  ),
  tool(
    "json_format",
    "structured_data",
    "Indent JSON",
    (input) => {
      try {
        const value: unknown = JSON.parse(strictText(input))
        return bytesOf(JSON.stringify(value, null, 2))
      } catch {
        return fail("the input is not valid JSON")
      }
    },
    { accepts: "format" }
  ),
  tool("sha1", "hash_and_signature", "SHA-1 hash", digest("SHA-1"), {
    legacy: "It is broken. Use it only to analyze existing systems.",
  }),
  tool("sha256", "hash_and_signature", "SHA-256 hash", digest("SHA-256")),
  tool(
    "hmac_sha256",
    "hash_and_signature",
    "HMAC with SHA-256",
    async (input, _, key) => {
      const imported = await crypto.subtle.importKey(
        "raw",
        new Uint8Array(bytesOf(key)),
        { name: "HMAC", hash: "SHA-256" },
        false,
        ["sign"]
      )
      const code = await crypto.subtle.sign(
        "HMAC",
        imported,
        new Uint8Array(input)
      )
      return new Uint8Array(code)
    },
    {
      params: [
        KEY,
        param("key_format", "choice", "How the key is stored", {
          options: ["raw", "hex", "base64"],
          default: "raw",
        }),
      ],
    }
  ),
  tool(
    "leak_key",
    "encryption",
    "Fail with the key in the reason",
    (_, __, key) => fail(`the key ${key} is wrong`),
    { params: [KEY], accepts: "format" }
  ),
  tool(
    "replace",
    "text",
    "Replace every match of some text",
    (input, { find, with: added }) =>
      bytesOf(textOf(input).replaceAll(String(find), String(added))),
    {
      params: [
        param("find", "text", "Text to find", { required: true }),
        param("with", "text", "Text to put in its place", { required: true }),
      ],
    }
  ),
  tool(
    "repeat",
    "text",
    "Repeat the input",
    (input, { count }) => {
      const times = Number(count)
      const output = new Uint8Array(input.length * times)
      for (let index = 0; index < times; index += 1) {
        output.set(input, index * input.length)
      }
      return output
    },
    {
      params: [
        param("count", "integer", "How many times", {
          required: true,
          min: 0,
          max: 1_000_000,
        }),
      ],
    }
  ),
  tool(
    "reverse",
    "text",
    "Reverse the order of the bytes",
    (input) => input.toReversed(),
    { inverse: "reverse" }
  ),
  tool(
    "trim",
    "text",
    "Remove spaces at both ends",
    (input, { start = true }) => {
      const text = textOf(input)
      return bytesOf(start === true ? text.trim() : text.trimEnd())
    },
    {
      params: [
        param("start", "switch", "Whether the start is trimmed too", {
          default: true,
        }),
      ],
    }
  ),
  tool(
    "unix_to_iso",
    "time_and_identity",
    "Read a Unix time",
    (input) => {
      const number = Number(textOf(input))
      if (!Number.isSafeInteger(number)) fail("the input is no whole number")
      const isShort = Math.abs(number) < 100_000_000_000
      return bytesOf(new Date(isShort ? number * 1_000 : number).toISOString())
    },
    { accepts: "format", is_guess: true }
  ),
]

const LIBRARY = new Map(TOOLS.map((entry) => [entry.name, entry]))

function guessesFor(input: Uint8Array): Suggestion[] {
  const text = textOf(input.subarray(0, 4_096)).trim()
  const guesses: Suggestion[] = []
  const add = (transform: string, confidence: string, reason: string) =>
    guesses.push({ transform, confidence, reason })
  if (/^[[{]/.test(text)) add("json_format", "high", "is valid JSON")
  if (/%[\da-f]{2}/i.test(text)) {
    add("url_decode", "high", "every % is followed by two hexadecimal digits")
  }
  if (/^(?:[\da-f]{2}){4,}$/i.test(text)) {
    add("hex_decode", "medium", "has only pairs of hexadecimal digits")
  }
  if (/^\d{10}$/.test(text)) {
    add("unix_to_iso", "medium", "has the length of a Unix time in seconds")
  }
  if (/^[a-z\d+/]{8,}={0,2}$/i.test(text)) {
    add(
      "base64_decode",
      text.endsWith("=") ? "high" : "low",
      "has only characters of the Base64 alphabet"
    )
  }
  return guesses
}

/** The source, with the controls that tests need. */
export type MemoryDecoder = DecoderSource & {
  /** Every run that was asked for, without its keys. */
  readonly runs: readonly { input: Uint8Array; steps: string }[]
  /** Everything that was stored, as text. */
  stored: () => string
  /** Makes each following call fail with this reason, or work again. */
  breakWith: (reason: string | null) => void
  /** Time that each run takes, in milliseconds. */
  delay: number
  /** Stores a version behind the back of the screen, as another window would. */
  saveElsewhere: (id: string) => void
}

/** Makes a source. */
export function createMemoryDecoder({
  hasKeys = true,
  maxInput = 67_108_864,
}: { hasKeys?: boolean; maxInput?: number } = {}): MemoryDecoder {
  const runs: { input: Uint8Array; steps: string }[] = []
  const chains = new Map<string, (ChainContent & { savedAt: number })[]>()
  let broken: string | null = null
  let clock = Date.UTC(2026, 0, 1)

  const turn = async (signal?: AbortSignal, delay = 0) => {
    await new Promise((resolve) => setTimeout(resolve, delay))
    signal?.throwIfAborted()
    if (broken !== null) throw new Error(broken)
  }
  const versionsOf = (id: string) =>
    chains.get(id) ?? fail("This chain does not exist.")

  const outputs = async ({ input, steps, keys }: RunRequest) => {
    const done: { transform: string; bytes: Uint8Array }[] = []
    let current = input
    for (const [index, { transform, params = {} }] of steps.entries()) {
      const found = LIBRARY.get(transform)
      const key = keys.find(({ step }) => step === index)?.value ?? ""
      try {
        if (!found) return fail("no transform has this name")
        current = await found.work(current, params, key)
      } catch (error) {
        const reason = error instanceof Error ? error.message : String(error)
        return { done, failure: { step: index, transform, reason } }
      }
      done.push({ transform, bytes: current })
    }
    return { done, failure: null }
  }

  const source: MemoryDecoder = {
    maxInput,
    maxSteps: 31,
    acceptsKeys: hasKeys,
    runs,
    delay: 0,
    breakWith: (reason) => {
      broken = reason
    },
    stored: () => JSON.stringify([...chains.values()]),
    saveElsewhere: (id) => {
      const versions = versionsOf(id)
      const latest = versions.at(-1) ?? fail("There is no version.")
      versions.push({ ...latest, version: latest.version + 1 })
    },
    list: async (signal) => {
      await turn(signal)
      return TOOLS.map((entry) => {
        const transform: Partial<Tool> = { ...entry }
        delete transform.work
        return transform as Transform
      })
    },
    run: async (request, signal) => {
      runs.push({ input: request.input, steps: JSON.stringify(request.steps) })
      await turn(signal, source.delay)
      const { done, failure } = await outputs(request)
      return {
        steps: done.map(({ transform, bytes }, index): StepResult => {
          const limit =
            index === done.length - 1 ? RETURNED_LAST : RETURNED_BEFORE
          return {
            transform,
            size: bytes.length,
            bytes: bytes.slice(0, limit),
            isCut: bytes.length > limit,
          }
        }),
        failure,
      }
    },
    read: async (request, offset, length, signal) => {
      await turn(signal)
      const { done } = await outputs(request)
      return (done.at(-1)?.bytes ?? new Uint8Array()).slice(
        offset,
        offset + length
      )
    },
    suggest: async (input, signal) => {
      await turn(signal)
      return guessesFor(input)
    },
    chains: {
      list: async (signal) => {
        await turn(signal)
        return [...chains.values()]
          .flatMap((versions) => versions.at(-1) ?? [])
          .map(({ steps, ...chain }) => ({ ...chain, steps: steps.length }))
          .toReversed()
      },
      versions: async (id, signal) => {
        await turn(signal)
        return versionsOf(id)
          .map(({ version, savedAt, steps }) => ({
            version,
            savedAt,
            steps: steps.length,
          }))
          .toReversed()
      },
      get: async (id, version, signal) => {
        await turn(signal)
        return (
          versionsOf(id).find((candidate) => candidate.version === version) ??
          fail("This version does not exist.")
        )
      },
      save: async ({ id, name, after, steps }) => {
        await turn()
        clock += 60_000
        const own = id ?? `chn_${chains.size + 1}`
        const versions = id === null ? [] : versionsOf(id)
        const latest = versions.at(-1)?.version ?? null
        if (latest !== after) {
          fail(`Version ${latest ?? 0} was saved in the meantime.`)
        }
        const version = (latest ?? 0) + 1
        chains.set(own, [
          ...versions,
          { id: own, name, version, savedAt: clock, steps: [...steps] },
        ])
        return { id: own, version }
      },
    },
  }
  return source
}
