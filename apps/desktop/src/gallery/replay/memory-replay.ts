/**
 * Replay without an engine, for the lab and the browser suite. Its servers are made up, and it keeps
 * everything in memory: a new page starts from the beginning.
 */
import type { EvidencePinOutput, TrafficGetOutput } from "@rawbyte/protocol"

import { bytesOf, joinBytes } from "@/traffic/format/bytes"
import { readBytes } from "@/traffic/message-document"
import {
  type ExchangeDetails,
  type ExchangeId,
  MAX_PART_BYTES,
  type Recorded,
  type RecordedActionId,
  type SideInput,
  type TrafficRow,
  type TrafficSource,
} from "@/traffic/source"
import { readRequest } from "@/replay/request"
import {
  type Branch,
  type BranchId,
  type Change,
  type ConversationKind,
  type Draft,
  DraftConflict,
  type Frame,
  type Group,
  type GroupResult,
  type Hop,
  MAX_FRAME_BYTES,
  type OutgoingFrame,
  type ReplaySource,
  type Run,
  SendRefused,
  type SendEvent,
  type Sent,
  type StoredDraft,
  type Tab,
  type TabId,
  type Version,
  type VersionId,
} from "@/replay/source"

import {
  createMemoryApprovals,
  type MemoryApprovals,
} from "../approval/memory-approvals"
import { REPLAY_APPROVAL } from "../approval/samples"
import { encode, findIn } from "../traffic/memory-source"
import {
  addressOf,
  bodyOf,
  type LabBody,
  statusLine,
} from "../traffic/messages"
import {
  checkDraft,
  charsOf,
  isInScope,
  quoted,
  requestOf,
  VARIABLES,
} from "./lab-message"
import { answerFor, type LabAnswer, type LabRecord } from "./lab-server"

const START = Date.UTC(2026, 11, 25, 9)
const PAGE = 1_000
const STEP_MS = 40
/** Steps of an answer that takes long enough to be cancelled. */
const SLOW_STEPS = 500

/** Calls that tests can make fail. */
type FaultyCall = "load" | "draft" | "save" | "check" | "versions" | "send"

/** The source with controls for tests. */
export type MemoryReplay = ReplaySource & {
  approvals: MemoryApprovals
  /** Makes the next call fail with this reason. */
  fail: (call: FaultyCall, reason: string) => void
  /** Stores another draft, as another window would. */
  interfere: (tab: TabId, message: string) => void
  /** Sends the stored draft of a request, as the agent would. */
  sendElsewhere: (tab: TabId) => Promise<void>
  /** Reads what is stored for a request. */
  stored: (tab: TabId) => { draft: Draft; message: string }
  /** The bytes of every request that a server got, one character for each byte. */
  received: string[]
}

type StoredVersion = { version: Version; draft: Draft; tab: TabId }

/** Names a request of the lab, for tests. */
export const labTab = (number: number): TabId => `rtb_${number}`

/** A draft that sends a message to the lab. */
export function draftOf(
  message: Uint8Array,
  change: Partial<Draft> = {}
): Draft {
  return {
    message,
    protocol: "http1",
    target: { scheme: "https", host: "api.shop.test", port: 443 },
    server_name: { kind: "target" },
    identity: null,
    redirects: { follow: false, most: 5 },
    reuses_connection: true,
    fixes: {
      line_ends: true,
      head_end: true,
      host: true,
      content_length: true,
    },
    is_raw: false,
    conversation: null,
    ...change,
  }
}

const HOST = "Host: api.shop.test"
const frame = (
  type: OutgoingFrame["type"],
  after_ms: number,
  text: string
): OutgoingFrame => ({ type, after_ms, payload: bytesOf(text) })

type Sample = {
  tab: Partial<Pick<Tab, "name" | "color" | "group">>
  draft: Draft
}

