import * as React from "react"
import { CaretRightIcon, FileIcon, FolderIcon } from "@phosphor-icons/react"

import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { type FileNode, fileTreeOf } from "@rawbyte/ui/lib/file-tree"

/**
 * Files of the project's source, by folder.
 *
 * @param props.onOpen Receives the complete path.
 */
export function FileTree({
  label,
  files,
  onOpen,
}: {
  label: string
  files: readonly { path: string; note?: string | undefined }[]
  onOpen: (path: string) => void
}) {
  const nodes = React.useMemo(() => fileTreeOf(files), [files])
  return (
    <nav
      data-slot="file-tree"
      aria-label={label}
      className="max-h-80 min-w-0 overflow-auto border py-1 text-xs/5"
    >
      <Nodes nodes={nodes} onOpen={onOpen} />
    </nav>
  )
}

function Nodes({
  nodes,
  onOpen,
}: {
  nodes: readonly FileNode[]
  onOpen: (path: string) => void
}) {
  return (
    <ul className="min-w-0 in-[ul]:ml-3.5 in-[ul]:border-l">
      {nodes.map((node) => (
        <li key={node.path}>
          {node.children === null ? (
            <button
              type="button"
              className="flex h-6 w-full min-w-0 cursor-pointer items-center gap-1.5 px-2 text-left outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
              onClick={() => onOpen(node.path)}
            >
              <FileIcon
                aria-hidden="true"
                className="size-3.5 shrink-0 text-muted-foreground"
              />
              <span className="min-w-0 flex-1 truncate">
                <UntrustedText text={node.name} hasTitle />
              </span>
              {node.note !== undefined && (
                <span className="text-2xs text-muted-foreground tabular-nums">
                  {node.note}
                </span>
              )}
            </button>
          ) : (
            <details open className="group/folder">
              <summary className="flex h-6 cursor-pointer list-none items-center gap-1.5 px-2 outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset">
                <CaretRightIcon
                  aria-hidden="true"
                  className="size-3 shrink-0 group-open/folder:rotate-90"
                />
                <FolderIcon
                  aria-hidden="true"
                  className="size-3.5 shrink-0 text-muted-foreground"
                />
                <span className="min-w-0 truncate">
                  <UntrustedText text={node.name} hasTitle />
                </span>
              </summary>
              <Nodes nodes={node.children} onOpen={onOpen} />
            </details>
          )}
        </li>
      ))}
    </ul>
  )
}
