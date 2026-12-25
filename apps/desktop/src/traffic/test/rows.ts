import type { TrafficRow } from "../source.ts"

/** Builds a row for a test. */
export function rowWith(
  text: Partial<TrafficRow["traffic"]["untrusted_content"]> = {},
  row: Partial<Omit<TrafficRow, "traffic">> = {}
): TrafficRow {
  return {
    id: "exc_1",
    started: 0,
    changed: 0,
    actor: { kind: "user", name: null },
    duration_ms: 12,
    port: 443,
    status: 200,
    request_size: 0,
    response_size: 10,
    has_credentials: false,
    color: null,
    tags: [],
    notes: 0,
    context: { number: 1, source: "browser", identity: null, in_scope: true },
    ...row,
    traffic: {
      untrusted_content: {
        scheme: "https",
        host: "app.test",
        method: "GET",
        path: "/",
        query: null,
        request_type: null,
        response_type: "text/html",
        redirect: null,
        title: null,
        grpc_method: null,
        ...text,
      },
    },
  }
}