const SAMPLES: readonly Sample[] = [
  {
    tab: { name: "Order of another user", color: "orange" },
    draft: draftOf(
      requestOf("GET", "/{{base.version}}/orders/{{order.id}}", [
        HOST,
        "Authorization: Bearer {{admin.token}}",
        "Accept: application/json",
      ])
    ),
  },
  {
    tab: {},
    draft: draftOf(
      requestOf(
        "POST",
        "/v1/orders",
        [HOST, "Content-Type: application/json"],
        '{"item":"A-100","count":2}'
      )
    ),
  },
  {
    tab: { name: "Live prices" },
    draft: draftOf(requestOf("GET", "/live", [HOST, "Upgrade: websocket"]), {
      conversation: {
        kind: "websocket",
        keeps_timing: true,
        frames: [
          frame("text", 0, '{"subscribe":"prices"}'),
          frame("ping", 40, ""),
          frame("text", 20, '{"unsubscribe":"prices"}'),
        ],
      },
    }),
  },
  {
    tab: {},
    draft: draftOf(
      bytesOf(
        ":method: POST\r\n:scheme: https\r\n:authority: api.shop.test\r\n:path: /shop.Orders/Get\r\ncontent-type: application/grpc\r\nte: trailers\r\n\r\n"
      ),
      {
        protocol: "http2",
        conversation: {
          kind: "grpc",
          keeps_timing: false,
          frames: [frame("binary", 0, "\n\u0004A-10")],
        },
      }
    ),
  },
  {
    tab: { group: "rgr_1", name: "Take the coupon" },
    draft: draftOf(
      requestOf("POST", "/v1/coupons/take", [HOST], '{"code":"XMAS"}')
    ),
  },
  {
    tab: { group: "rgr_1", name: "Take it again", color: "blue" },
    draft: draftOf(
      requestOf("POST", "/v1/coupons/take", [HOST], '{"code":"XMAS"}')
    ),
  },
]

function startOf(draft: Draft): Pick<Tab, "method" | "path" | "host"> {
  const reading = readRequest(draft.message, draft.protocol, !draft.is_raw)
  const { host } = draft.target
  if ("problem" in reading) return { method: "", path: "", host }
  const { method, path } = reading.request
  return { method, path, host }
}

function changesOf(draft: Draft, before: Draft | null): Change[] {
  if (!before) return [{ part: "first", name: null }]
  const changes: Change[] = []
  const add = (part: Change["part"], name: string | null = null) =>
    changes.push({ part, name })
  const now = readRequest(draft.message, draft.protocol, !draft.is_raw)
  const old = readRequest(before.message, before.protocol, !before.is_raw)
  if ("request" in now && "request" in old) {
    if (now.request.method !== old.request.method) add("method")
    if (now.request.path !== old.request.path) add("path")
    const valuesOf = (fields: typeof now.request.fields) =>
      new Map(fields.map(({ name, value }) => [name.toLowerCase(), value]))
    const [values, olds] = [now, old].map((one) => valuesOf(one.request.fields))
    for (const name of new Set([
      ...(values?.keys() ?? []),
      ...(olds?.keys() ?? []),
    ])) {
      if (values?.get(name) !== olds?.get(name)) add("header", name)
    }
    const bodyText = (one: Draft, start: number) =>
      charsOf(one.message.subarray(start))
    if (
      bodyText(draft, now.request.bodyStart) !==
      bodyText(before, old.request.bodyStart)
    ) {
      add("body")
    }
  } else if (charsOf(draft.message) !== charsOf(before.message)) add("body")
  const differs = (part: (one: Draft) => unknown) =>
    JSON.stringify(part(draft)) !== JSON.stringify(part(before))
  if (differs(({ target, server_name }) => [target, server_name])) add("target")
  if (differs(({ identity }) => identity)) add("identity")
  if (differs(({ protocol }) => protocol)) add("protocol")
  if (differs(({ reuses_connection }) => reuses_connection)) add("connection")
  if (differs(({ conversation }) => conversation)) add("frames")
  return changes
}

function framesFor(draft: Draft): Frame[] {
  const { conversation } = draft
  if (!conversation) return []
  const frames: Omit<Frame, "number">[] = []
  let at = 24
  for (const { type, after_ms, payload } of conversation.frames) {
    at += conversation.keeps_timing ? after_ms : 1
    const size = payload.length
    const cut = payload.slice(0, MAX_FRAME_BYTES)
    frames.push({ direction: "sent", at_ms: at, type, size, payload: cut })
    const answer = bytesOf(
      type === "ping" ? "" : `{"seen":${size},"note":"<b>\u202Eko</b>"}`
    )
    frames.push({
      direction: "received",
      at_ms: at + 9,
      type: type === "ping" ? "pong" : type,
      size: answer.length,
      payload: answer,
    })
  }
  return frames.map((one, index) => ({ number: index + 1, ...one }))
}

/**
 * Makes the source.
 *
 * @param options.traffic Where every other exchange comes from.
 * @param options.versions Number of versions that the first request has at the start.
 * @param options.conversations Kinds that can be sent.
 * @returns The source, and the traffic with the exchanges of Replay in it.
 */
