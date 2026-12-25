import { toast } from "sonner"

import { t } from "@/messages"

import { copyText } from "../clipboard"
import { formatSize } from "../formats"
import { readBytes, storedDocument } from "../message-document"
import type { TrafficRow, TrafficSource } from "../source"
import { curlCommand, type Shell } from "./shell"
import { urlOf } from "./table"

/** No shell accepts a longer command, so reading more would be useless. */
const MAX_BODY = 1_048_576

const refuse = (description: string) =>
  toast.error(t("traffic.copyFailed"), { description })

/** Copies a request as a command that sends the same bytes, or explains why no command can. */
export async function copyCurl(
  source: TrafficSource,
  row: TrafficRow,
  shell: Shell
): Promise<void> {
  const { signal } = new AbortController()
  try {
    const { request } = await source.get(row.id, signal)
    if (request === null) {
      refuse(t("inspector.noRequest"))
      return
    }
    const stored = storedDocument(source, row.id, "request", request, false)
    const { bytes: body, hasMore } = await stored.readBody(0, MAX_BODY, signal)
    if (hasMore) {
      refuse(t("shell.tooLarge", { size: formatSize(MAX_BODY) }))
      return
    }
    const command = curlCommand(
      {
        id: row.id,
        url: urlOf(row),
        method: row.traffic.untrusted_content.method,
        head: readBytes(request.head.untrusted_content),
        body,
      },
      shell
    )
    if ("problem" in command) refuse(t(`shell.${command.problem}`))
    else await copyText(command.text)
  } catch (error) {
    refuse(error instanceof Error ? error.message : String(error))
  }
}
