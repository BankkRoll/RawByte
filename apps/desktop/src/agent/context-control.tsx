import { XIcon } from "@phosphor-icons/react"
import { Context } from "@rawbyte/ui/components/ai/context"
import { Prose } from "@rawbyte/ui/components/ai/response"
import { Button } from "@rawbyte/ui/components/button"

import { a } from "@/messages/agent"

import { useChat } from "./chat-context"
import { cost, tokens } from "./format"
import type { ConversationId, Usage } from "./source"

/** Shows how much the model can still take in, what it costs, and what it sees. */
export function ContextControl({
  id,
  usage,
}: {
  id: ConversationId
  usage: Usage
}) {
  const { source, attempt } = useChat()
  const { context_size: size, context_used: used } = usage
  const share = size === null || size <= 0 ? null : used / size
  const percent = share === null ? null : `${Math.round(share * 100)}%`
  const rows: [name: string, value: string][] = [
    [a("context.input"), tokens(usage.input)],
    [a("context.cached"), tokens(usage.cached)],
    [a("context.reasoning"), tokens(usage.reasoning)],
    [a("context.output"), tokens(usage.output)],
    [
      a(usage.cost?.is_estimate ? "context.costEstimate" : "context.cost"),
      usage.cost ? cost(usage.cost) : a("context.costUnknown"),
    ],
  ]
  if (usage.cost_limit) {
    rows.push([a("context.limit"), cost(usage.cost_limit)])
  }

  return (
    <Context
      share={share}
      text={percent ?? tokens(used)}
      label={
        percent === null
          ? a("context.labelUnknown", { tokens: tokens(used) })
          : a("context.label", { share: percent })
      }
    >
      <div className="flex flex-col">
        <h2 className="font-medium">{a("context.title")}</h2>
        <p className="text-muted-foreground tabular-nums">
          {size === null
            ? a("context.used", { used: tokens(used) })
            : a("context.of", { used: tokens(used), size: tokens(size) })}
        </p>
        {size === null && (
          <p className="text-2xs text-muted-foreground">
            {a("context.sizeUnknown")}
          </p>
        )}
      </div>
      <dl className="border-y py-2">
        {rows.map(([name, value]) => (
          <div key={name} className="flex justify-between gap-4">
            <dt className="text-muted-foreground">{name}</dt>
            <dd className="text-right tabular-nums">{value}</dd>
          </div>
        ))}
      </dl>
      <div className="flex min-w-0 flex-col gap-1">
        <h3 className="text-2xs font-medium text-muted-foreground">
          {a("context.items")}
        </h3>
        <ul>
          {usage.items.map((item) => (
            <li key={item.id} className="flex h-6 min-w-0 items-center gap-2">
              <span className="min-w-0 flex-1 truncate">
                <span className="text-muted-foreground">
                  {a(`context.kind.${item.kind}`)}{" "}
                </span>
                <Prose text={item.label.untrusted_content} />
              </span>
              <span className="shrink-0 text-2xs text-muted-foreground tabular-nums">
                {tokens(item.tokens)}
              </span>
              <span className="size-5 shrink-0">
                {item.can_remove && (
                  <Button
                    variant="ghost"
                    size="icon-xs"
                    aria-label={a("context.remove")}
                    onClick={() => attempt(source.removeContext(id, item.id))}
                  >
                    <XIcon />
                  </Button>
                )}
              </span>
            </li>
          ))}
        </ul>
      </div>
    </Context>
  )
}
