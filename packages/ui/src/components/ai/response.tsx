import * as React from "react"
import {
  ArrowSquareOutIcon,
  CheckSquareIcon,
  SquareIcon,
} from "@phosphor-icons/react"
import { cn } from "cn"

import { SafeCode } from "@rawbyte/ui/components/ai/safe-code"
import { Button } from "@rawbyte/ui/components/button"
import { useAiLabels } from "@rawbyte/ui/lib/ai-labels"
import {
  type Alignment,
  type Block,
  type Inline,
  MarkdownReader,
} from "@rawbyte/ui/lib/markdown"
import { prosePieces } from "@rawbyte/ui/lib/prose"
import { inert, shownHost } from "@rawbyte/ui/lib/untrusted-text"

/** What a reader can do inside a text. */
export type ResponseActions = {
  /** Asks the person before anything opens. */
  onOpenAddress: (address: string) => void
  /** Draws a reference such as `[^1]`, or returns null when there is no such source. */
  renderCitation: (mark: string) => React.ReactNode
}

const ActionsContext = React.createContext<ResponseActions | null>(null)

/** Characters drawn before the reader asks for more. */
const FIRST_CHARACTERS = 60_000

/**
 * Text by a model, with its Markdown.
 *
 * SECURITY: the text can be written by an attacker. HTML stays visible as text, nothing is loaded,
 * no address opens without a question, and characters that hide or move others appear as labels.
 *
 * @param props.isOpen Whether more of the text is on its way.
 */
export function Response({
  text,
  isOpen = false,
  onOpenAddress,
  renderCitation,
  className,
}: { text: string; isOpen?: boolean; className?: string } & ResponseActions) {
  const labels = useAiLabels()
  const [reader] = React.useState(() => new MarkdownReader())
  const [limit, setLimit] = React.useState(FIRST_CHARACTERS)
  const isCut = text.length > limit
  const blocks = reader.read(isCut ? text.slice(0, limit) : text, isOpen)
  const actions = React.useMemo(
    () => ({ onOpenAddress, renderCitation }),
    [onOpenAddress, renderCitation]
  )

  return (
    <ActionsContext value={actions}>
      <div
        data-slot="response"
        className={cn(
          "flex min-w-0 flex-col gap-2 text-xs/5 wrap-anywhere",
          className
        )}
      >
        {blocks.map((block, index) => (
          <BlockView key={index} block={block} />
        ))}
        {isCut && (
          <Button
            variant="outline"
            size="sm"
            className="w-fit"
            onClick={() => setLimit((old) => old * 4)}
          >
            {labels.showMoreText}
          </Button>
        )}
      </div>
    </ActionsContext>
  )
}

const BlockView = React.memo(function BlockView({ block }: { block: Block }) {
  switch (block.kind) {
    case "paragraph":
      return (
        <p dir="auto">
          <Line nodes={block.children} />
        </p>
      )
    case "heading":
      // Headings of a message must not mix with those of the page, so the level is moved down.
      return (
        <p
          role="heading"
          aria-level={Math.min(block.level + 2, 6)}
          dir="auto"
          className={cn("font-semibold", block.level <= 2 && "text-sm")}
        >
          <Line nodes={block.children} />
        </p>
      )
    case "code":
      return (
        <SafeCode
          text={block.text}
          language={block.language}
          title={<Prose text={block.language || "text"} />}
          isOpen={block.isOpen}
        />
      )
    case "list":
      return <ListView block={block} />
    case "quote":
      return (
        <blockquote className="flex flex-col gap-2 border-l-2 pl-3 text-muted-foreground">
          <Blocks blocks={block.blocks} />
        </blockquote>
      )
    case "table":
      return <TableView block={block} />
    case "rule":
      return <hr className="border-t" />
  }
})

function Blocks({ blocks }: { blocks: readonly Block[] }) {
  return blocks.map((block, index) => <BlockView key={index} block={block} />)
}

function ListView({ block }: { block: Extract<Block, { kind: "list" }> }) {
  const labels = useAiLabels()
  const List = block.start === null ? "ul" : "ol"
  return (
    <List
      {...(block.start !== null && { start: block.start })}
      className={cn(
        "flex flex-col gap-1 marker:text-muted-foreground",
        block.start === null ? "list-['-__'] pl-4" : "list-decimal pl-7"
      )}
    >
      {block.items.map((item, index) => (
        <li key={index} className={item.isChecked === null ? "" : "list-none"}>
          <div className="flex min-w-0 gap-1.5">
            {item.isChecked !== null && (
              <span className="mt-0.75 -ml-4 shrink-0">
                {item.isChecked ? (
                  <CheckSquareIcon className="size-3.5" />
                ) : (
                  <SquareIcon className="size-3.5" />
                )}
                <span className="sr-only">
                  {item.isChecked ? labels.isDone : labels.isNotDone}
                </span>
              </span>
            )}
            <div className="flex min-w-0 flex-1 flex-col gap-1">
              <Blocks blocks={item.blocks} />
            </div>
          </div>
        </li>
      ))}
    </List>
  )
}

