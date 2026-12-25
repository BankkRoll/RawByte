import * as React from "react"
import { ArrowDownIcon } from "@phosphor-icons/react"
import { cn } from "cn"

import { Button } from "@rawbyte/ui/components/button"
import { type ThreadHandle, useThread } from "@rawbyte/ui/hooks/use-thread"
import { useAiLabels } from "@rawbyte/ui/lib/ai-labels"

/** Typical height of a short message. Only the scrollbar depends on it. */
const ESTIMATE = 120

/**
 * A conversation of any length. Only messages near the window are in the page.
 *
 * It follows new text only while the reader is at the end, and never moves what is being read.
 *
 * @param props.keys One stable name per message, in order.
 * @param props.children Draws one message.
 * @param props.isBusy Whether an answer is being written.
 */
export function Conversation({
  keys,
  children,
  isBusy = false,
  className,
  ref,
}: {
  keys: readonly string[]
  children: (key: string, index: number) => React.ReactNode
  isBusy?: boolean
  className?: string
  ref?: React.Ref<ThreadHandle>
}) {
  const labels = useAiLabels()
  const { scroller, shown, onScroll, onTakeOver, itemRef, handle } = useThread(
    keys,
    ESTIMATE
  )
  React.useImperativeHandle(ref, () => handle, [handle])

  return (
    <div
      data-slot="conversation"
      className={cn("relative min-h-0 flex-1 overflow-hidden", className)}
    >
      <div
        ref={scroller}
        role="region"
        aria-label={labels.conversation}
        tabIndex={0}
        className="size-full scrollbar-gutter-stable overflow-x-hidden overflow-y-auto overscroll-contain outline-none [overflow-anchor:none] focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
        onScroll={onScroll}
        onWheel={onTakeOver}
        onPointerDown={onTakeOver}
        onKeyDown={onTakeOver}
      >
        <div
          role="feed"
          aria-busy={isBusy}
          aria-label={labels.conversation}
          // With reduced motion every change of a style is a very short transition, and the height
          // would be wrong for one frame.
          className="transition-none!"
          style={{ paddingTop: shown.above, paddingBottom: shown.below }}
        >
          {keys.slice(shown.first, shown.end).map((key, offset) => (
            <ConversationItem
              key={key}
              name={key}
              itemRef={itemRef}
              index={shown.first + offset}
              count={keys.length}
            >
              {children(key, shown.first + offset)}
            </ConversationItem>
          ))}
        </div>
      </div>
      {!shown.isAtEnd && (
        <Button
          variant="outline"
          size="sm"
          className="absolute bottom-2 left-1/2 -translate-x-1/2 bg-background! hover:bg-muted!"
          onClick={handle.scrollToEnd}
        >
          <ArrowDownIcon />
          {labels.jumpToEnd}
        </Button>
      )}
    </div>
  )
}

function ConversationItem({
  name,
  itemRef,
  index,
  count,
  children,
}: {
  name: string
  itemRef: (key: string) => React.RefCallback<HTMLElement>
  index: number
  count: number
  children: React.ReactNode
}) {
  const ref = React.useMemo(() => itemRef(name), [itemRef, name])
  return (
    <article
      ref={ref}
      aria-posinset={index + 1}
      aria-setsize={count}
      data-slot="conversation-item"
      // A margin would leak out of the box and be missing from its height.
      className="flow-root border-b last:border-b-0"
    >
      {children}
    </article>
  )
}
