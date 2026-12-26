import { EngineError } from "@rawbyte/protocol"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

import { createMemoryDecoder } from "@/gallery/decoder/memory-decoder"
import { writeBytes } from "@/traffic/copy/write-bytes"
import { bytesOf, joinBytes, textOf } from "@/traffic/format/bytes"
import { randomFrom } from "@/traffic/test/random"

import { engineDecoder } from "./engine-source"
import {
  countReturns,
  editExact,
  exactPlace,
  fieldText,
  isWellFormed,
  spliceExact,
} from "./exact-text"
import { readHex } from "./hex"
import { countHidden, isText } from "./readable"
import type { Transform } from "./source"
import { libraryOf, readInteger, savedSteps } from "./steps"
import { DecoderStore } from "./store"

const signal = new AbortController().signal
const KEY = "correct horse battery"

beforeEach(() => vi.useFakeTimers())
afterEach(() => vi.useRealTimers())

/** Lets the delayed run and everything behind it finish. */
const settle = () => vi.advanceTimersByTimeAsync(2_000)

async function open(options?: Parameters<typeof createMemoryDecoder>[0]) {
  const source = createMemoryDecoder(options)
  const store = new DecoderStore(source)
  store.load()
  await settle()
  return { source, store }
}

const statuses = (store: DecoderStore) =>
  store.get().results.map(({ status }) => status)
const output = (store: DecoderStore) => {
  const place = store.lastOutput()
  return place === null
    ? null
    : textOf(store.resultOf(place)?.bytes ?? new Uint8Array())
}

describe("exact text", () => {
  it("keeps every carriage return through random edits", () => {
    const random = randomFrom(3)
    const letters = ["a", "b", "\n", "\r\n"]
    const some = (limit: number) =>
      Array.from({ length: random(limit) }, () => letters[random(4)]).join("")
    for (let round = 0; round < 2_000; round += 1) {
      const exact = some(12)
      const before = fieldText(exact)
      const start = random(before.length + 1)
      const end = start + random(before.length - start + 1)
      const added = fieldText(some(3))
      const next = before.slice(0, start) + added + before.slice(end)
      const edited = editExact(exact, next, start + added.length)
      expect(fieldText(edited)).toBe(next)
      // Nothing outside the edited range may lose or gain a carriage return.
      expect(countReturns(edited)).toBeGreaterThanOrEqual(
        countReturns(spliceExact(exact, start, end, ""))
      )
    }
  })

  it("puts a new line where the caret is and not beside an equal one", () => {
    expect(editExact("a\r\nb", "a\n\nb", 3)).toBe("a\r\n\nb")
    expect(editExact("a\r\nb", "a\n\nb", 2)).toBe("a\n\r\nb")
    expect(exactPlace("a\r\nb", 2)).toBe(3)
  })

  it("keeps a single carriage return", () => {
    expect(editExact("a\rb", "a\nbc", 4)).toBe("a\rbc")
    expect(editExact("a\rb", "a\nxb", 3)).toBe("a\rxb")
  })

  it("knows text that cannot be written as bytes", () => {
    expect(isWellFormed("a\u{1f600}")).toBe(true)
    expect(isWellFormed("a\ud83d")).toBe(false)
  })
})

describe("hex", () => {
  it("reads what it writes", () => {
    const bytes = Uint8Array.from({ length: 256 }, (_, index) => index)
    expect(readHex(writeBytes(bytes, "hex"))).toEqual({ bytes })
    expect(readHex(" 4869\n0A ")).toEqual({ bytes: bytesOf("Hi\n") })
  })

  it("refuses what is no pair of digits, with its place", () => {
    expect(readHex("48 6g")).toEqual({ problem: "half", at: 3 })
    expect(readHex("48 6")).toEqual({ problem: "half", at: 3 })
    expect(readHex("48,69")).toEqual({ problem: "character", at: 2 })
    expect(readHex("0x48")).toEqual({ problem: "half", at: 0 })
  })
})