const ALIGN: Readonly<Record<Alignment, string>> = {
  start: "text-left",
  center: "text-center",
  end: "text-right",
}

const MAX_ROWS = 200

function TableView({ block }: { block: Extract<Block, { kind: "table" }> }) {
  const labels = useAiLabels()
  const [limit, setLimit] = React.useState(MAX_ROWS)
  const rest = block.rows.length - limit
  return (
    <div className="border">
      <div
        role="region"
        aria-label={labels.table}
        tabIndex={0}
        className="overflow-x-auto outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
      >
        <table className="w-full border-collapse wrap-normal">
          <thead>
            <tr className="border-b bg-muted/40">
              {block.head.map((cell, column) => (
                <th
                  key={column}
                  scope="col"
                  className={cn(
                    "border-r px-2 py-1 font-medium last:border-r-0",
                    ALIGN[block.columns[column] ?? "start"]
                  )}
                >
                  <Line nodes={cell} />
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {block.rows.slice(0, limit).map((row, index) => (
              <tr key={index} className="border-b last:border-b-0">
                {row.map((cell, column) => (
                  <td
                    key={column}
                    className={cn(
                      "min-w-16 border-r px-2 py-1 align-top last:border-r-0",
                      ALIGN[block.columns[column] ?? "start"]
                    )}
                  >
                    <Line nodes={cell} />
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {rest > 0 && (
        <Button
          variant="ghost"
          size="sm"
          className="w-full border-t border-t-border"
          onClick={() => setLimit((old) => old + MAX_ROWS)}
        >
          {labels.showMoreLines(rest)}
        </Button>
      )}
    </div>
  )
}

function Line({ nodes }: { nodes: readonly Inline[] }) {
  return nodes.map((node, index) => <InlineView key={index} node={node} />)
}

function InlineView({ node }: { node: Inline }) {
  switch (node.kind) {
    case "text":
      return <Prose text={node.text} />
    case "code":
      return (
        <code dir="ltr" className="bg-muted px-1 [unicode-bidi:isolate]">
          <Prose text={node.text} />
        </code>
      )
    case "strong":
      return (
        <strong className="font-semibold">
          <Line nodes={node.children} />
        </strong>
      )
    case "emphasis":
      return (
        <em>
          <Line nodes={node.children} />
        </em>
      )
    case "strike":
      return (
        <s>
          <Line nodes={node.children} />
        </s>
      )
    case "break":
      return <br />
    case "citation":
      return <Citation mark={node.mark} />
    case "link":
      return <Link node={node} />
  }
}

function Citation({ mark }: { mark: string }) {
  const actions = React.useContext(ActionsContext)
  const labels = useAiLabels()
  return (
    actions?.renderCitation(mark) ?? (
      // A claim whose proof does not exist must be visible as such.
      <span className="text-2xs text-warning" title={labels.unknownSource}>
        [{mark}: {labels.unknownSource}]
      </span>
    )
  )
}

/** A link with the host that it really leads to. It only asks, and never opens by itself. */
function Link({ node }: { node: Extract<Inline, { kind: "link" }> }) {
  const actions = React.useContext(ActionsContext)
  const labels = useAiLabels()
  const { host } = new URL(node.address)
  const shown = shownHost(host).text
  const only = node.children.length === 1 ? node.children[0] : undefined
  const isAddress = only?.kind === "text" && only.text === node.address
  return (
    // A button cannot break across lines like the words around it. An anchor would open the address
    // on a middle click or a drop, without the question.
    <span
      role="link"
      tabIndex={0}
      title={inert(node.address)}
      className="cursor-pointer text-link underline underline-offset-2 outline-none focus-visible:ring-2 focus-visible:ring-ring"
      onClick={() => actions?.onOpenAddress(node.address)}
      onKeyDown={(event) => {
        if (event.key === "Enter" && !event.repeat) {
          event.preventDefault()
          actions?.onOpenAddress(node.address)
        }
      }}
    >
      {node.isImage && `${labels.image}: `}
      <Line nodes={node.children} />
      {!isAddress && <span className="text-muted-foreground"> ({shown})</span>}
      <ArrowSquareOutIcon aria-hidden="true" className="ml-0.5 inline size-3" />
      <span className="sr-only">{labels.opensOutside(shown)}</span>
    </span>
  )
}

/**
 * A sentence by a model, a target or an outside client, without any markup.
 *
 * Use it for titles and short statements. It keeps the direction of the writing, unlike
 * `UntrustedText`, which shows characters in the order of their bytes.
 */
export const Prose = React.memo(function Prose({ text }: { text: string }) {
  return (
    <bdi>
      {prosePieces(text).map((piece, index) =>
        piece.isMark ? (
          <span key={index} data-mark="" className="bg-muted text-warning">
            {piece.text}
          </span>
        ) : (
          piece.text
        )
      )}
    </bdi>
  )
})
