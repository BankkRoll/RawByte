/**
 * Reads the part of Markdown that models write: paragraphs, headings, lists, quotes, tables, code,
 * emphasis, links and citations.
 *
 * SECURITY: the result is data and never markup. HTML stays text, an image becomes a link, and only
 * `http` and `https` addresses become links at all. The text can come from an attacker, so the work
 * grows in step with its length and nesting is limited.
 */

/** A piece of a line. */
export type Inline =
  | { kind: "text"; text: string }
  | { kind: "code"; text: string }
  | { kind: "strong" | "emphasis" | "strike"; children: Inline[] }
  | { kind: "link"; address: string; children: Inline[]; isImage: boolean }
  /** A reference such as `[^1]`. */
  | { kind: "citation"; mark: string }
  | { kind: "break" }

/** Where the text of a table column stands. */
export type Alignment = "start" | "center" | "end"

/** One item of a list. */
export type ListItem = { isChecked: boolean | null; blocks: Block[] }

/** One block of a text. */
export type Block =
  | { kind: "paragraph"; children: Inline[] }
  | { kind: "heading"; level: number; children: Inline[] }
  /** `isOpen` tells that its end has not arrived yet. */
  | { kind: "code"; language: string; text: string; isOpen: boolean }
  | { kind: "list"; start: number | null; items: ListItem[] }
  | { kind: "quote"; blocks: Block[] }
  | {
      kind: "table"
      columns: Alignment[]
      head: Inline[][]
      rows: Inline[][][]
    }
  | { kind: "rule" }

const MAX_DEPTH = 6
const MAX_COLUMNS = 32
const MAX_ADDRESS = 2_000
/** A longer line is plain text, so that no pattern has to look through it. */
const MAX_MARKED_LINE = 4_000

