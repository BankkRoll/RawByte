import type * as React from "react"
import { cn } from "cn"

/**
 * One message: who wrote it, its content and its actions.
 *
 * Both sides start at the same edge. A person's messages stand on a raised surface. Text gets no
 * wider than a reader can follow.
 */
export function ChatMessage({
  author,
  className,
  ...props
}: React.ComponentProps<"div"> & { author: "person" | "agent" }) {
  return (
    <div
      data-slot="chat-message"
      data-author={author}
      className={cn(
        "group/chat-message flex min-w-0 flex-col gap-2 px-3 py-3 *:w-full *:max-w-4xl data-[author=person]:bg-muted/40",
        className
      )}
      {...props}
    />
  )
}

/** The line with author, model and time. */
export function ChatMessageHeader({
  className,
  ...props
}: React.ComponentProps<"div">) {
  return (
    <div
      data-slot="chat-message-header"
      className={cn(
        "flex h-5 min-w-0 items-center gap-2 text-2xs text-muted-foreground",
        className
      )}
      {...props}
    />
  )
}

/** Actions of a message. They keep their place, so nothing moves when they appear. */
export function ChatMessageActions({
  className,
  ...props
}: React.ComponentProps<"div">) {
  return (
    <div
      data-slot="chat-message-actions"
      className={cn(
        "ml-auto flex shrink-0 items-center opacity-0 group-focus-within/chat-message:opacity-100 group-hover/chat-message:opacity-100 pointer-coarse:opacity-100",
        className
      )}
      {...props}
    />
  )
}