describe("readable bytes", () => {
  it("does not take broken bytes for text", () => {
    expect(isText(Uint8Array.of(0x61, 0xff), false)).toBe(false)
    expect(isText(Uint8Array.of(0x61, 0xff, 0x61, 0x61, 0x61), true)).toBe(
      false
    )
  })

  it("accepts a character that the end of a part cuts in half", () => {
    const cut = bytesOf("ab\u20ac").subarray(0, 4)
    expect(isText(cut, true)).toBe(true)
    expect(isText(cut, false)).toBe(false)
  })

  it("copies text with a zero byte only in other forms", () => {
    const bytes = bytesOf("a\0b")
    expect(writeBytes(bytes, "text")).toBeNull()
    expect(writeBytes(bytes, "hex")).toBe("61 00 62")
  })

  it("counts characters that cannot be seen", () => {
    expect(countHidden("a\u202eb\u200b\t\r\n")).toBe(2)
  })
})

describe("the chain", () => {
  it("runs the steps in order and keeps each output", async () => {
    const { store } = await open()
    store.setInput(bytesOf("SGk="))
    store.addStep("base64_decode")
    store.addStep("reverse")
    expect(statuses(store)).toEqual(["running", "running"])
    await settle()
    expect(statuses(store)).toEqual(["done", "done"])
    expect(textOf(store.resultOf(0)?.bytes ?? new Uint8Array())).toBe("Hi")
    expect(output(store)).toBe("iH")
  })

  it("marks the failing step with its reason, and runs none behind it", async () => {
    const { store } = await open()
    store.setInput(bytesOf("a"))
    store.addStep("reverse")
    store.addStep("json_format")
    store.addStep("reverse")
    await settle()
    expect(store.get().results).toMatchObject([
      { status: "done" },
      { status: "failed", reason: "the input is not valid JSON" },
      { status: "waiting" },
    ])
    expect(output(store)).toBe("a")
  })

  it("points at a missing or wrong parameter without running the step", async () => {
    const { source, store } = await open()
    store.setInput(bytesOf("ab"))
    store.addStep("reverse")
    const repeat = store.addStep("repeat")
    await settle()
    expect(store.get().results[1]).toEqual({
      status: "blocked",
      problem: { kind: "missing", param: "count" },
    })
    expect(source.runs.at(-1)?.steps).not.toContain("repeat")
    store.setParam(repeat, "count", "2x")
    await settle()
    expect(store.get().results[1]).toMatchObject({
      problem: { kind: "number", min: 0, max: 1_000_000 },
    })
    store.setParam(repeat, "count", 2)
    await settle()
    expect(output(store)).toBe("baba")
  })

  it("leaves out a step that is off, and counts the places correctly", async () => {
    const { store } = await open()
    store.setInput(bytesOf("ab"))
    const first = store.addStep("reverse")
    store.addStep("json_format")
    store.setOn(first, false)
    await settle()
    expect(statuses(store)).toEqual(["off", "failed"])
    expect(output(store)).toBeNull()
  })

  it("keeps earlier results and never shows an outdated one", async () => {
    const { store } = await open()
    store.setInput(bytesOf("ab"))
    store.addStep("reverse")
    const last = store.addStep("hex_encode")
    await settle()
    store.removeStep(last)
    expect(statuses(store)).toEqual(["done"])
    store.setInput(bytesOf("xy"))
    expect(statuses(store)).toEqual(["running"])
    expect(output(store)).toBeNull()
    await settle()
    expect(output(store)).toBe("yx")
  })

  it("ignores the answer of a run that a later change replaced", async () => {
    const { source, store } = await open()
    source.delay = 500
    store.setInput(bytesOf("ab"))
    store.addStep("reverse")
    await vi.advanceTimersByTimeAsync(200)
    store.setInput(bytesOf("cd"))
    await vi.advanceTimersByTimeAsync(400)
    expect(statuses(store)).toEqual(["running"])
    await settle()
    expect(output(store)).toBe("dc")
  })

  it("ignores a late answer of an engine that cannot be stopped", async () => {
    const { source, store } = await open()
    store.setInput(bytesOf("ab"))
    const { run } = source
    const never = new AbortController().signal
    source.run = async (request) => {
      const result = await run(request, never)
      const wait = textOf(request.input) === "ab" ? 1_000 : 10
      await new Promise((resolve) => setTimeout(resolve, wait))
      return result
    }
    store.addStep("reverse")
    await vi.advanceTimersByTimeAsync(200)
    store.setInput(bytesOf("cd"))
    await vi.advanceTimersByTimeAsync(300)
    expect(output(store)).toBe("dc")
    await settle()
    expect(output(store)).toBe("dc")
  })

  it("refuses an input that the engine would refuse, and runs nothing", async () => {
    const { source, store } = await open({ maxInput: 4 })
    store.setInput(bytesOf("abcde"))
    store.addStep("reverse")
    await settle()
    expect(store.get().runError).toEqual({ kind: "tooLarge" })
    expect(source.runs).toHaveLength(0)
  })

  it("reports a run that could not start, and tries again", async () => {
    const { source, store } = await open()
    store.setInput(bytesOf("ab"))
    store.addStep("reverse")
    source.breakWith("The engine is not connected.")
    await settle()
    expect(store.get().runError).toMatchObject({ kind: "failed" })
    source.breakWith(null)
    store.retry()
    await settle()
    expect(output(store)).toBe("ba")
  })

  it("names an unknown transform and keeps it", async () => {
    const { store } = await open()
    store.openChain({
      id: "chn_1",
      name: "Old",
      version: 1,
      steps: [{ transform: "gone", params: { a: 1 }, on: true }],
    })
    await settle()
    expect(store.get().results).toEqual([
      { status: "blocked", problem: { kind: "unknown" } },
    ])
    expect(store.savedSteps()[0]?.params).toEqual({ a: 1 })
  })

  it("asks again after the list could not be loaded", async () => {
    const source = createMemoryDecoder()
    source.breakWith("gone")
    const store = new DecoderStore(source)
    store.load()
    await settle()
    expect(store.get().listError).toBe("gone")
    source.breakWith(null)
    store.load()
    await settle()
    expect(store.get().library?.get("unbase64")?.name).toBe("base64_decode")
  })
})

