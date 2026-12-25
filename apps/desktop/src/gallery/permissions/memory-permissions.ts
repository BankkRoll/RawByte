import type {
  ConnectedClient,
  LatestAnswer,
  PermissionRule,
  PermissionsSource,
} from "@/permissions/source"

const MINUTE = 60_000
const u = (text: string) => ({ untrusted_content: text })

/** Made-up permissions, for the lab and the browser suite. */
export type MemoryPermissions = PermissionsSource & {
  /** Every rule that was ended, or `all`. */
  readonly ended: string[]
  /** Makes the next call fail with this reason. */
  fault: string | null
  /** Tells the page that something has changed. */
  change: () => void
}

/** Creates three rules, two outside tools and a few answers. One of the tools has a hostile name. */
export function createMemoryPermissions(): MemoryPermissions {
  const now = Date.now()
  let rules: PermissionRule[] = [
    {
      id: "apr_a",
      words: "Replay GET requests as Buyer B.",
      holder: u("Rawbyte agent"),
      targets: [u("api.sample.test/v1/orders/"), u("\u202Etset.elpmas")],
      created: now - 9 * MINUTE,
      ends: null,
      uses: 3,
      max_uses: 20,
    },
    {
      id: "apr_b",
      words: "Send read requests in scope.",
      holder: u("<b>Rawbyte</b>\u202E agent"),
      targets: [],
      created: now - 60 * MINUTE,
      ends: now + 3 * 1_440 * MINUTE,
      uses: 41,
      max_uses: 250,
    },
    {
      id: "apr_c",
      words: "Change notes and tags.",
      holder: u("Claude Code"),
      targets: [],
      created: now - 80 * MINUTE,
      ends: null,
      uses: 1,
      max_uses: null,
    },
  ]
  const clients: ConnectedClient[] = [
    {
      id: "cli_1",
      name: u("Claude Code"),
      mode: "ask",
      connected: now - 80 * MINUTE,
    },
    {
      id: "cli_2",
      name: u(`<b>Rawbyte</b>\u202E ${"long-name-".repeat(12)}`),
      mode: "watch",
      connected: now - 3 * 1_440 * MINUTE,
    },
  ]
  const answers: LatestAnswer[] = (
    ["allowed_once", "allowed_kind", "declined", "expired"] as const
  ).map((answer, index) => ({
    id: `act_${index}`,
    time: now - index * 400 * MINUTE,
    requester: u(index === 2 ? "Claude Code\u200B" : "Rawbyte agent"),
    sentence: "Replay GET /v1/orders/1042 as Buyer B",
    answer,
  }))
  const listeners = new Set<() => void>()
  const answerWith = async <Value>(value: () => Value): Promise<Value> => {
    const { fault } = source
    source.fault = null
    if (fault !== null) throw new Error(fault)
    return Promise.resolve(value())
  }
  const change = () => {
    for (const hear of listeners) hear()
  }
  const source: MemoryPermissions = {
    ended: [],
    fault: null,
    change,
    rules: () => answerWith(() => rules),
    endRule: (id) =>
      answerWith(() => {
        source.ended.push(id)
        rules = rules.filter((rule) => rule.id !== id)
      }),
    endAllRules: () =>
      answerWith(() => {
        source.ended.push("all")
        rules = []
      }),
    answers: () => Promise.resolve(answers),
    clients: () => Promise.resolve(clients),
    watch: (changed) => {
      listeners.add(changed)
      return () => listeners.delete(changed)
    },
  }
  return source
}
