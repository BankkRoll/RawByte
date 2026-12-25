/** A file or a folder. */
export type FileNode = {
  name: string
  path: string
  note: string | undefined
  /** Null for a file. */
  children: FileNode[] | null
}

/** Deeper paths stay together in one name, so that a hostile path cannot nest without end. */
const MAX_DEPTH = 8

/**
 * Sorts paths into folders. A folder with only one folder in it is joined with it.
 *
 * @example fileTreeOf([{ path: "src/a/b.ts" }]) // one folder "src/a" with "b.ts"
 */
export function fileTreeOf(
  files: readonly { path: string; note?: string | undefined }[]
): FileNode[] {
  const root: FileNode[] = []
  const folders = new Map<string, FileNode[]>([["", root]])
  for (const { path, note } of files) {
    const parts = path.split("/")
    const depth = Math.min(parts.length - 1, MAX_DEPTH)
    let siblings = root
    for (let count = 1; count <= depth; count += 1) {
      const folder = parts.slice(0, count).join("/")
      let children = folders.get(folder)
      if (!children) {
        children = []
        folders.set(folder, children)
        siblings.push({
          name: parts[count - 1] ?? "",
          path: folder,
          note: undefined,
          children,
        })
      }
      siblings = children
    }
    const name = parts.slice(depth).join("/")
    siblings.push({ name, path, note, children: null })
  }
  return root.map(joined)
}

function joined(node: FileNode): FileNode {
  if (node.children === null) return node
  const children = node.children.map(joined)
  const only = children.length === 1 ? children[0] : undefined
  if (only?.children) return { ...only, name: `${node.name}/${only.name}` }
  return { ...node, children }
}