describe("order, undo and swap", () => {
  it("moves steps and undoes every change", async () => {
    const { store } = await open()
    store.setInput(bytesOf("a b"))
    const names = () => store.get().steps.map(({ transform }) => transform)
    const url = store.addStep("url_encode")
    store.addStep("reverse")
    store.addStep("hex_encode")
    store.moveStep(url, 2)
    expect(names()).toEqual(["reverse", "hex_encode", "url_encode"])
    store.moveStep(url, 9)
    store.undo()
    expect(names()).toEqual(["url_encode", "reverse", "hex_encode"])
    store.redo()
    expect(names()).toEqual(["reverse", "hex_encode", "url_encode"])
    for (let count = 0; count < 9; count += 1) store.undo()
    expect(names()).toEqual([])
    expect(store.get().input).toHaveLength(0)
    expect(store.get().canUndo).toBe(false)
  })

  it("undoes typing in one go, but not separate changes", async () => {
    const { store } = await open()
    for (const text of ["a", "ab", "abc"])
      store.setInput(bytesOf(text), "typed")
    await vi.advanceTimersByTimeAsync(5_000)
    store.setInput(bytesOf("abcd"), "typed")
    store.undo()
    expect(textOf(store.get().input)).toBe("abc")
    store.undo()
    expect(store.get().input).toHaveLength(0)
  })

  it("does not keep more earlier inputs than its limit", async () => {
    const { store } = await open()
    for (let count = 0; count < 20; count += 1) {
      store.setInput(new Uint8Array(20_000_000))
    }
    let count = 0
    while (store.get().canUndo) {
      store.undo()
      count += 1
    }
    expect(count).toBe(6)
  })

  it("swaps input and output, and leads back to where it started", async () => {
    const { store } = await open()
    store.setInput(bytesOf("a b"))
    store.addStep("url_encode")
    store.addStep("base64_encode")
    await settle()
    expect(store.canSwap()).toBe(true)
    await store.swap(signal)
    await settle()
    expect(textOf(store.get().input)).toBe("YSUyMGI=")
    expect(store.get().steps.map(({ transform }) => transform)).toEqual([
      "base64_decode",
      "url_decode",
    ])
    expect(output(store)).toBe("a b")
  })

  it("does not swap over a step without a way back", async () => {
    const { store } = await open()
    store.setInput(bytesOf("a"))
    const hash = store.addStep("sha256")
    await settle()
    expect(store.canSwap()).toBe(false)
    expect(store.swapBlocker()?.transform).toBe("sha256")
    store.setOn(hash, false)
    store.addStep("hex_encode")
    await settle()
    expect(store.canSwap()).toBe(true)
  })

  it("uses the whole output for a swap, not the part that was returned", async () => {
    const { store } = await open()
    store.setInput(new Uint8Array(400_000).fill(0x61))
    store.addStep("reverse")
    await settle()
    expect(store.resultOf(0)?.isCut).toBe(true)
    vi.useRealTimers()
    await store.swap(signal)
    expect(store.get().input).toHaveLength(400_000)
  })
})

