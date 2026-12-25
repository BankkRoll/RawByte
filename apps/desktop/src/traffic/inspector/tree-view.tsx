import * as React from "react"
import { CaretDownIcon, CaretRightIcon } from "@phosphor-icons/react"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { useVirtualRows } from "@rawbyte/ui/hooks/use-virtual-rows"
import { cn } from "cn"

import { t } from "@/messages"

import { type Tree, type TreeNode, visibleNodes } from "../format/tree"
import { formatCount } from "../formats"

const ROW_HEIGHT = 20
/** Deeper rows are not moved further right, so that a deep tree stays readable. */
const DEEPEST_INDENT = 24

const VALUE_COLORS: Readonly<Partial<Record<TreeNode["kind"], string>>> = {
  string: "text-success",
  number: "text-info",
  word: "text-method-other",
}

/** Draws a structured body as a tree, with only the visible rows in the page. */
export function TreeView({ tree, label }: { tree: Tree; label: string }) {
  const id = React.useId()
  const [collapsed, setCollapsed] = React.useState<ReadonlySet<number>>(
    new Set()
  )
  const [active, setActive] = React.useState(0)
  const visible = React.useMemo(
    () => visibleNodes(tree, collapsed),
    [tree, collapsed]
  )
  const [ref, rows] = useVirtualRows({
    count: visible.length,
    rowHeight: ROW_HEIGHT,
  })
  const place = Math.max(
    0,
    visible.findLastIndex((node) => node <= active)
  )

  const goTo = (next: number) => {
    const index = Math.min(visible.length - 1, Math.max(0, next))
    setActive(visible[index] ?? 0)
    rows.scrollTo(index)
  }
  const setOpen = (node: number, isOpen: boolean) =>
    setCollapsed((old) => {
      const next = new Set(old)
      if (isOpen) next.delete(node)
      else next.add(node)
      return next
    })

  const onKeyDown = (event: React.KeyboardEvent) => {
    const node = visible[place] ?? 0
    const hasChildren = (tree.nodes[node]?.size ?? 0) > 0
    const isOpen = hasChildren && !collapsed.has(node)
    if (event.ctrlKey || event.metaKey || event.altKey) return
    switch (event.key) {
      case "ArrowDown":
        goTo(place + 1)
        break
      case "ArrowUp":
        goTo(place - 1)
        break
      case "PageDown":
        goTo(place + rows.pageRows())
        break
      case "PageUp":
        goTo(place - rows.pageRows())
        break
      case "Home":
        goTo(0)
        break
      case "End":
        goTo(visible.length - 1)
        break
      case "ArrowRight":
        if (hasChildren && !isOpen) setOpen(node, true)
        else if (isOpen) goTo(place + 1)
        break
      case "ArrowLeft":
        if (isOpen) setOpen(node, false)
        else {
          const depth = tree.nodes[node]?.depth ?? 0
          const parent = visible
            .slice(0, place)
            .findLastIndex((other) => (tree.nodes[other]?.depth ?? 0) < depth)
          if (parent >= 0) goTo(parent)
        }
        break
      default:
        return
    }
    event.preventDefault()
  }

  const last = Math.min(rows.end, visible.length)
  const shown = visible.slice(rows.first, last)
  return (
    <div
      ref={ref}
      role="tree"
      aria-label={label}
      aria-activedescendant={
        place >= rows.first && place < last ? `${id}-${place}` : undefined
      }
      tabIndex={0}
      className="group/tree relative size-full overflow-auto overscroll-contain text-xs/5 outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
      onScroll={rows.onScroll}
      onKeyDown={onKeyDown}
    >
      <div
        role="presentation"
        className="relative"
        style={{ height: rows.height }}
      >
        {shown.map((node, offset) => {
          const index = rows.first + offset
          const item = tree.nodes[node]
          if (!item) return null
          const hasChildren = item.size > 0
          const isOpen = hasChildren && !collapsed.has(node)
          return (
            <div
              key={node}
              id={`${id}-${index}`}
              role="treeitem"
              aria-level={item.depth + 1}
              aria-expanded={hasChildren ? isOpen : undefined}
              aria-selected={index === place}
              className="absolute inset-x-0 flex h-5 cursor-default items-center gap-1 overflow-hidden px-2 whitespace-pre hover:bg-muted/50 aria-selected:bg-accent aria-selected:text-accent-foreground"
              style={{
                top: rows.topOf(index),
                paddingLeft: `${8 + Math.min(item.depth, DEEPEST_INDENT) * 12}px`,
              }}
              onClick={() => {
                setActive(node)
                if (hasChildren) setOpen(node, !isOpen)
              }}
            >
              <span className="size-3 shrink-0 text-muted-foreground">
                {hasChildren &&
                  (isOpen ? (
                    <CaretDownIcon aria-hidden className="size-3" />
                  ) : (
                    <CaretRightIcon aria-hidden className="size-3" />
                  ))}
              </span>
              <NodeText node={item} />
            </div>
          )
        })}
      </div>
    </div>
  )
}

function NodeText({ node }: { node: TreeNode }) {
  const { kind, name, value, size } = node
  const isElement = kind === "element"
  const isGroup = kind === "object" || kind === "array"
  return (
    <>
      {name !== null && (
        <span className="max-w-[60%] shrink-0 truncate">
          {isElement && "<"}
          <UntrustedText text={name} limit={200} />
          {isElement ? ">" : ":"}
        </span>
      )}
      {value !== null && (
        <UntrustedText
          text={value}
          limit={400}
          className={cn(
            "truncate",
            isElement ? "text-muted-foreground" : VALUE_COLORS[kind]
          )}
        />
      )}
      {isGroup && (
        <span className="text-muted-foreground">
          {kind === "object" ? "{}" : "[]"}{" "}
          {size === 1
            ? t("message.item")
            : t("message.items", { count: formatCount(size) })}
        </span>
      )}
    </>
  )
}
