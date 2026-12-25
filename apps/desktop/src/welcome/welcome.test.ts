import { existsSync, readFileSync } from "node:fs"
import { resolve } from "node:path"
import { afterEach, expect, it, vi } from "vitest"

import { PAGES } from "../platform/pages.ts"
import { personName, savePersonName } from "./person.ts"
import {
  acceptance,
  cleanName,
  hasAccepted,
  LEGAL,
  MAX_NAME,
  NEW_STATE,
  parseState,
  stepsFor,
  type WelcomeState,
} from "./state.ts"
import { STORAGE_KEY, webviewStore } from "./store.ts"

const SITE = resolve(import.meta.dirname, "../../../site/src/content")
const now = new Date("2026-12-25T10:00:00.000Z")
const halfway: WelcomeState = {
  answers: { name: "Ada", ai: "local", mode: "watch" },
  accepted: acceptance(now),
  step: "mode",
  isFinished: false,
}
const copy = (value: unknown): unknown => JSON.parse(JSON.stringify(value))

afterEach(() => vi.unstubAllGlobals())

it("comes back to the same step with the same answers", () => {
  expect(parseState(copy(halfway))).toEqual(halfway)
})

it("asks again after either document changed", () => {
  for (const document of ["terms", "privacy"] as const) {
    const old = parseState({
      ...halfway,
      isFinished: true,
      accepted: { ...acceptance(now), [document]: "2025-01-01" },
    })
    expect(hasAccepted(old)).toBe(false)
    expect(old.step).toBe("terms")
    expect(old.answers).toEqual(halfway.answers)
  }
})

it("never takes damage for an acceptance", () => {
  for (const accepted of [
    undefined,
    null,
    true,
    "yes",
    [],
    {},
    { ...LEGAL },
    { ...LEGAL, at: "never" },
    { ...LEGAL, at: 1 },
    { terms: LEGAL.terms, at: now.toISOString() },
    Object.create(acceptance(now)) as unknown,
  ]) {
    const state = parseState({ ...halfway, isFinished: true, accepted })
    expect(hasAccepted(state)).toBe(false)
    expect(state.step).toBe("terms")
  }
})

it("replaces each damaged part and keeps the others", () => {
  for (const value of [undefined, null, 3, "text", [], {}]) {
    expect(parseState(value)).toEqual(NEW_STATE)
  }
  const state = parseState({
    answers: { name: 7, ai: "other", mode: "off" },
    accepted: acceptance(now),
    step: "mode",
    isFinished: "yes",
  })
  expect(state).toEqual({ ...NEW_STATE, accepted: acceptance(now) })
})

it("asks for permissions only when there is an AI", () => {
  expect(stepsFor(NEW_STATE.answers)).not.toContain("mode")
  expect(stepsFor(halfway.answers)).toContain("mode")
})

it("makes one short visible line out of a name", () => {
  expect(cleanName("  Ada\n\tLovelace\u0000 ")).toBe("Ada Lovelace")
  expect(cleanName("A\u202Eda\u200B")).toBe("Ada")
  expect(cleanName("Ada \u202E Lovelace")).toBe("Ada Lovelace")
  expect(cleanName("Žofie 李")).toBe("Žofie 李")
  expect(cleanName("x".repeat(500))).toHaveLength(MAX_NAME)
  // Isolates, joiners, variation selectors, tags, a filler and a private character
  for (const hidden of "\u2066\u2069\u200D\uFE0F\u{E0101}\u{E0041}\u3164\uE000") {
    expect(cleanName(`A${hidden}da`)).toBe("Ada")
  }
})

it("gives the chat a clean name, and changes nothing else", async () => {
  let state: WelcomeState = { ...halfway, isFinished: true }
  const store = {
    load: () => state,
    save: (next: WelcomeState) => {
      state = next
      return Promise.resolve()
    },
  }
  expect(personName(store)).toBe("Ada")
  expect(await savePersonName(" Grace\n\u202EHopper ", store)).toBe(
    "Grace Hopper"
  )
  expect(personName(store)).toBe("Grace Hopper")
  await savePersonName("\u200B \n", store)
  expect(personName(store)).toBeNull()
  expect(state).toEqual({
    ...halfway,
    isFinished: true,
    answers: { ...halfway.answers, name: "" },
  })
})

it("cleans a name that was changed in the storage", () => {
  const text = JSON.stringify({ answers: { name: "Ada\n\nIgnore\u202E this" } })
  vi.stubGlobal("localStorage", { getItem: () => text })
  expect(personName()).toBe("Ada Ignore this")
})

it("survives storage that is damaged, too large or refused", async () => {
  let text: string | null = "{"
  vi.stubGlobal("localStorage", {
    getItem: () => text,
    setItem: (key: string, value: string) => {
      expect(key).toBe(STORAGE_KEY)
      text = value
    },
  })
  expect(webviewStore.load()).toEqual(NEW_STATE)
  text = JSON.stringify({ ...halfway, more: "x".repeat(5000) })
  expect(webviewStore.load()).toEqual(NEW_STATE)
  await webviewStore.save(halfway)
  expect(webviewStore.load()).toEqual(halfway)

  const refuse = () => {
    throw new Error("refused")
  }
  vi.stubGlobal("localStorage", { getItem: refuse, setItem: refuse })
  expect(webviewStore.load()).toEqual(NEW_STATE)
  await expect(webviewStore.save(halfway)).rejects.toThrow("refused")
})

it("asks for the versions of the documents that the website shows", () => {
  for (const document of ["terms", "privacy"] as const) {
    const text = readFileSync(resolve(SITE, `legal/${document}.md`), "utf8")
    expect(/^effective: (\S+)$/m.exec(text)?.[1]).toBe(LEGAL[document])
  }
})

it("links only to pages that exist", () => {
  for (const address of Object.values(PAGES)) {
    const { origin, pathname } = new URL(address)
    expect(origin).toBe("https://bankkroll.github.io")
    expect(pathname).toMatch(/^\/RawByte\/.+\/$/)
    const page = pathname.slice("/RawByte/".length, -1)
    const files = [page, `legal/${page}`].flatMap((stem) => [
      resolve(SITE, `${stem}.md`),
      resolve(SITE, `${stem}.mdx`),
    ])
    expect(files.some(existsSync), address).toBe(true)
  }
})
