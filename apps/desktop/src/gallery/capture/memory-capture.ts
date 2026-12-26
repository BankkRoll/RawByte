/** A proxy that lives in memory, for the lab and the browser suite. It opens no connection. */
import { ApprovalError } from "@/approval/source"
import type {
  CaptureSettings,
  CaptureSource,
  Decided,
  ItemOutput,
  ProxyOutput,
  PublicAuthority,
  RunId,
} from "@/capture/source"
import { isLetGo, NOTHING_HELD } from "@/capture/store"
import { bytesOf, textOf } from "@/traffic/format/bytes"

import { createMemoryApprovals } from "../approval/memory-approvals"
import { captureApproval } from "../approval/samples"
import { type SampleItem, WAITING } from "./samples"

const PATIENCE = 60_000
const FREE_PORT = 8_080

type Call =
  | "state"
  | "start"
  | "stop"
  | "set"
  | "item"
  | "decide"
  | "authority"
  | "stopAll"

/** The source with controls for tests. */
export type MemoryCapture = CaptureSource & {
  /** Every decision, in order, with the text that was sent in place of the old one. */
  readonly decisions: string[]
  /** Lets an item arrive, by the name of its sample. */
  arrive: (name: keyof typeof WAITING) => void
  /** Ends an item as when the browser gives up. */
  leave: (item: number) => void
  /** Adds a failed connection. */
  fail: (host: string, evidence: string) => void
  /** The call that fails until this is null again. */
  fault: Call | null
  /** Items that somebody else decides just before the next decision arrives. */
  isLate: boolean
}

/**
 * Creates the source.
 *
 * @param options.isRunning Whether the proxy runs at the start.
 */
