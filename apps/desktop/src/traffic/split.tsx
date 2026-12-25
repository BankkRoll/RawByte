import * as React from "react"
import {
  ResizableHandle,
  ResizablePanel,
  ResizablePanelGroup,
} from "@rawbyte/ui/components/resizable"
import {
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
} from "@rawbyte/ui/components/tabs"

import { useElementSize } from "@/frame/use-element-size"
import { t } from "@/messages"

/** One of two parts that share the room. */
type Part = {
  id: string
  title: string
  /** Least useful size in the direction of the split, in CSS pixels. */
  min: number
  content: React.ReactNode
}

/**
 * Puts two parts side by side or on top of each other, with a divider. When one of them would get too
 * small, they become tabs.
 *
 * @param props.shown The part to show while they are tabs.
 */
export function Split({
  direction,
  label,
  first,
  second,
  share,
  shown,
  onShownChange,
}: {
  direction: "row" | "column"
  label: string
  first: Part
  second: Part
  /** Percent of the room that the first part gets. */
  share: number
  shown: string
  onShownChange: (id: string) => void
}) {
  const [ref, size] = useElementSize<HTMLDivElement>()
  const isRow = direction === "row"
  const room = size === null ? null : isRow ? size.width : size.height
  const parts = [first, second]
  const fits = room !== null && room > first.min + second.min

  return (
    <div ref={ref} className="size-full min-h-0 min-w-0 overflow-hidden">
      {room !== null && !fits && (
        <Tabs
          value={shown}
          onValueChange={onShownChange}
          className="size-full gap-0"
        >
          <div className="h-8 shrink-0 border-b">
            <TabsList
              variant="line"
              aria-label={label}
              className="h-full! px-1"
            >
              {parts.map(({ id, title }) => (
                <TabsTrigger key={id} value={id}>
                  {title}
                </TabsTrigger>
              ))}
            </TabsList>
          </div>
          {parts.map(({ id, content }) => (
            <TabsContent key={id} value={id} className="min-h-0">
              {content}
            </TabsContent>
          ))}
        </Tabs>
      )}
      {fits && (
        <ResizablePanelGroup
          key={direction}
          orientation={isRow ? "horizontal" : "vertical"}
          resizeTargetMinimumSize={{ fine: 9, coarse: 24 }}
        >
          <ResizablePanel defaultSize={`${share}%`} minSize={first.min}>
            {first.content}
          </ResizablePanel>
          <ResizableHandle aria-label={t("workspace.divider")} />
          <ResizablePanel defaultSize={`${100 - share}%`} minSize={second.min}>
            {second.content}
          </ResizablePanel>
        </ResizablePanelGroup>
      )}
    </div>
  )
}
