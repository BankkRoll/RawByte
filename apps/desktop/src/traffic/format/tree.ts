/** Turns a structured body into rows of a tree. */
import { textOf } from "./bytes.ts"
import { decodeField, formFields } from "./form.ts"
import { JsonScanner } from "./json-scanner.ts"
import { markupParts, trimmed } from "./markup.ts"

/** One row of a tree. Its strings come from the target. */
export type TreeNode = {
  depth: number
  kind: "object" | "array" | "element" | "string" | "number" | "word" | "text"
  name: string | null
  value: string | null
  /** Number of direct children. */
  size: number
  /** Index of the first node after this one and everything inside it. */
  end: number
}

/** A whole tree in reading order. */
export type Tree = {
  nodes: readonly TreeNode[]
  /** Whether the body has more than the tree shows. */
  isCut: boolean
  /** Whether the body stops fitting its format somewhere. */
  isBroken: boolean
}

/** Most rows of one tree. */
export const MAX_NODES = 100_000
/** Longest name or value of a row, in bytes. */
const LONGEST_VALUE = 400
const NODES_PER_STEP = 200

const OBJECT = 0x7b

/** Builds rows while keeping track of what is open. */
class TreeBuilder {
  readonly nodes: TreeNode[] = []
  readonly #open: TreeNode[] = []

  get depth(): number {
    return this.#open.length
  }

  get isFull(): boolean {
    return this.nodes.length >= MAX_NODES
  }

  add(kind: TreeNode["kind"], name: string | null, value: string | null) {
    const parent = this.#open.at(-1)
    if (parent) parent.size += 1
    const node = {
      depth: this.#open.length,
      kind,
      name,
      value,
      size: 0,
      end: this.nodes.length + 1,
    }
    this.nodes.push(node)
    return node
  }

  open(kind: TreeNode["kind"], name: string | null, value: string | null) {
    this.#open.push(this.add(kind, name, value))
  }

  close() {
    const node = this.#open.pop()
    if (node) node.end = this.nodes.length
  }

  /** Name of the element that is open now. */
  get current(): string | null {
    return this.#open.at(-1)?.name ?? null
  }

  finish(isCut: boolean, isBroken: boolean): Tree {
    while (this.#open.length > 0) this.close()
    return { nodes: this.nodes, isCut, isBroken }
  }
}

function shorten(bytes: Uint8Array, start: number, end: number): string {
  const text = textOf(
    bytes.subarray(start, Math.min(end, start + LONGEST_VALUE))
  )
  return end - start > LONGEST_VALUE ? `${text}\u2026` : text
}

/** Builds the tree of a JSON body. Names and values keep their exact spelling, with escapes. */
export function* jsonTree(bytes: Uint8Array): Generator<undefined, Tree> {
  const scanner = new JsonScanner(bytes)
  const tree = new TreeBuilder()
  const kinds: number[] = []
  let name: string | null = null
  let expectsName = false
  for (let count = 1; ; count += 1) {
    if (count % NODES_PER_STEP === 0) yield
    if (tree.isFull) return tree.finish(true, false)
    const token = scanner.next()
    const { start, end } = scanner
    switch (token) {
      case "end":
        return tree.finish(false, kinds.length > 0)
      case "broken":
        return tree.finish(false, true)
      case "open": {
        const isObject = bytes[start] === OBJECT
        tree.open(isObject ? "object" : "array", name, null)
        kinds.push(bytes[start] ?? 0)
        name = null
        expectsName = isObject
        break
      }
      case "close":
        if (kinds.pop() === undefined) return tree.finish(false, true)
        tree.close()
        name = null
        expectsName = false
        break
      case "comma":
        name = null
        expectsName = kinds.at(-1) === OBJECT
        break
      case "colon":
        expectsName = false
        break
      case "string":
        if (expectsName) name = shorten(bytes, start + 1, end - 1)
        else tree.add("string", name, shorten(bytes, start, end))
        break
      case "number":
        tree.add("number", name, shorten(bytes, start, end))
        break
      case "literal":
        tree.add("word", name, shorten(bytes, start, end))
        break
    }
  }
}

/** Builds the tree of an HTML or XML body. Tags that do not match are closed where they fit. */
export function* markupTree(bytes: Uint8Array): Generator<undefined, Tree> {
  const tree = new TreeBuilder()
  let count = 0
  for (const part of markupParts(bytes)) {
    count += 1
    if (count % NODES_PER_STEP === 0) yield
    if (tree.isFull) return tree.finish(true, false)
    const { kind, name } = part
    if (kind === "close") {
      // Searching further up for a match would cost more with every level that a target opens.
      if (tree.current === name) tree.close()
      continue
    }
    if (kind === "open" || kind === "empty") {
      const nameEnd = part.start + 1 + name.length
      const close = part.end - (bytes[part.end - 2] === 0x2f ? 2 : 1)
      const [from, to] = trimmed(bytes, nameEnd, Math.max(nameEnd, close))
      const value = from < to ? shorten(bytes, from, to) : null
      if (kind === "open") tree.open("element", name, value)
      else tree.add("element", name, value)
      continue
    }
    const [from, to] = trimmed(bytes, part.start, part.end)
    if (from < to) tree.add("text", null, shorten(bytes, from, to))
  }
  return tree.finish(false, false)
}

/** Builds the rows of a form, with percent encoding undone. */
export function* formTree(bytes: Uint8Array): Generator<undefined, Tree> {
  const tree = new TreeBuilder()
  for (const { name, value } of formFields(bytes)) {
    if (tree.nodes.length % NODES_PER_STEP === 0) yield
    if (tree.isFull) return tree.finish(true, false)
    const [plainName, plainValue] = [name, value].map((field) =>
      decodeField(field.subarray(0, LONGEST_VALUE * 3))
    ) as [Uint8Array, Uint8Array]
    tree.add(
      "string",
      shorten(plainName, 0, plainName.length),
      shorten(plainValue, 0, plainValue.length)
    )
  }
  return tree.finish(false, false)
}

/** Lists the nodes that are visible while some are collapsed. */
export function visibleNodes(
  tree: Tree,
  collapsed: ReadonlySet<number>
): number[] {
  const visible: number[] = []
  let index = 0
  while (index < tree.nodes.length) {
    visible.push(index)
    index = collapsed.has(index)
      ? (tree.nodes[index]?.end ?? index + 1)
      : index + 1
  }
  return visible
}