export function createMemoryReplay({
  traffic,
  versions: startCount = 0,
  conversations = ["websocket", "grpc"],
}: {
  traffic: TrafficSource
  versions?: number
  conversations?: readonly ConversationKind[]
}): { replay: MemoryReplay; traffic: TrafficSource } {
  let groups: Group[] = [{ id: "rgr_1", name: "Coupon race", color: "purple" }]
  let tabs: Tab[] = []
  let active: TabId | null = labTab(1)
  let count = 0
  const closed = new Map<TabId, { tab: Tab; before: TabId | null }>()
  const drafts = new Map<TabId, StoredDraft>()
  const versions = new Map<TabId, StoredVersion[]>()
  const byId = new Map<VersionId, StoredVersion>()
  const branches = new Map<BranchId, Branch & { tab: TabId }>()
  const followed = new Set<VersionId>()
  const records = new Map<ExchangeId, LabRecord>()
  const frames = new Map<ExchangeId, Frame[]>()
  const pins = new Map<ExchangeId, { id: `evi_${string}`; note: string }[]>()
  const pinActions = new Map<
    RecordedActionId,
    { undo: () => void; redo: () => void }
  >()
  const listeners = new Set<(tab: TabId | null) => void>()
  const faults = new Map<FaultyCall, string>()
  const received: string[] = []
  const answers = new Map<string, (isAllowed: boolean) => void>()
  const approvals = createMemoryApprovals(({ approval }, answer) =>
    answers.get(approval.id)?.(answer.choice !== "deny")
  )

  const turn = async (signal?: AbortSignal, call?: FaultyCall) => {
    await new Promise((resolve) => setTimeout(resolve, 0))
    signal?.throwIfAborted()
    if (call === undefined) return
    const reason = faults.get(call)
    if (reason === undefined) return
    faults.delete(call)
    throw new Error(reason)
  }
  const next = () => (count += 1)
  const tell = (tab: TabId | null) => listeners.forEach((hear) => hear(tab))
  const list = () => ({ groups: [...groups], tabs: [...tabs], active })

  const tabOf = (id: TabId): Tab => {
    const tab = tabs.find((one) => one.id === id)
    if (!tab) throw new Error("This request is no longer in the list.")
    return tab
  }
  const draftFor = (id: TabId): StoredDraft => {
    const stored = drafts.get(id)
    if (!stored) throw new Error("This request is no longer in the list.")
    return stored
  }
  const putTab = (tab: Tab, before: TabId | null) => {
    const rest = tabs.filter(({ id }) => id !== tab.id)
    const place = rest.findIndex(({ id }) => id === before)
    rest.splice(place < 0 ? rest.length : place, 0, tab)
    tabs = rest
  }
  const addTab = (draft: Draft, change: Partial<Tab> = {}): Tab => {
    const tab: Tab = {
      id: labTab(next()),
      group: null,
      name: null,
      color: null,
      ignored: [],
      ...startOf(draft),
      ...change,
    }
    drafts.set(tab.id, { draft, revision: 1, base: null })
    versions.set(tab.id, [])
    putTab(tab, null)
    return tab
  }

  const recordOf = (id: ExchangeId): LabRecord | undefined => records.get(id)
  const addRecord = (record: Omit<LabRecord, "id" | "at">): LabRecord => {
    const number = records.size + 1
    const id: ExchangeId = `exc_zz${String(number).padStart(8, "0")}`
    const full = { ...record, id, at: START + number * 1_000 }
    records.set(id, full)
    return full
  }

  /** Stores a version behind its parent, or on a new branch when the parent has a successor. */
  const addVersion = (
    tab: TabId,
    draft: Draft,
    parent: VersionId | null,
    result: Pick<Version, "hops" | "outcome" | "reason" | "sent">
  ) => {
    const known = versions.get(tab) ?? []
    const before = parent === null ? undefined : byId.get(parent)
    const startsBranch =
      parent === null ? true : before === undefined || followed.has(parent)
    let branch = before ? branches.get(before.version.branch) : undefined
    if (startsBranch || !branch) {
      const names = [...branches.values()].filter((one) => one.tab === tab)
      branch = {
        id: `rbr_${branches.size + 1}`,
        name: names.length === 0 ? "Main" : `Branch ${names.length + 1}`,
        tab,
      }
      branches.set(branch.id, branch)
    }
    if (parent !== null) followed.add(parent)
    const number = known.length + 1
    const version: Version = {
      ...result,
      id: `rvr_${tab.slice(4)}_${number}`,
      number,
      branch: branch.id,
      parent,
      name: null,
      at: START + number * 1_000,
      changes: changesOf(draft, before?.draft ?? null),
      conversation: draft.conversation?.kind ?? null,
    }
    const stored = { version, draft, tab }
    known.push(stored)
    versions.set(tab, known)
    byId.set(version.id, stored)
    return { version, branch: { id: branch.id, name: branch.name } }
  }

  const sleep = (signal: AbortSignal) =>
    new Promise<boolean>((resolve) => {
      if (signal.aborted) {
        resolve(true)
        return
      }
      const stop = () => {
        clearTimeout(timer)
        resolve(true)
      }
      const timer = setTimeout(() => {
        signal.removeEventListener("abort", stop)
        resolve(false)
      }, STEP_MS)
      signal.addEventListener("abort", stop, { once: true })
    })

  const askFirst = async (
    sentence: string,
    hear: (event: SendEvent) => void,
    signal: AbortSignal
  ) => {
    const sample = {
      ...REPLAY_APPROVAL,
      approval: {
        ...REPLAY_APPROVAL.approval,
        id: `apr_replay_${next()}` as const,
        sentence,
      },
      question: {
        ...REPLAY_APPROVAL.question,
        sentence,
        heading: "Rawbyte asks: do you want to send this?",
        facts: REPLAY_APPROVAL.question.facts.map((fact) =>
          fact.label === "Asks because"
            ? {
                ...fact,
                value: [
                  {
                    kind: "text" as const,
                    text: "This request can delete data.",
                  },
                ],
              }
            : fact
        ),
        contents: [],
        ends: Date.now() + 300_000,
      },
    }
    const { id } = sample.approval
    approvals.add(sample)
    const isAllowed = await new Promise<boolean>((resolve) => {
      answers.set(id, resolve)
      signal.addEventListener("abort", () => resolve(false), { once: true })
      hear({ kind: "asks", approval: sample.approval })
    })
    answers.delete(id)
    approvals.end(id)
    if (signal.aborted) {
      throw new SendRefused("declined", "It was cancelled before the answer.")
    }
    if (!isAllowed) throw new SendRefused("declined", "You declined it.")
  }

  const refuseIfNeeded = (draft: Draft) => {
    const check = checkDraft(draft)
    const missing = check.variables.filter(({ state }) => state !== "ready")
    if (missing.length > 0 || !check.message) {
      const names = missing.map(({ text }) => text).join(", ")
      throw new SendRefused("variable", `No value for ${names}.`)
    }
    if (check.decision.verdict === "blocked") {
      throw new SendRefused("scope", check.decision.reason)
    }
    if (
      draft.conversation &&
      !conversations.includes(draft.conversation.kind)
    ) {
      throw new SendRefused(
        "message",
        "This kind of conversation cannot be sent."
      )
    }
    return { bytes: check.message.bytes, decision: check.decision }
  }

  /** Sends one request and what its redirects lead to. */
  const exchange = async (
    tab: TabId,
    draft: Draft,
    parent: VersionId | null,
    hear: (event: SendEvent) => void,
    signal: AbortSignal
  ) => {
    const { bytes } = refuseIfNeeded(draft)
    const reading = readRequest(bytes, draft.protocol, false)
    const start =
      "request" in reading ? reading.request : { method: "", path: "/" }
    const { scheme, host, port } = draft.target
    let place = {
      scheme,
      host,
      port,
      path: start.path.startsWith("/") ? start.path : "/",
    }
    let request = bytes
    const total = bytes.length
    const all: Sent = { at_least: total, at_most: total, total }
    const hops: Hop[] = []
    const most = draft.redirects.follow ? draft.redirects.most : 0
    for (let hop = 0; ; hop += 1) {
      const url = `${place.scheme}://${place.host}${place.path}`
      hear({
        kind: "sending",
        sent: { at_least: 0, at_most: 0, total },
        received: 0,
        url,
      })
      const steps = place.path.startsWith("/slow") ? SLOW_STEPS : 1
      for (let step = 1; step <= steps; step += 1) {
        const isCancelled = await sleep(signal)
        const isSent = step > 1 || steps === 1
        if (isCancelled) {
          const sent = isSent ? all : { at_least: 0, at_most: 0, total }
          const record = isSent
            ? addRecord({
                ...place,
                method: start.method,
                request,
                answer: null,
              })
            : null
          hops.push({
            exchange: record?.id ?? null,
            url,
            status: null,
            size: null,
            duration_ms: null,
            blocked: null,
          })
          return addVersion(tab, draft, parent, {
            hops,
            outcome: "cancelled",
            reason: null,
            sent,
          })
        }
        hear({ kind: "sending", sent: all, received: (step - 1) * 512, url })
      }
      const answer: LabAnswer = answerFor(
        start.method,
        place.path,
        charsOf(request),
        next()
      )
      if ("reason" in answer) {
        const [least, mostSent] = answer.sent.map((share) =>
          Math.floor(share * total)
        )
        const hasLeft = (mostSent ?? 0) > 0
        if (hasLeft) received.push(charsOf(request))
        const record = hasLeft
          ? addRecord({ ...place, method: start.method, request, answer: null })
          : null
        hops.push({
          exchange: record?.id ?? null,
          url,
          status: null,
          size: null,
          duration_ms: null,
          blocked: null,
        })
        return addVersion(tab, draft, parent, {
          hops,
          outcome: "failed",
          reason: answer.reason,
          sent: { at_least: least ?? 0, at_most: mostSent ?? 0, total },
        })
      }
      received.push(charsOf(request))
      const record = addRecord({
        ...place,
        method: start.method,
        request,
        answer,
      })
      if (draft.conversation) frames.set(record.id, framesFor(draft))
      hops.push({
        exchange: record.id,
        url,
        status: answer.status,
        size: answer.body.size,
        duration_ms: answer.duration,
        blocked: null,
      })
      if (answer.location === undefined || hop >= most) break
      const to = new URL(answer.location)
      if (!isInScope(to.host)) {
        hops.push({
          exchange: null,
          url: answer.location,
          status: null,
          size: null,
          duration_ms: null,
          blocked: "No rule includes this host.",
        })
        break
      }
      place = { ...place, host: to.host, path: to.pathname + to.search }
      request = requestOf(start.method, place.path, [`Host: ${to.host}`])
    }
    return addVersion(tab, draft, parent, {
      hops,
      outcome: "answered",
      reason: null,
      sent: all,
    })
  }

  const run = <Result>(
    work: (signal: AbortSignal) => Promise<Result>
  ): Run<Result> => {
    const stopping = new AbortController()
    return { done: work(stopping.signal), cancel: () => stopping.abort() }
  }

  for (const { tab, draft } of SAMPLES) addTab(draft, tab)
  const first = drafts.get(labTab(1))
  if (first && startCount > 0) {
    for (let number = 1; number <= startCount; number += 1) {
      const path = `/v1/orders/${number}`
      const request = requestOf("GET", path, [HOST])
      const answer = answerFor("GET", path, "", number)
      const { id } = addRecord({
        method: "GET",
        scheme: "https",
        host: "api.shop.test",
        port: 443,
        path,
        request,
        answer,
      })
      // Now and then somebody went back and tried another way.
      const back = number > 60 && number % 50 === 0 ? number - 31 : number - 1
      addVersion(
        labTab(1),
        draftOf(request),
        back === 0 ? null : `rvr_1_${back}`,
        {
          hops: [
            {
              exchange: id,
              url: addressOf(`api.shop.test${path}`),
              status: "status" in answer ? answer.status : null,
              size: "body" in answer ? answer.body.size : null,
              duration_ms: "duration" in answer ? answer.duration : null,
              blocked: null,
            },
          ],
          outcome: "answered",
          reason: null,
          sent: {
            at_least: request.length,
            at_most: request.length,
            total: request.length,
          },
        }
      )
    }
    drafts.set(labTab(1), { ...first, base: `rvr_1_${startCount}` })
  }

  const headsOf = ({ request, answer }: LabRecord) => {
    const end = readRequest(request, "http1", false)
    const text = charsOf(request)
    const found = /\r?\n\r?\n/.exec(text)
    const at =
      "request" in end
        ? end.request.bodyStart
        : found
          ? found.index + found[0].length
          : request.length
    return {
      request: { head: request.slice(0, at), body: bodyOf(request.slice(at)) },
      response:
        answer && "status" in answer
          ? {
              head: bytesOf(
                `${[statusLine(answer.status), ...answer.fields, `Content-Length: ${answer.body.size}`].join("\r\n")}\r\n\r\n`
              ),
              body: answer.body,
            }
          : null,
    }
  }

  const rowOfRecord = (record: LabRecord): TrafficRow => {
    const { answer, path } = record
    const [plain = path, query = null] = path.split("?", 2)
    const response = answer && "status" in answer ? answer : null
    return {
      id: record.id,
      started: record.at,
      changed: 0,
      actor: { kind: "user", name: null },
      duration_ms: response?.duration ?? null,
      port: record.port,
      status: response?.status ?? null,
      request_size: headsOf(record).request.body.size,
      response_size: response?.body.size ?? null,
      has_credentials: false,
      color: null,
      tags: [],
      notes: 0,
      context: { number: null, source: null, identity: null, in_scope: true },
      traffic: {
        untrusted_content: {
          scheme: record.scheme,
          host: record.host,
          method: record.method,
          path: plain,
          query,
          request_type: null,
          response_type: null,
          redirect: response?.location ?? null,
          title: null,
          grpc_method: null,
        },
      },
    }
  }

  const readOwn = async (
    record: LabRecord,
    signal: AbortSignal
  ): Promise<TrafficGetOutput> => {
    await turn(signal)
    const { request, response } = headsOf(record)
    const messageOf = ({
      head,
      body,
    }: {
      head: Uint8Array
      body: LabBody
    }) => ({
      head: { untrusted_content: encode(head) },
      body_size: body.size,
      wire_size: body.size + head.length,
      completeness: "complete" as const,
    })
    return {
      row: rowOfRecord(record),
      request: messageOf(request),
      response: response && messageOf(response),
      sent: null,
      delivered: null,
      notes: [],
      evidence: (pins.get(record.id) ?? []).map(({ id, note }) => ({
        id,
        note,
        created: START,
        actor: { kind: "user", name: null },
      })),
      body: null,
    }
  }

  const detailsOf = ({ host, answer }: LabRecord): ExchangeDetails => {
    const end = answer && "duration" in answer ? answer.duration : null
    return {
      protocol: "http/1.1",
      ip: "192.0.2.10",
      timings: {
        reused: false,
        connected: 5,
        secured: 12,
        first_sent: 13,
        last_sent: 14,
        first_received: end === null ? null : end - 2,
        finished: end,
      },
      is_encrypted: true,
      tls: {
        version: "1.3",
        cipher: "TLS13_AES_128_GCM_SHA256",
        key_exchange: "X25519",
        protocol: "http/1.1",
        sent_name: true,
        subject: host,
        issuer: "Shop Test CA",
        valid_until: START + 86_400_000 * 30,
        problems: [],
      },
      redirects: [],
      outcome: end === null ? "failed" : "complete",
      failure: null,
      interim: [],
      trailers: [],
      outside: null,
      initiator: { process: null, device: null, referrer: null },
    }
  }

  const pinOwn = (
    id: ExchangeId,
    note: string
  ): Recorded<EvidencePinOutput> => {
    const evidence = `evi_replay${next()}` as const
    const action: RecordedActionId = `act_replay${next()}`
    const redo = () =>
      void pins.set(id, [...(pins.get(id) ?? []), { id: evidence, note }])
    const undo = () =>
      void pins.set(
        id,
        (pins.get(id) ?? []).filter((one) => one.id !== evidence)
      )
    redo()
    pinActions.set(action, { undo, redo })
    return { action, evidence }
  }

  const replay: MemoryReplay = {
    limits: {
      message: 16_777_216,
      protocols: ["http1", "http2"],
      orders: ["sequence", "parallel", "one_connection"],
      conversations,
      redirects: 10,
    },
    approvals,
    received,
    fail: (call, reason) => faults.set(call, reason),
    interfere: (id, message) => {
      const { draft, revision, base } = draftFor(id)
      drafts.set(id, {
        draft: { ...draft, message: bytesOf(message) },
        revision: revision + 1,
        base,
      })
    },
    sendElsewhere: async (id) => {
      const { draft, base } = draftFor(id)
      await exchange(
        id,
        draft,
        base,
        () => undefined,
        new AbortController().signal
      )
      tell(id)
    },
    stored: (id) => {
      const { draft } = draftFor(id)
      return { draft, message: charsOf(draft.message) }
    },

    load: async (signal) => {
      await turn(signal, "load")
      return list()
    },
    setActive: async (id) => {
      await turn()
      active = id
    },
    createTab: async (origin, group) => {
      await turn()
      if (origin.kind === "tab") {
        const { draft } = draftFor(origin.id)
        const { name, color, ignored } = tabOf(origin.id)
        const tab = addTab(draft, { group, name, color, ignored })
        putTab(tab, tabs[tabs.indexOf(tabOf(origin.id)) + 1]?.id ?? null)
        return tab
      }
      if (origin.kind === "blank") {
        return addTab(draftOf(requestOf("GET", "/", [HOST])), { group })
      }
      const signal = new AbortController().signal
      const { row, request } = await traffic.get(origin.id, signal)
      if (!request) throw new Error("This request was not stored.")
      const body = await source.read(
        origin.id,
        {
          side: "request",
          decoded: false,
          offset: 0,
          length: MAX_PART_BYTES,
        },
        signal
      )
      const message = joinBytes([
        readBytes(request.head.untrusted_content),
        readBytes(body.content.untrusted_content),
      ])
      const { scheme, host } = row.traffic.untrusted_content
      return addTab(
        draftOf(quoted(message), {
          target: {
            scheme: scheme === "http" ? "http" : "https",
            host: host ?? "",
            port: row.port ?? 443,
          },
        }),
        { group }
      )
    },
    changeTab: async (id, change) => {
      await turn()
      const tab = { ...tabOf(id), ...change }
      tabs = tabs.map((old) => (old.id === id ? tab : old))
      return tab
    },
    moveTab: async (id, group, before) => {
      await turn()
      putTab({ ...tabOf(id), group }, before)
      return list()
    },
    closeTab: async (id) => {
      await turn()
      const tab = tabOf(id)
      const before = tabs[tabs.indexOf(tab) + 1]?.id ?? null
      closed.set(id, { tab, before })
      tabs = tabs.filter((one) => one !== tab)
    },
    reopenTab: async (id) => {
      await turn()
      const old = closed.get(id)
      if (!old) throw new Error("This request is not closed.")
      closed.delete(id)
      const hasGroup = groups.some((group) => group.id === old.tab.group)
      putTab({ ...old.tab, group: hasGroup ? old.tab.group : null }, old.before)
      return list()
    },
    createGroup: async (name, color) => {
      await turn()
      const group: Group = { id: `rgr_${next()}`, name, color }
      groups = [...groups, group]
      return group
    },
    changeGroup: async (id, change) => {
      await turn()
      const old = groups.find((group) => group.id === id)
      if (!old) throw new Error("This group no longer exists.")
      const group = { ...old, ...change }
      groups = groups.map((one) => (one === old ? group : one))
      return group
    },
    removeGroup: async (id) => {
      await turn()
      groups = groups.filter((group) => group.id !== id)
      tabs = tabs.map((tab) =>
        tab.group === id ? { ...tab, group: null } : tab
      )
      return list()
    },

    readDraft: async (id, signal) => {
      await turn(signal, "draft")
      return draftFor(id)
    },
    saveDraft: async (id, draft, base, after) => {
      await turn(undefined, "save")
      const { revision } = draftFor(id)
      if (revision !== after) throw new DraftConflict("Another draft is newer.")
      drafts.set(id, { draft, base, revision: revision + 1 })
      const tab = { ...tabOf(id), ...startOf(draft) }
      tabs = tabs.map((old) => (old.id === id ? tab : old))
      return { tab, revision: revision + 1 }
    },
    check: async (draft, signal) => {
      await turn(signal, "check")
      return checkDraft(draft)
    },
    send: (id, draft, parent, hear) =>
      run(async (signal) => {
        await turn(undefined, "send")
        const { decision } = refuseIfNeeded(draft)
        if (decision.verdict === "asks") {
          const { method, path } = startOf(draft)
          await askFirst(`Send ${method} ${path}`, hear, signal)
        }
        return exchange(id, draft, parent, hear, signal)
      }),
    versions: async (id, cursor, signal) => {
      await turn(signal, "versions")
      const all = versions.get(id) ?? []
      const from = Number(cursor ?? 0)
      const page = all.slice(from, from + PAGE)
      const used = new Set(page.map(({ version }) => version.branch))
      return {
        versions: page.map(({ version }) => version),
        branches: [...branches.values()]
          .filter((branch) => used.has(branch.id))
          .map(({ id: branch, name }) => ({ id: branch, name })),
        next_cursor: from + PAGE < all.length ? String(from + PAGE) : null,
      }
    },
    readVersion: async (id, signal) => {
      await turn(signal)
      const stored = byId.get(id)
      if (!stored) throw new Error("This version does not exist.")
      return stored.draft
    },
    nameVersion: async (id, name) => {
      await turn()
      const stored = byId.get(id)
      if (!stored) throw new Error("This version does not exist.")
      stored.version = { ...stored.version, name }
      return stored.version
    },
    nameBranch: async (id, name) => {
      await turn()
      const old = branches.get(id)
      if (!old) throw new Error("This branch does not exist.")
      branches.set(id, { ...old, name })
      return { id, name }
    },
    frames: async (id, cursor, signal) => {
      await turn(signal)
      const all = frames.get(id) ?? []
      const from = Number(cursor ?? 0)
      const page = all.slice(from, from + PAGE)
      return {
        frames: page,
        next_cursor: from + PAGE < all.length ? String(from + PAGE) : null,
      }
    },

    checkGroup: async ({ tabs: ids }, signal) => {
      await turn(signal)
      const items = ids.map((id) => {
        const { draft } = draftFor(id)
        const { decision, variables } = checkDraft(draft)
        const missing = variables.filter(({ state }) => state !== "ready")
        return {
          tab: id,
          decision,
          missing: missing.map(({ text }) => text),
          requests: decision.requests,
          most:
            decision.requests +
            (draft.redirects.follow ? draft.redirects.most : 0),
        }
      })
      const sum = (part: "requests" | "most") =>
        items.reduce((total, item) => total + item[part], 0)
      return {
        items: items.map(({ tab, decision, missing, requests }) => ({
          tab,
          decision,
          missing,
          requests,
        })),
        requests: sum("requests"),
        most_requests: sum("most"),
      }
    },
    sendGroup: ({ tabs: ids, order }, hear) =>
      run(async (signal) => {
        await turn(undefined, "send")
        const checks = ids.map((id) => refuseIfNeeded(draftFor(id).draft))
        if (checks.some(({ decision }) => decision.verdict === "asks")) {
          await askFirst(`Send ${ids.length} requests`, hear, signal)
        }
        const one = async (id: TabId): Promise<GroupResult> => {
          let result: GroupResult
          if (signal.aborted) {
            result = {
              tab: id,
              version: null,
              refused: "The group was stopped.",
            }
          } else {
            const { draft, base, revision } = draftFor(id)
            const { version } = await exchange(id, draft, base, hear, signal)
            drafts.set(id, { draft, base: version.id, revision })
            result = { tab: id, version, refused: null }
          }
          hear({ kind: "result", result })
          return result
        }
        if (order === "parallel") return Promise.all(ids.map(one))
        const results: GroupResult[] = []
        for (const id of ids) results.push(await one(id))
        return results
      }),

    identities: async (signal) => {
      await turn(signal)
      return [
        { id: "ide_buyer", name: "Buyer A", state: "ready" },
        { id: "ide_admin", name: "Admin", state: "expired" },
      ]
    },
    variables: async (signal) => {
      await turn(signal)
      return VARIABLES
    },
    watch: (hear) => {
      listeners.add(hear)
      return () => listeners.delete(hear)
    },
  }

  /** Nobody changes these messages on the way, so there is only one version of each. */
  const messageOn = (record: LabRecord, side: SideInput) => {
    const { request, response } = headsOf(record)
    if (side === "request") return request
    return side === "response" ? response : null
  }

  const source: TrafficSource = {
    ...traffic,
    get: (id, signal) => {
      const record = recordOf(id)
      return record ? readOwn(record, signal) : traffic.get(id, signal)
    },
    read: async (id, part, signal) => {
      const record = recordOf(id)
      if (!record) return traffic.read(id, part, signal)
      await turn(signal)
      const body = messageOn(record, part.side)?.body ?? bodyOf("")
      const size = Math.min(
        part.length ?? MAX_PART_BYTES,
        MAX_PART_BYTES,
        Math.max(0, body.size - part.offset)
      )
      return {
        offset: part.offset,
        length: size,
        more: part.offset + size < body.size,
        damaged: false,
        content: { untrusted_content: encode(body.read(part.offset, size)) },
      }
    },
    details: async (id, signal) => {
      const record = recordOf(id)
      if (!record) return traffic.details(id, signal)
      await turn(signal)
      return detailsOf(record)
    },
    find: async (request, signal) => {
      const record = recordOf(request.id)
      if (!record) return traffic.find(request, signal)
      await turn(signal)
      const message = messageOn(record, request.side)
      return findIn(
        message?.head ?? new Uint8Array(),
        message?.body ?? bodyOf(""),
        request,
        signal
      )
    },
    pin: async (input) => {
      if (!recordOf(input.exchange)) return traffic.pin(input)
      await turn()
      return pinOwn(input.exchange, input.note ?? "")
    },
    undo: async (action) => {
      const own = pinActions.get(action)
      if (own) own.undo()
      else await traffic.undo(action)
    },
    redo: async (action) => {
      const own = pinActions.get(action)
      if (own) own.redo()
      else await traffic.redo(action)
    },
  }
  return { replay, traffic: source }
}
