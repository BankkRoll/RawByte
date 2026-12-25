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

import type { LayoutSpec, PaneId, SplitSpec } from "./layouts"
import { PaneView } from "./pane"
import { panesOfSpec, smallestSize } from "./pane-layout"

/** What a screen puts into the panes of its layout. */
export type PaneContents = {
  content: Partial<Readonly<Record<PaneId, React.ReactNode>>>
  /** The pane to show while they are tabs. */
  shown: PaneId
  onShownChange: (id: PaneId) => void
}

/**
 * Draws the panes of a view. Panes sit side by side while all of them are usable, and become tabs
 * when they are not.
 *
 * @param props.name The name of the view, for the labels of its dividers and tabs.
 * @param props.panes What the panes hold. Without it they show their empty state.
 */
export function PaneTree({
  spec,
  name,
  panes,
}: {
  spec: LayoutSpec
  name: string
  panes?: PaneContents | undefined
}) {
  return spec.kind === "pane" ? (
    <PaneView spec={spec}>{panes?.content[spec.id]}</PaneView>
  ) : (
    <PaneSplit spec={spec} name={name} panes={panes} />
  )
}

type SplitProps = {
  spec: SplitSpec
  name: string
  panes: PaneContents | undefined
}

function PaneSplit({ spec, name, panes }: SplitProps) {
  const [ref, size] = useElementSize<HTMLDivElement>()
  const smallest = smallestSize(spec)
  const isRow = spec.direction === "row"
  const fits =
    size !== null &&
    (isRow ? size.width >= smallest.width : size.height >= smallest.height)

  return (
    <div ref={ref} className="size-full min-h-0 min-w-0 overflow-hidden">
      {size !== null && !fits && (
        <PaneTabs spec={spec} name={name} panes={panes} />
      )}
      {fits && (
        <ResizablePanelGroup
          orientation={isRow ? "horizontal" : "vertical"}
          resizeTargetMinimumSize={{ fine: 9, coarse: 24 }}
        >
          {spec.children.map(({ size: share, content }, index) => (
            <React.Fragment key={index}>
              {index > 0 && (
                <ResizableHandle aria-label={t("workspace.divider")} />
              )}
              <ResizablePanel
                defaultSize={`${share}%`}
                minSize={
                  isRow
                    ? smallestSize(content).width
                    : smallestSize(content).height
                }
              >
                <PaneTree spec={content} name={name} panes={panes} />
              </ResizablePanel>
            </React.Fragment>
          ))}
        </ResizablePanelGroup>
      )}
    </div>
  )
}

function PaneTabs({ spec, name, panes }: SplitProps) {
  const specs = panesOfSpec(spec)
  const [chosen, setChosen] = React.useState(specs[0]?.id)
  const shown = panes?.shown ?? chosen ?? ""
  return (
    <Tabs
      value={shown}
      onValueChange={(value) => {
        const next = specs.find(({ id }) => id === value)
        if (next) (panes?.onShownChange ?? setChosen)(next.id)
      }}
      className="size-full gap-0"
    >
      <div className="no-scrollbar h-9 shrink-0 overflow-x-auto overflow-y-hidden border-b">
        <TabsList
          variant="line"
          aria-label={t("workspace.panes", { name })}
          className="h-full! px-1"
        >
          {specs.map(({ id }) => (
            <TabsTrigger key={id} value={id}>
              {t(`pane.${id}`)}
            </TabsTrigger>
          ))}
        </TabsList>
      </div>
      {specs.map((pane) => (
        <TabsContent key={pane.id} value={pane.id} className="min-h-0">
          <PaneView spec={pane}>{panes?.content[pane.id]}</PaneView>
        </TabsContent>
      ))}
    </Tabs>
  )
}