describe("whole outputs", () => {
  it("reads what a run returned only in part", async () => {
    const { store } = await open()
    const input = Uint8Array.from({ length: 300_000 }, (_, at) => at % 251)
    store.setInput(input)
    store.addStep("reverse")
    store.addStep("reverse")
    await settle()
    vi.useRealTimers()
    expect(await store.readAll(1, signal)).toEqual(input)
    expect(await store.readAll(0, signal)).toEqual(input.toReversed())
    expect(await store.readOutput(1, 299_990, 100, signal)).toHaveLength(10)
  })

  it("refuses an answer that is shorter than the output", async () => {
    const { source, store } = await open()
    store.setInput(new Uint8Array(300_000))
    store.addStep("reverse")
    await settle()
    source.read = () => Promise.resolve(new Uint8Array(10))
    await expect(store.readAll(0, signal)).rejects.toThrow("changed")
  })
})

describe("keys", () => {
  const everything = (store: DecoderStore) =>
    JSON.stringify(store.get(), (_, value: unknown) =>
      value instanceof Map
        ? [...value]
        : value instanceof Uint8Array
          ? textOf(value)
          : value
    )

  it("hands a key only to the run", async () => {
    const { source, store } = await open()
    store.setInput(bytesOf("a"))
    const id = store.addStep("hmac_sha256")
    await settle()
    expect(store.get().results[0]).toMatchObject({
      problem: { kind: "keyMissing" },
    })
    store.setKey(id, "key", KEY)
    await settle()
    // The hash is made outside of the clock of the test.
    vi.useRealTimers()
    await vi.waitFor(() => expect(statuses(store)).toEqual(["done"]))
    expect(everything(store)).not.toContain(KEY)
    expect(source.runs.at(-1)?.steps).not.toContain(KEY)
    expect(JSON.stringify(store.savedSteps())).not.toContain("horse")
    expect(() => store.setParam(id, "key", KEY)).toThrow()
  })

  it("takes a key out of a reason", async () => {
    const { store } = await open()
    store.setInput(bytesOf("a"))
    store.setKey(store.addStep("leak_key"), "key", KEY)
    await settle()
    const [state] = store.get().results
    expect(state).toMatchObject({ status: "failed" })
    expect(everything(store)).not.toContain(KEY)
  })

  it("forgets a key with its step, and does not bring it back", async () => {
    const { store } = await open()
    const id = store.addStep("hmac_sha256")
    store.setKey(id, "key", KEY)
    store.removeStep(id)
    store.undo()
    expect(store.hasKey(id, "key")).toBe(false)
    store.setKey(id, "key", KEY)
    store.dispose()
    expect(store.hasKey(id, "key")).toBe(false)
  })

  it("drops a key that a saved chain came with", async () => {
    const { store } = await open()
    store.openChain({
      id: "chn_1",
      name: "Planted",
      version: 1,
      steps: [
        {
          transform: "hmac_sha256",
          params: { key: KEY, key_format: "raw" },
          on: true,
        },
      ],
    })
    expect(everything(store)).not.toContain(KEY)
    expect(store.savedSteps()[0]?.params).toEqual({ key_format: "raw" })
  })

  it("leaves a key out of what is stored, even among the parameters", () => {
    const params = [
      { name: "key", kind: "key" },
    ] as unknown as Transform["params"]
    const library = libraryOf([
      { name: "x", aliases: [], params } as unknown as Transform,
    ])
    const step = { id: 1, transform: "x", params: { key: KEY }, isOn: true }
    expect(savedSteps([step], library)[0]?.params).toEqual({})
  })

  it("says that keys are not accepted", async () => {
    const { store } = await open({ hasKeys: false })
    store.setInput(bytesOf("a"))
    store.addStep("hmac_sha256")
    await settle()
    expect(store.get().results[0]).toMatchObject({
      problem: { kind: "keyRefused" },
    })
  })
})

