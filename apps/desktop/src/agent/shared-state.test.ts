/** What the side panel and the Agent screen share. */
import { describe, expect, it, vi } from "vitest"

import { CHOSEN_FILES, u } from "@/gallery/agent/sample-messages"

import { Announcer } from "./announcements.tsx"
import { attachmentKey, openable } from "./attachment-key.ts"
import { reasonOf } from "./chat-context.tsx"
import { problemOf } from "./chosen-files-dialog.tsx"
import { noticeOf } from "./obstacle.ts"
import { SharedMap } from "./shared-map.ts"
import { type Attachment, ChatError } from "./source.ts"

describe("Announcer", () => {
  const report = { answer: "Done", notice: "", waiting: "" }

  it("speaks for one screen, and goes on when that one closes", () => {
    const announcer = new Announcer()
    const hear = vi.fn()
    announcer.subscribe(hear)
    announcer.report("panel", report)
    announcer.report("center", report)
    expect(hear).toHaveBeenCalledTimes(1)
    announcer.report("center", { ...report, answer: "Other" })
    expect(announcer.get().answer).toBe("Done")
    announcer.report("panel", null)
    expect(announcer.get().answer).toBe("Other")
    announcer.report("center", null)
    expect(announcer.get().answer).toBe("")
  })

  it("keeps the words about an action apart from the report", () => {
    const announcer = new Announcer()
    announcer.say("Moved")
    announcer.report("panel", report)
    expect(announcer.get()).toEqual({ ...report, said: "Moved" })
  })
})

describe("SharedMap", () => {
  it("returns the same value until it is set again", () => {
    const map = new SharedMap<string, { text: string }>()
    const hear = vi.fn()
    const end = map.subscribe(hear)
    const value = { text: "a" }
    map.set("one", value)
    expect(map.get("one")).toBe(value)
    map.set("one", undefined)
    expect(map.get("one")).toBeUndefined()
    end()
    map.set("one", value)
    expect(hear).toHaveBeenCalledTimes(2)
  })
})

describe("attachments", () => {
  const whole: Attachment = {
    kind: "exchange",
    id: "exc_1",
    label: u("GET /"),
    tokens: null,
  }
  const range = { offset: 0, length: 4, decoded: false }

  it("tells a request from its parts", () => {
    const all: Attachment[] = [
      whole,
      { ...whole, part: { side: "request", range: null } },
      { ...whole, part: { side: "response", range: null } },
      { ...whole, part: { side: "response", range } },
      {
        ...whole,
        part: { side: "response", range: { ...range, decoded: true } },
      },
      { ...whole, part: { side: "response", range: { ...range, length: 5 } } },
      { ...whole, kind: "file" },
    ]
    expect(new Set(all.map(attachmentKey)).size).toBe(all.length)
  })

  it("opens nothing for a file from the computer", () => {
    const open = vi.fn()
    expect(openable({ ...whole, kind: "disk_file" }, open)).toEqual({})
    openable(whole, open).onOpen?.()
    expect(open).toHaveBeenCalledWith({
      kind: "exchange",
      id: "exc_1",
      label: whole.label,
    })
  })

  it("refuses a file above the limit even when the engine does not", () => {
    const problems = CHOSEN_FILES.map((file) => problemOf(file, 10_485_760))
    expect(problems.map((problem) => problem !== null)).toEqual([
      false,
      false,
      true,
      true,
    ])
  })
})

describe("texts about failures", () => {
  it("add what to do next", () => {
    expect(reasonOf(new ChatError("Refused.", "Ask for less."))).toBe(
      "Refused. Ask for less."
    )
    expect(reasonOf(new ChatError("Refused."))).toBe("Refused.")
  })

  it("join everything that keeps a message from being sent", () => {
    expect(noticeOf(null, { text: "Hello" })).toBe("")
    expect(
      noticeOf({ kind: "mode_off" }, { text: "a".repeat(100_001) })
    ).toMatch(/^The agent is off\. .+ too long/)
  })
})
