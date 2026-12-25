import * as React from "react"
import { MessageViewer } from "@rawbyte/ui/components/message-viewer"

import { copyBytes } from "@/traffic/clipboard"
import { DocumentView } from "@/traffic/inspector/document-view"
import type { Find } from "@/traffic/inspector/use-find"
import type { MessageDocument } from "@/traffic/message-document"

/** Rows of a preview. */
const MOST_ROWS = 5
const ROW_HEIGHT = 20
const HEX_BYTES = 8
/** Characters that fit into a row of a narrow pane. */
const TEXT_COLUMNS = 40

const NO_HEAD = new Uint8Array()

const NO_FIND: Find = {
  matches: [],
  hasMore: false,
  current: null,
  place: null,
  go: () => undefined,
  error: null,
  isSearching: false,
}

/** Opens bytes that can be read in ranges. */
export function documentOf(
  size: number,
  read: (
    offset: number,
    length: number,
    signal: AbortSignal
  ) => Promise<Uint8Array>
): MessageDocument {
  return {
    head: NO_HEAD,
    bodySize: size,
    readBody: async (offset, length, signal) => ({
      bytes: await read(offset, length, signal),
      hasMore: offset + length < size,
      isDamaged: false,
    }),
  }
}

/** Shows bytes of any size, one part at a time. */
export function BytesView({
  name,
  document,
  label,
  mode,
}: {
  /** Names the bytes. Another name starts at the first part. */
  name: string
  document: MessageDocument
  label: string
  mode: "text" | "hex"
}) {
  return (
    <DocumentView
      key={mode}
      name={name}
      document={document}
      label={label}
      charset="utf-8"
      mode={mode}
      syntax="plain"
      isWrapped
      showHidden={false}
      find={NO_FIND}
    />
  )
}

/** Shows the start of some bytes in a few rows. */
export function BytesPreview({
  bytes,
  label,
  mode,
}: {
  bytes: Uint8Array
  label: string
  mode: "text" | "hex"
}) {
  const message = React.useMemo(
    () => ({ bytes, headLength: 0, charset: "utf-8" as const }),
    [bytes]
  )
  const rows = React.useMemo(() => {
    if (mode === "hex") return Math.ceil(bytes.length / HEX_BYTES)
    const start = bytes.subarray(0, TEXT_COLUMNS * MOST_ROWS)
    const ends = start.reduce((sum, byte) => sum + (byte === 0x0a ? 1 : 0), 0)
    return Math.ceil(start.length / TEXT_COLUMNS) + ends
  }, [bytes, mode])
  return (
    <div
      style={{ height: Math.min(MOST_ROWS, Math.max(1, rows)) * ROW_HEIGHT }}
    >
      <MessageViewer
        label={label}
        message={message}
        mode={mode}
        onCopy={(selected) =>
          void copyBytes(selected, mode === "hex" ? "hex" : "text")
        }
      />
    </div>
  )
}