const FENCE = /^ {0,3}(`{3,}|~{3,})[ \t]*([^`\s]*)[^`]*$/
const HEADING = /^ {0,3}(#{1,6})(?:[ \t]+|$)/
const RULE = /^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/
const QUOTE = /^ {0,3}> ?/
const ITEM = /^( *)([-*+]|\d{1,9}[.)])(?: +|$)/
const DELIMITER_ROW = /^[ \t|:-]+$/
const CHECKBOX = /^\[([ xX])\] /

// -----------------------------------------------------------------------------
// Blocks
// -----------------------------------------------------------------------------

type Placed = { block: Block; line: number }

const indentOf = (line: string) => line.length - line.trimStart().length

const isBlank = (line: string) => line.trim() === ""

const isMarked = (line: string) => line.length <= MAX_MARKED_LINE

const startsBlock = (line: string) =>
  isMarked(line) &&
  (FENCE.test(line) ||
    HEADING.test(line) ||
    RULE.test(line) ||
    QUOTE.test(line) ||
    ITEM.test(line))

function isTableAt(lines: readonly string[], index: number): boolean {
  const head = lines[index] ?? ""
  const row = lines[index + 1] ?? ""
  return (
    head.includes("|") &&
    row.includes("-") &&
    isMarked(head) &&
    isMarked(row) &&
    DELIMITER_ROW.test(row) &&
    cellsOf(row).length === cellsOf(head).length
  )
}

function cellsOf(line: string): string[] {
  const row = line.trim()
  const cells: string[] = []
  let cell = ""
  for (let index = row.startsWith("|") ? 1 : 0; index < row.length; index++) {
    const character = row.charAt(index)
    if (character === "\\" && row.charAt(index + 1) === "|") {
      cell += "|"
      index += 1
    } else if (character === "|") {
      cells.push(cell.trim())
      cell = ""
    } else cell += character
  }
  if (cell.trim() !== "" || !row.endsWith("|")) cells.push(cell.trim())
  return cells.slice(0, MAX_COLUMNS)
}

function alignmentOf(cell: string): Alignment {
  if (!cell.endsWith(":")) return "start"
  return cell.startsWith(":") ? "center" : "end"
}

function readBlocks(
  lines: readonly string[],
  depth: number,
  isOpen: boolean
): Placed[] {
  const blocks: Placed[] = []
  let index = 0
  const lineAt = (at: number) => lines[at] ?? ""

  while (index < lines.length) {
    const line = lineAt(index)
    const first = index
    const add = (block: Block) => blocks.push({ block, line: first })
    if (isBlank(line)) {
      index += 1
      continue
    }
    const canMark = isMarked(line)

    const fence = canMark ? FENCE.exec(line) : null
    if (fence) {
      const mark = fence[1] ?? ""
      const indent = indentOf(line)
      const code: string[] = []
      let isClosed = false
      for (index += 1; index < lines.length && !isClosed; index += 1) {
        const next = lineAt(index)
        const end = next.length < 100 ? next.trim() : ""
        isClosed =
          end.length >= mark.length &&
          end === mark.charAt(0).repeat(end.length) &&
          indentOf(next) < 4
        if (!isClosed) {
          code.push(next.slice(Math.min(indent, indentOf(next))))
        }
      }
      add({
        kind: "code",
        language: (fence[2] ?? "").toLowerCase().slice(0, 40),
        text: code.join("\n"),
        isOpen: !isClosed && isOpen,
      })
      continue
    }

    const heading = canMark ? HEADING.exec(line) : null
    if (heading) {
      const text = line.slice(heading[0].length).trim()
      add({
        kind: "heading",
        level: heading[1]?.length ?? 1,
        children: readInline(text.replace(/[ \t]#{1,6}$/, "")),
      })
      index += 1
      continue
    }

    if (canMark && RULE.test(line)) {
      add({ kind: "rule" })
      index += 1
      continue
    }

    if (depth < MAX_DEPTH && QUOTE.test(line)) {
      const inner: string[] = []
      while (index < lines.length && QUOTE.test(lineAt(index))) {
        inner.push(lineAt(index).replace(QUOTE, ""))
        index += 1
      }
      const isLast = index >= lines.length
      add({
        kind: "quote",
        blocks: readBlocks(inner, depth + 1, isOpen && isLast).map(
          ({ block }) => block
        ),
      })
      continue
    }

    const item = depth < MAX_DEPTH && canMark ? ITEM.exec(line) : null
    if (item) {
      const list = readList(lines, index, item, depth, isOpen)
      add(list.block)
      index = list.next
      continue
    }

    if (isTableAt(lines, index)) {
      const columns = cellsOf(lineAt(index + 1)).map(alignmentOf)
      const row = (text: string) => {
        const cells = cellsOf(text)
        return columns.map((_, column) => readInline(cells[column] ?? ""))
      }
      const head = row(line)
      const rows: Inline[][][] = []
      for (
        index += 2;
        index < lines.length && lineAt(index).includes("|");
        index += 1
      ) {
        rows.push(row(lineAt(index)))
      }
      add({ kind: "table", columns, head, rows })
      continue
    }

    const text = [line.trim()]
    for (
      index += 1;
      index < lines.length &&
      !isBlank(lineAt(index)) &&
      !(depth < MAX_DEPTH && startsBlock(lineAt(index))) &&
      !isTableAt(lines, index);
      index += 1
    ) {
      text.push(lineAt(index).trim())
    }
    const isLast = index >= lines.length
    add({
      kind: "paragraph",
      children: readInline(text.join("\n"), isOpen && isLast),
    })
  }
  return blocks
}

function readList(
  lines: readonly string[],
  from: number,
  first: RegExpExecArray,
  depth: number,
  isOpen: boolean
): { block: Block; next: number } {
  const base = first[1]?.length ?? 0
  const isOrdered = /\d/.test(first[2] ?? "")
  const items: string[][] = []
  let content = 0
  let index = from

  while (index < lines.length) {
    const line = lines[index] ?? ""
    const item = isMarked(line) ? ITEM.exec(line) : null
    const indent = item?.[1]?.length ?? 0
    const current = items.at(-1)
    if (item && (indent < content || !current)) {
      const isSame =
        indent >= base &&
        /\d/.test(item[2] ?? "") === isOrdered &&
        !RULE.test(line)
      if (!isSame) break
      const markWidth = indent + (item[2]?.length ?? 1)
      // Text that starts far to the right is indented code in the item, not a wider item.
      const gap = item[0].length - markWidth
      content = markWidth + (gap > 4 || gap === 0 ? 1 : gap)
      items.push([line.slice(content)])
    } else if (isBlank(line)) {
      let next = index + 1
      while (next < lines.length && isBlank(lines[next] ?? "")) next += 1
      const following = lines[next] ?? ""
      const goesOn =
        next < lines.length &&
        (indentOf(following) >= content ||
          (ITEM.test(following.slice(0, MAX_MARKED_LINE)) &&
            !RULE.test(following)))
      if (!goesOn) {
        index = next
        break
      }
      current?.push("")
      index = next
      continue
    } else if (indentOf(line) >= content) {
      current?.push(line.slice(content))
    } else if (startsBlock(line) || isBlank(current?.at(-1) ?? "")) {
      break
    } else {
      current?.push(line.trim())
    }
    index += 1
  }

  const isLast = index >= lines.length
  return {
    next: index,
    block: {
      kind: "list",
      start: isOrdered ? Number.parseInt(first[2] ?? "1", 10) : null,
      items: items.map((text, place) => {
        const box = CHECKBOX.exec(text[0] ?? "")
        if (box) text[0] = (text[0] ?? "").slice(box[0].length)
        return {
          isChecked: box ? box[1] !== " " : null,
          blocks: readBlocks(
            text,
            depth + 1,
            isOpen && isLast && place === items.length - 1
          ).map(({ block }) => block),
        }
      }),
    },
  }
}

// -----------------------------------------------------------------------------
// Lines
// -----------------------------------------------------------------------------

type Mark = "**" | "__" | "*" | "_" | "~~" | "["

type Frame = { mark: Mark | null; children: Inline[] }

const EMPHASIS = {
  "**": "strong",
  __: "strong",
  "*": "emphasis",
  _: "emphasis",
  "~~": "strike",
} as const

const ESCAPABLE = /[!-/:-@[-`{-~]/
const WORD = /[\p{L}\p{N}]/u
const BARE_ADDRESS = /https?:\/\/[^\s<>"`|\\^{}]{1,2000}/iy
const CITATION = /\[\^([\w-]{1,20})\](?!:)/y

/**
 * Returns an address that may be opened, or null.
 *
 * @example linkAddress("javascript:alert(1)") // null
 */
export function linkAddress(text: string): string | null {
  if (text.length > MAX_ADDRESS || !/^https?:\/\//i.test(text)) return null
  try {
    return new URL(text).href
  } catch {
    return null
  }
}

/**
 * Reads the marks inside a paragraph.
 *
 * At most one frame per mark is open, so each character is handled a fixed number of times.
 *
 * @param isOpen Whether more text is on its way. Marks without an end are then drawn as if it had
 *   come, so that nothing jumps when it does.
 */
export function readInline(text: string, isOpen = false): Inline[] {
  const root: Frame = { mark: null, children: [] }
  const stack: Frame[] = [root]
  const ticks = codeEnds(text)
  let plain = ""
  let index = 0

  const top = () => stack.at(-1) ?? root
  const flush = () => {
    if (plain !== "") top().children.push({ kind: "text", text: plain })
    plain = ""
  }
  const push = (node: Inline) => {
    flush()
    top().children.push(node)
  }
  const open = (mark: Mark) => {
    flush()
    stack.push({ mark, children: [] })
  }
  /** Closes the frames above a place in the stack, whose marks turn out to be plain text. */
  const dropTo = (size: number) => {
    flush()
    while (stack.length > size) {
      const frame = stack.pop()
      if (!frame?.mark) return
      top().children.push({ kind: "text", text: frame.mark })
      for (const child of frame.children) top().children.push(child)
    }
  }
  const placeOf = (mark: Mark) =>
    stack.findIndex((frame) => frame.mark === mark)

  while (index < text.length) {
    const character = text.charAt(index)

    if (character === "\\" && ESCAPABLE.test(text.charAt(index + 1))) {
      plain += text.charAt(index + 1)
      index += 2
      continue
    }

    if (character === "\n") {
      if (plain.endsWith("  ")) push({ kind: "break" })
      else plain += " "
      index += 1
      continue
    }

    if (character === "`") {
      const length = runLength(text, index)
      const end = ticks(length, index + length)
      const code = text.slice(index + length, end ?? undefined)
      if (end !== null || (isOpen && length === 1)) {
        push({ kind: "code", text: trimCode(code.replaceAll("\n", " ")) })
        index = end === null ? text.length : end + length
      } else {
        plain += "`".repeat(length)
        index += length
      }
      continue
    }

    if (character === "<") {
      const lineBreak = /^<br ?\/?>/i.exec(text.slice(index, index + 6))
      if (lineBreak) {
        push({ kind: "break" })
        index += lineBreak[0].length
        continue
      }
    }

    if (character === "h" || character === "H") {
      BARE_ADDRESS.lastIndex = index
      const isStart = index === 0 || !WORD.test(text.charAt(index - 1))
      const found = isStart && placeOf("[") < 0 ? BARE_ADDRESS.exec(text) : null
      const shown = found ? withoutEnding(found[0]) : ""
      const address = linkAddress(shown)
      if (address !== null) {
        push({
          kind: "link",
          address,
          children: [{ kind: "text", text: shown }],
          isImage: false,
        })
        index += shown.length
        continue
      }
    }

    if (character === "[") {
      CITATION.lastIndex = index
      const citation = CITATION.exec(text)
      if (citation) {
        push({ kind: "citation", mark: citation[1] ?? "" })
        index += citation[0].length
        continue
      }
      const place = placeOf("[")
      if (place >= 0) dropTo(place)
      open("[")
      index += 1
      continue
    }

    if (character === "]" && placeOf("[") >= 0) {
      const target = targetAt(text, index + 1)
      const place = placeOf("[")
      if (target) {
        dropTo(place + 1)
        const frame = stack.pop()
        const last = top().children.at(-1)
        const isImage = last?.kind === "text" && last.text.endsWith("!")
        if (isImage) {
          top().children.pop()
          const before = last.text.slice(0, -1)
          if (before !== "") {
            top().children.push({ kind: "text", text: before })
          }
        }
        const children = frame?.children ?? []
        const address = linkAddress(target.address)
        if (address === null) {
          // An address that may not be opened is shown, so that nobody has to guess it.
          for (const child of children) top().children.push(child)
          plain += ` (${target.address})`
        } else {
          top().children.push({ kind: "link", address, children, isImage })
        }
        index = target.end
      } else {
        dropTo(place)
        plain += "]"
        index += 1
      }
      continue
    }

    const mark = markAt(text, index, top().mark)
    if (mark) {
      const before = text.charAt(index - 1)
      const after = text.charAt(index + mark.length)
      const place = placeOf(mark)
      const isInWord = mark.startsWith("_") && WORD.test(after)
      if (place > 0 && before.trim() !== "" && !isInWord) {
        dropTo(place + 1)
        const frame = stack.pop()
        top().children.push({
          kind: EMPHASIS[mark],
          children: frame?.children ?? [],
        })
      } else if (
        place < 0 &&
        after.trim() !== "" &&
        !(mark.startsWith("_") && WORD.test(before))
      ) {
        open(mark)
      } else plain += mark
      index += mark.length
      continue
    }

    plain += character
    index += 1
  }

  if (isOpen) {
    flush()
    while (stack.length > 1) {
      const frame = stack.pop()
      if (!frame?.mark) break
      if (frame.mark === "[") top().children.push(...frame.children)
      else if (frame.children.length > 0) {
        top().children.push({
          kind: EMPHASIS[frame.mark],
          children: frame.children,
        })
      }
    }
  } else dropTo(1)
  return root.children
}

function markAt(
  text: string,
  index: number,
  innermost: Mark | null
): Exclude<Mark, "["> | null {
  const character = text.charAt(index)
  // Three in a row end the inner mark first, as in `**a *b***`.
  const isDouble =
    text.charAt(index + 1) === character &&
    !(innermost === character && text.charAt(index + 2) === character)
  if (character === "*") return isDouble ? "**" : "*"
  if (character === "_") return isDouble ? "__" : "_"
  return character === "~" && isDouble ? "~~" : null
}

function runLength(text: string, from: number): number {
  let end = from
  while (text.charAt(end) === "`") end += 1
  return end - from
}

/** Finds the end of code. Each run of backticks is looked at once, however many have no partner. */
function codeEnds(
  text: string
): (length: number, from: number) => number | null {
  const runs = new Map<number, number[]>()
  for (const { 0: run, index } of text.matchAll(/`+/g)) {
    const places = runs.get(run.length)
    if (places) places.push(index)
    else runs.set(run.length, [index])
  }
  const used = new Map<number, number>()
  return (length, from) => {
    const places = runs.get(length) ?? []
    let next = used.get(length) ?? 0
    while (next < places.length && (places[next] ?? 0) < from) next += 1
    used.set(length, next)
    return places[next] ?? null
  }
}

function trimCode(code: string): string {
  const isPadded =
    code.startsWith(" ") && code.endsWith(" ") && code.trim() !== ""
  return isPadded ? code.slice(1, -1) : code
}

/** Leaves out punctuation that belongs to the sentence and not to the address. */
function withoutEnding(address: string): string {
  let end = address.length
  while (end > 0) {
    const last = address.charAt(end - 1)
    const isLoneBracket = last === ")" && !address.slice(0, end).includes("(")
    if (!isLoneBracket && !/[.,;:!?'*_~\]]/.test(last)) break
    end -= 1
  }
  return address.slice(0, end)
}

/** Reads `(address "title")` after a link text. */
function targetAt(
  text: string,
  from: number
): { address: string; end: number } | null {
  if (text.charAt(from) !== "(") return null
  const limit = Math.min(text.length, from + MAX_ADDRESS)
  let depth = 0
  for (let index = from; index < limit; index += 1) {
    const character = text.charAt(index)
    // PERF: A second link inside the address ends the search, or `](](](` would repeat it.
    if (character === "]" && text.charAt(index + 1) === "(") return null
    if (character === "(") depth += 1
    if (character === ")") depth -= 1
    if (depth > 0) continue
    const inside = text.slice(from + 1, index).trim()
    const address = inside.split(/\s/, 1)[0] ?? ""
    if (address === "") return null
    return { address: address.replace(/^<|>$/g, ""), end: index + 1 }
  }
  return null
}

// -----------------------------------------------------------------------------
// Reading while the text arrives
// -----------------------------------------------------------------------------

/**
 * Reads a text again and again while it grows.
 *
 * Only the end can still change, so only that is read again. All blocks before it stay the same
 * objects, which lets React skip them.
 */
export class MarkdownReader {
  #text = ""
  #isOpen = false
  #blocks: Block[] = []
  /** Number of blocks that nothing can change any more. */
  #settled = 0
  /** Where the block after them begins. */
  #tail = 0

  /**
   * @param text The whole text so far.
   * @param isOpen Whether more is on its way.
   */
  read(text: string, isOpen: boolean): readonly Block[] {
    if (text === this.#text && isOpen === this.#isOpen) return this.#blocks
    const isLonger = text.startsWith(this.#text)
    const kept = isLonger ? this.#blocks.slice(0, this.#settled) : []
    const from = isLonger ? this.#tail : 0
    const lines = text.slice(from).replace(/\r\n?/g, "\n").split("\n")
    const placed = readBlocks(lines, 0, isOpen)
    // The last line may be half there, and a table is known only from its second line. So a block is
    // certain to begin where it does once two more lines have arrived.
    const open = Math.max(
      placed.findLastIndex(({ line }) => line < lines.length - 2),
      0
    )
    this.#blocks = [...kept, ...placed.map(({ block }) => block)]
    this.#text = text
    this.#isOpen = isOpen
    this.#settled = kept.length + open
    this.#tail = from + startOfLine(text, from, placed[open]?.line ?? 0)
    return this.#blocks
  }
}

function startOfLine(text: string, from: number, line: number): number {
  let place = from
  for (let count = 0; count < line; count += 1) {
    const next = /\r\n?|\n/g
    next.lastIndex = place
    const end = next.exec(text)
    if (!end) break
    place = end.index + end[0].length
  }
  return place - from
}

/** Reads a complete text. */
export function readMarkdown(text: string): readonly Block[] {
  return new MarkdownReader().read(text, false)
}
