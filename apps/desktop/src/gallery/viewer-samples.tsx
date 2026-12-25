/** Samples of the table and the message viewer, which need data of their own. */
import * as React from "react"
import { MessageViewer } from "@rawbyte/ui/components/message-viewer"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { VirtualTable } from "@rawbyte/ui/components/virtual-table"

import { bytesOf } from "@/traffic/format/bytes"

const HOSTILE = "/\u202Egpj.exe\x1b[31m\u200B<img src=x onerror=alert(1)>"

const HEAD = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n"
const MESSAGE = {
  bytes: bytesOf(`${HEAD}{\n  "name": "${HOSTILE}",\n  "price": 9.5\n}\n`),
  headLength: HEAD.length,
  charset: "utf-8",
} as const
const MATCHES = [{ offset: HEAD.length + 5, length: 4 }]

const COLUMNS = [
  { id: "number", label: "#", width: 90, isNumber: true, priority: 1 },
  { id: "path", label: "Path", width: 200, grows: true, priority: 1 },
]

/** The message viewer with text above hex. */
export function ViewerSample() {
  return (
    <div className="grid h-96 w-full grid-rows-2 border">
      <MessageViewer
        label="Text"
        message={MESSAGE}
        syntax="json"
        matches={MATCHES}
        currentMatch={0}
        showHidden
      />
      <MessageViewer label="Hex" message={MESSAGE} mode="hex" />
    </div>
  )
}

/** A table with a million rows. */
export function TableSample() {
  const [active, setActive] = React.useState(1)
  return (
    <div className="h-80 w-full border">
      <VirtualTable<number>
        label="Requests"
        headerHint="Enter sorts."
        columns={COLUMNS}
        rowCount={1_000_000}
        rowHeight={28}
        rowAt={(index) => index}
        renderCell={(row, column) =>
          column === "number" ? row + 1 : `/orders/${row + 1}`
        }
        isSelected={(row) => row === active}
        activeIndex={active}
        onChoose={setActive}
      />
    </div>
  )
}

/** Text that tries to change how it looks. */
export function TextSample() {
  return (
    <p className="text-xs/5">
      <UntrustedText text={HOSTILE} />
    </p>
  )
}