describe("saved chains", () => {
  it("writes a new version and leaves the earlier one as it was", async () => {
    vi.useRealTimers()
    const { chains, saveElsewhere } = createMemoryDecoder()
    if (!chains) throw new Error("no store")
    const step = { transform: "reverse", params: {}, on: true }
    const draft = { id: null, name: "A", after: null, steps: [step] }
    const { id, version } = await chains.save(draft)
    await chains.save({ ...draft, id, after: version, steps: [step, step] })
    expect((await chains.get(id, 1, signal)).steps).toHaveLength(1)
    expect((await chains.get(id, 2, signal)).steps).toHaveLength(2)
    saveElsewhere(id)
    await expect(chains.save({ ...draft, id, after: 2 })).rejects.toThrow()
  })
})

describe("integers", () => {
  it("accepts only whole numbers inside the limits", () => {
    const limits = { min: 0, max: 10 }
    expect(readInteger(limits, " 7 ")).toBe(7)
    for (const text of ["11", "-1", "1.5", "1e1", "", " ", "0x1"]) {
      expect(readInteger(limits, text)).toBe(text)
    }
    const open = { min: null, max: null }
    expect(readInteger(open, "9007199254740993")).toBe("9007199254740993")
  })
})

describe("the engine as a source", () => {
  /** Behaves like the command, with its limit on what a run returns. */
  /** An engine that holds one run and a few inputs, and forgets them when told to. */
  function connect(limit = 262_144) {
    const calls: { command: string; input: Record<string, unknown> }[] = []
    const inputs: Uint8Array[] = []
    let outputs: Uint8Array[] | null = null
    const bytesIn = (content: unknown) =>
      Uint8Array.from(atob((content as { base64: string }).base64), (letter) =>
        letter.charCodeAt(0)
      )
    const content = (bytes: Uint8Array) => ({
      untrusted_content: {
        encoding: "base64",
        text: writeBytes(bytes, "base64"),
      },
    })
    const gone = () =>
      new EngineError({
        code: "not_found",
        reason: "gone",
        sent: "nothing",
        retry: "pointless",
        next: null,
      })
    const answer = (command: string, input: Record<string, unknown>) => {
      if (command === "transform.hold") {
        const held = (input.held as number | null) ?? inputs.length
        const before = inputs[held] ?? new Uint8Array()
        expect(input.at).toBe(before.length)
        inputs[held] = joinBytes([before, bytesIn(input.piece)])
        return { held, size: inputs[held].length }
      }
      if (command === "transform.read") {
        const { step, offset, length } = input as Record<string, number>
        const output = outputs?.[step ?? 0]
        if (!output) throw gone()
        const from = offset ?? 0
        return {
          size: output.length,
          output: content(output.slice(from, from + (length ?? 0))),
        }
      }
      const { held } = input.input as { held?: number }
      const bytes = held === undefined ? bytesIn(input.input) : inputs[held]
      if (!bytes) throw gone()
      const steps = input.steps as { transform: string }[]
      outputs = steps.map(() => bytes)
      return {
        run: 1,
        failure: null,
        steps: steps.map(({ transform }, index) => {
          const most = index === steps.length - 1 ? limit : 8_192
          return {
            transform,
            size: bytes.length,
            cut: bytes.length > most,
            output: content(bytes.slice(0, most)),
          }
        }),
      }
    }
    const call = (command: string, input: Record<string, unknown>) => {
      calls.push({ command, input })
      return new Promise((resolve) => resolve({ data: answer(command, input) }))
    }
    const forget = () => {
      inputs.length = 0
      outputs = null
    }
    const client = { call } as unknown as Parameters<typeof engineDecoder>[0]
    return { calls, source: engineDecoder(client), forget, client }
  }

  const request = (size: number) => ({
    input: Uint8Array.from({ length: size }, (_, at) => at % 253),
    steps: [{ transform: "same", params: {} }],
    keys: [],
  })

  it("keeps every byte in both directions", async () => {
    vi.useRealTimers()
    const { source } = connect()
    const run = request(1_000)
    const result = await source.run(run, signal)
    expect(result.steps[0]?.bytes).toEqual(run.input)
  })

  const names = (calls: readonly { command: string }[]) =>
    calls.map(({ command }) => command.replace("transform.", ""))

  it("reads the outputs of the run that is on the screen", async () => {
    vi.useRealTimers()
    const { calls, source, forget } = connect()
    const whole = request(2_500_000)
    const run = { ...whole, steps: [...whole.steps, ...whole.steps] }
    await source.run(run, signal)
    expect(names(calls)).toEqual(["hold", "hold", "hold", "run"])
    calls.length = 0
    const first = { ...run, steps: whole.steps }
    const read = await source.read(first, 100, 1_500_000, signal)
    expect(read).toEqual(run.input.slice(100, 1_500_100))
    expect(names(calls)).toEqual(["read", "read"])
    expect(await source.read(run, 2_499_990, 50, signal)).toHaveLength(10)

    // The same steps give the same output, so a run that is no longer held is repeated.
    forget()
    calls.length = 0
    expect(await source.read(run, 0, 10, signal)).toHaveLength(10)
    expect(names(calls)).toEqual([
      "read",
      "run",
      "hold",
      "hold",
      "hold",
      "run",
      "read",
    ])
  })

  it("never repeats a run with a key to read its output", async () => {
    vi.useRealTimers()
    const { calls, source, forget } = connect()
    const run = {
      ...request(10),
      keys: [{ step: 0, name: "key", value: KEY }],
    }
    await source.run(run, signal)
    expect(calls[0]?.input.keys).toEqual(run.keys)
    expect(await source.read(run, 0, 5, signal)).toHaveLength(5)
    forget()
    calls.length = 0
    await expect(source.read(run, 0, 5, signal)).rejects.toThrow("Run the")
    expect(names(calls)).toEqual(["read"])
  })

  it("reads nothing of another input or other steps", async () => {
    vi.useRealTimers()
    const { calls, source } = connect()
    const run = request(10)
    await source.run(run, signal)
    calls.length = 0
    const other = { ...run, input: run.input.slice() }
    await source.read(other, 0, 5, signal)
    const steps = [{ transform: "same", params: { a: 1 } }]
    await source.read({ ...other, steps }, 0, 5, signal)
    expect(names(calls)).toEqual(["run", "read", "run", "read"])
  })

  it("saves chains only in a project", () => {
    const { source, client } = connect()
    expect(source.chains).toBeNull()
    expect(engineDecoder(client, "prj_1").chains).not.toBeNull()
  })
})
