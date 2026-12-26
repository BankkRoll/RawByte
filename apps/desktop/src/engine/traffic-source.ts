/**
 * The traffic of one project, read from the engine.
 *
 * - Every call names the project, so an answer can never belong to another one.
 * - A call whose signal is aborted rejects at once. Its late answer reaches nobody, and the engine
 *   stops the work.
 * - Whatever says that something may have changed leads to one call of `hear`. That includes a new
 *   connection and lost events.
 */
import type {
  CommandName,
  Input,
  Notice,
  Part,
  ProjectId,
  TlsOutput,
  TrafficDetailsOutput,
} from "@rawbyte/protocol"

import type {
  ExchangeDetails,
  ExchangeId,
  HeaderColumn,
  TlsDetails,
  TrafficSource,
} from "@/traffic/source"

import type { Caller } from "./project-client"

/** Limits of one `traffic.headers` call. */
const MAX_HEADER_ROWS = 500
const MAX_HEADER_COLUMNS = 8

/** Most matches of one `traffic.find` call. */
const MAX_MATCHES = 10_000

const NO_BYTES: Part = {
  offset: 0,
  length: 0,
  more: false,
  damaged: false,
  content: { untrusted_content: { encoding: "text", text: "" } },
}

/**
 * Connects the Traffic screen to the engine.
 *
 * @param client - Client of the engine that has the project open.
 * @param project - The open project. Create another source when another one is opened.
 * @example
 * const source = createTrafficSource(new Client(desktopBridge), project)
 */
export function createTrafficSource(
  client: Caller,
  project: ProjectId
): TrafficSource {
  const call = <Name extends CommandName>(
    command: Name,
    input: Input<Name>,
    signal?: AbortSignal
  ) => client.call(command, input, { project, signal })

  return {
    async search({ query, sort, cursor, skip, limit }, signal) {
      const { data, next_cursor = null } = await call(
        "traffic.search",
        {
          query,
          sort,
          cursor,
          skip,
          limit,
          // Counting takes up to a quarter of a second, and only the first page needs it.
          count: cursor === null && skip === 0,
        },
        signal
      )
      return {
        rows: data.rows.map(({ context, ...row }) => ({
          ...row,
          context: context.untrusted_content,
        })),
        next_cursor,
        // A lower bound is no total: the table would end too early.
        total: data.total?.is_exact ? data.total.count : null,
        newest_first: data.newest_first,
        indexing: data.indexing,
        unreadable: data.unreadable,
      }
    },

    async get(id, signal) {
      return (await call("traffic.get", { id }, signal)).data
    },

    async read(id, part, signal) {
      const { data } = await call("traffic.get", { id, body: part }, signal)
      return data.body ?? { ...NO_BYTES, offset: part.offset }
    },

    async details(id, signal) {
      return toDetails((await call("traffic.details", { id }, signal)).data)
    },

    async messages(id, after, signal) {
      return (await call("traffic.messages", { id, after }, signal)).data
    },

    async headers(ids, columns, signal) {
      const values: (string | null)[][] = ids.map(() => [])
      for (const { rows, first, names } of parts(ids, columns)) {
        const { data } = await call(
          "traffic.headers",
          { exchanges: rows, columns: names },
          signal
        )
        data.values.untrusted_content.forEach((row, index) => {
          values[first + index]?.push(...row)
        })
      }
      return values
    },

    async find({ limit, ...request }, signal) {
      const { data } = await call(
        "traffic.find",
        { ...request, limit: Math.min(limit, MAX_MATCHES) },
        signal
      )
      // Whatever was not searched may hold more.
      return { matches: data.matches, more: data.more || !data.is_whole }
    },

    async annotate(input) {
      const { data, action } = await call("traffic.annotate", input)
      return { ...data, action }
    },

    async pin(input) {
      const { data, action } = await call("evidence.pin", input)
      return { ...data, action }
    },

    async unpin(input) {
      const { data, action } = await call("evidence.unpin", input)
      return { ...data, action }
    },

    async undo(action) {
      await call("history.undo", { action })
    },

    async redo(action) {
      await call("history.redo", { action })
    },

    async check(text, signal) {
      return (await call("query.check", { text }, signal)).data
    },

    async complete(text, cursor, signal) {
      return (await call("query.complete", { text, cursor }, signal)).data
    },

    watch(hear) {
      let isOver = false
      let stop: (() => void) | undefined
      const end = () => {
        isOver = true
        stop?.()
      }
      client
        .watch((notice) => {
          if (!isOver && concernsTraffic(notice)) hear()
        })
        .then((stopListening) => {
          stop = stopListening
          if (isOver) stopListening()
        })
        // Without notices the screen still works. It then reads again only when asked to.
        .catch(() => undefined)
      return end
    },
  }
}

/** Whether what the screen shows may be out of date. */
function concernsTraffic(notice: Notice): boolean {
  if ("state" in notice) return notice.state.state === "ready"
  if (!("event" in notice)) return false
  const { event } = notice
  return (
    event.kind === "missed" ||
    (event.kind === "changed" && event.topic === "traffic")
  )
}

/** Cuts a table of headers into calls that the engine accepts. */
function* parts(ids: readonly ExchangeId[], columns: readonly HeaderColumn[]) {
  for (let first = 0; first < ids.length; first += MAX_HEADER_ROWS) {
    const rows = ids.slice(first, first + MAX_HEADER_ROWS)
    for (let left = 0; left < columns.length; left += MAX_HEADER_COLUMNS) {
      const names = columns.slice(left, left + MAX_HEADER_COLUMNS)
      yield { rows, first, names }
    }
  }
}

/** Many certificates name no subject. The hosts then say whose it is. */
function toTls({ names, ...tls }: TlsOutput): TlsDetails {
  const hosts = names === null || names.length === 0 ? null : names.join(", ")
  const subject = tls.subject === "" ? null : tls.subject
  return { ...tls, subject: subject ?? hosts }
}

function toDetails(details: TrafficDetailsOutput): ExchangeDetails {
  const { is_encrypted, is_reused, timings } = details
  const text = details.traffic.untrusted_content
  const isTimed = timings !== null || is_reused !== null
  return {
    protocol: text.protocol,
    ip: text.ip,
    is_encrypted,
    timings: isTimed
      ? {
          reused: is_reused,
          connected: timings?.connected ?? null,
          secured: timings?.secured ?? null,
          first_sent: timings?.first_sent ?? null,
          last_sent: timings?.last_sent ?? null,
          first_received: timings?.first_received ?? null,
          finished: timings?.finished ?? null,
        }
      : null,
    tls: text.tls && toTls(text.tls),
    redirects: text.redirects.map((step) => ({ ...step, url: step.url ?? "" })),
    outcome: details.outcome,
    failure: text.failure,
    interim: text.interim,
    trailers: text.trailers,
    outside: text.outside?.reason ?? null,
    initiator: {
      process: text.process,
      device: text.device,
      referrer: text.referrer,
    },
  }
}