export function createMemoryCapture({
  isRunning = false,
}: {
  isRunning?: boolean
}): MemoryCapture {
  const listeners = new Set<() => void>()
  const samples = new Map<number, SampleItem>()
  let items: ItemOutput[] = []
  let proxy: ProxyOutput | null = null
  let isStopped = false
  let authority: PublicAuthority | null = null
  let settings: CaptureSettings = {
    pass_through: [],
    port: 0,
    records_outside: false,
  }
  let last = 0
  let runs = 0
  let questions = 0
  let settle: ((isAllowed: boolean) => void) | null = null

  const approvals = createMemoryApprovals((_, { choice }) =>
    settle?.(choice !== "deny")
  )
  const tell = () => listeners.forEach((hear) => hear())
  const check = async (call: Call) => {
    await Promise.resolve()
    if (memory.fault === call) throw new Error(`The lab fails at ${call}.`)
  }
  const createAuthority = (digit: string): PublicAuthority => ({
    name: "Rawbyte CA of this computer",
    fingerprint: Array.from({ length: 32 }, () => `${digit}7`).join(":"),
    valid_until: Date.UTC(2031, 0, 15),
    certificate:
      "-----BEGIN CERTIFICATE-----\nbWFkZSB1cA==\n-----END CERTIFICATE-----\n",
  })
  const run = (port: number) => {
    runs += 1
    authority ??= createAuthority("A")
    settings = { ...settings, port }
    proxy = {
      run: `run_lab${runs}`,
      address: `127.0.0.1:${port}`,
      switches: NOTHING_HELD,
      skip_hosts: [],
      waiting: 0,
      troubles: [],
    }
  }
  const end = () => {
    proxy = null
    items = []
  }
  const ask = async (
    sentence: string,
    allow: string,
    onAsked: (id: `apr_${string}`) => void
  ) => {
    questions += 1
    const sample = captureApproval(questions, sentence, allow)
    approvals.add(sample)
    const isAllowed = await new Promise<boolean>((resolve) => {
      settle = resolve
      onAsked(sample.approval.id)
    })
    if (!isAllowed) throw new ApprovalError("denied", "You said no.")
  }
  const decide = async (
    from: RunId,
    numbers: readonly number[],
    word: string
  ): Promise<Decided> => {
    await check("decide")
    if (memory.isLate) {
      memory.isLate = false
      items = items.filter(({ item }) => !numbers.includes(item))
    }
    if (proxy?.run !== from) throw new Error("This item no longer waits.")
    const found = items.filter(({ item }) => numbers.includes(item))
    items = items.filter(({ item }) => !numbers.includes(item))
    for (const { item } of found) memory.decisions.push(`${word} ${item}`)
    tell()
    return { decided: found.length, gone: numbers.length - found.length }
  }
  const replace = (
    from: RunId,
    item: number,
    bytes: Uint8Array,
    word: string
  ) =>
    decide(from, [item], word).then((done) => {
      if (done.decided > 0) memory.decisions.push(textOf(bytes))
      return done
    })

  const memory: MemoryCapture = {
    approvals,
    decisions: [],
    fault: null,
    isLate: false,
    arrive: (name) => {
      const sample = WAITING[name]
      if (!sample) throw new Error(`no sample ${name}`)
      last += 1
      samples.set(last, sample)
      const { kind, host, method, path, status, content, patience } = sample
      items = [
        ...items,
        {
          item: last,
          kind,
          since: Date.now(),
          client_leaves: Date.now() + (patience ?? PATIENCE),
          size: content.length,
          exchange: null,
          traffic: {
            untrusted_content: {
              scheme: "https",
              host,
              port: 443,
              method: method ?? null,
              path: path ?? null,
              status: status ?? null,
            },
          },
        },
      ]
      tell()
    },
    leave: (gone) => {
      items = items.filter(({ item }) => item !== gone)
      tell()
    },
    fail: (host, evidence) => {
      if (!proxy) return
      const trouble = {
        time: Date.now(),
        problem: "The browser does not trust the certificate of Rawbyte.",
        next: "Import the certificate, or do not capture this host.",
        traffic: { untrusted_content: { host, evidence } },
      }
      proxy = { ...proxy, troubles: [trouble, ...proxy.troubles] }
      tell()
    },

    state: async () => {
      await check("state")
      return {
        proxy: proxy && { ...proxy, waiting: items.length },
        settings,
        isStopped,
      }
    },
    items: () =>
      Promise.resolve({
        items: [...items],
        run: proxy?.run ?? null,
        total: items.length,
      }),
    item: async (_, item) => {
      await check("item")
      const sample = samples.get(item)
      if (!sample) throw new Error("This item no longer waits.")
      const { content } = sample
      return {
        bytes: typeof content === "string" ? bytesOf(content) : content,
        isEditable: sample.isEditable ?? true,
        isHttp2: sample.isHttp2 ?? false,
      }
    },
    start: async (port) => {
      await check("start")
      const isOther = port === null && settings.port === 1
      run(port ?? (isOther ? FREE_PORT : settings.port || FREE_PORT))
      tell()
      return isOther
        ? ["The port of the last time is used by another program."]
        : []
    },
    stop: async () => {
      await check("stop")
      end()
      tell()
    },
    set: async (next) => {
      await check("set")
      const wrong = next.pass_through.find((host) => /\s/.test(host))
      if (wrong !== undefined) throw new Error(`"${wrong}" is no host.`)
      settings = { ...settings, ...next }
      tell()
    },
    hold: async (switches, whenOff, skipHosts) => {
      await check("decide")
      if (!proxy) throw new Error("The capture does not run.")
      const leaving = items.filter((item) => isLetGo(item, switches))
      if (leaving.length > 0 && whenOff === null) {
        throw new Error("Some items still wait.")
      }
      for (const { item } of leaving) {
        memory.decisions.push(`${whenOff ?? "forward"} ${item}`)
      }
      items = items.filter((item) => !leaving.includes(item))
      proxy = {
        ...proxy,
        switches,
        ...(skipHosts && { skip_hosts: [...skipHosts] }),
      }
      tell()
    },
    forward: (from, numbers) => decide(from, numbers, "forward"),
    drop: (from, numbers) => decide(from, numbers, "drop"),
    edit: (from, item, bytes) => replace(from, item, bytes, "edit"),
    answer: (from, item, bytes) => replace(from, item, bytes, "answer"),
    authority: async () => {
      await check("authority")
      return authority
    },
    replaceAuthority: async (onAsked) => {
      await ask("Replace the certificate authority", "Replace it", onAsked)
      authority = createAuthority("B")
      return authority
    },
    stopAll: async () => {
      await check("stopAll")
      const closed = proxy ? 2 : 0
      end()
      isStopped = true
      tell()
      return { closed }
    },
    resumeAll: async (onAsked) => {
      await ask("Allow target traffic again", "Resume", onAsked)
      isStopped = false
      tell()
    },
    watch: (hear) => {
      listeners.add(hear)
      return () => listeners.delete(hear)
    },
  }
  if (isRunning) run(FREE_PORT)
  return memory
}
