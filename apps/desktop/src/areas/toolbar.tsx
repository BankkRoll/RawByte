import * as React from "react"
import { DotsThreeIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuTrigger,
} from "@rawbyte/ui/components/dropdown-menu"
import { flushSync } from "react-dom"

import { type ActionId, actionTitle } from "@/actions/actions"
import { CommandButton } from "@/actions/command-button"
import { CommandMenuItem } from "@/actions/command-menu-item"
import { fitCount } from "@/frame/fit"
import { t } from "@/messages"

const GAP = 4

/** Actions that stop or send. They stay in the toolbar however narrow it gets. */
const PINNED: ReadonlySet<ActionId> = new Set<ActionId>([
  "replay.send",
  "replay.cancel",
  "fuzz.stop",
  "scanner.stop",
])

/**
 * Shows as many actions as fit, and the rest in a More menu.
 *
 * @param props.actions In order of importance. The first one always stays visible.
 */
export function Toolbar({
  actions,
  name,
}: {
  actions: readonly ActionId[]
  name: string
}) {
  const barRef = React.useRef<HTMLDivElement>(null)
  const rulerRef = React.useRef<HTMLDivElement>(null)
  const [count, setCount] = React.useState(actions.length)
  const ordered = React.useMemo(() => {
    const [first, ...rest] = actions
    if (first === undefined) return []
    return [
      first,
      ...rest.filter((id) => PINNED.has(id)),
      ...rest.filter((id) => !PINNED.has(id)),
    ]
  }, [actions])
  const pinned =
    1 + ordered.slice(1).filter((action) => PINNED.has(action)).length

  React.useLayoutEffect(() => {
    const bar = barRef.current
    const ruler = rulerRef.current
    if (!bar || !ruler) return
    // The ruler holds every button at its full size, so its children never change with the count.
    const observer = new ResizeObserver(() => {
      const widths = Array.from(
        ruler.children,
        (child) => child.getBoundingClientRect().width
      )
      const more = widths.pop() ?? 0
      const next = fitCount(widths, bar.clientWidth, GAP, more, pinned)
      // Drawn in the same frame, or buttons are cut off for a moment while the window shrinks.
      flushSync(() => setCount(next))
    })
    observer.observe(bar)
    observer.observe(ruler)
    return () => observer.disconnect()
  }, [pinned])

  const visible = ordered.slice(0, count)
  const hidden = ordered.slice(count)

  return (
    <div
      ref={barRef}
      role="toolbar"
      aria-label={t("workspace.toolbar", { name })}
      className="relative flex min-w-0 flex-1 items-center gap-1 overflow-x-clip"
    >
      <div
        ref={rulerRef}
        inert
        aria-hidden="true"
        className="invisible absolute top-0 left-0 flex w-max gap-1"
      >
        {ordered.map((action) => (
          <Button key={action} variant="outline" tabIndex={-1}>
            {t(actionTitle(action))}
          </Button>
        ))}
        <Button variant="outline" size="icon" tabIndex={-1} />
      </div>
      {visible.map((action, index) => (
        <CommandButton
          key={action}
          action={action}
          variant={index === 0 ? "default" : "outline"}
        />
      ))}
      {hidden.length > 0 && (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              variant="outline"
              size="icon"
              aria-label={t("workspace.moreActions")}
            >
              <DotsThreeIcon weight="bold" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="w-72">
            {hidden.map((action) => (
              <CommandMenuItem key={action} action={action} />
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
      )}
    </div>
  )
}
