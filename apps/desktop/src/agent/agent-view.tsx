/** The agent, in the side panel or in the center. It shows as much as its own width allows. */
import * as React from "react"
import { ArrowLeftIcon } from "@phosphor-icons/react"
import { ActionButton } from "@rawbyte/ui/components/action-button"
import { Button } from "@rawbyte/ui/components/button"
import { AiLabelsContext } from "@rawbyte/ui/lib/ai-labels"
import { toast } from "sonner"

import { useActions } from "@/actions/action-context"
import { useElementSize } from "@/frame/use-element-size"
import { a } from "@/messages/agent"
import { EmptyState } from "@/states/screen-states"
import { webviewStore } from "@/welcome/store"

import type { AgentState } from "./agent-context"
import { reasonOf } from "./chat-context"
import { ConversationView } from "./conversation-view"
import { History } from "./history"
import { AI_LABELS } from "./labels"
import type { OpenSettings } from "./open-settings"
import { WaitingList } from "./waiting-list"

/** From these widths on, in CSS pixels, there is room for more than the conversation. */
const ROOM = { history: 900, overview: 1_200 } as const

/**
 * The history, one conversation and the overview of its run.
 *
 * @param props.isPanel Whether it is in the side panel, from where the center can be opened.
 * @param props.onSettings Opens a group of the settings.
 */
export default function AgentView({
  agent,
  isPanel,
  onSettings,
}: {
  agent: AgentState
  isPanel: boolean
  onSettings: OpenSettings
}) {
  const { run } = useActions()
  const [ref, size] = useElementSize<HTMLDivElement>()
  const [isHistoryOpen, setIsHistoryOpen] = React.useState(false)
  const [isCreating, setIsCreating] = React.useState(false)
  const { source, openId, open } = agent
  const width = size?.width ?? 0
  const isHistoryBeside = width >= ROOM.history

  const create = () => {
    if (isCreating) return
    setIsCreating(true)
    source
      .create(webviewStore.load().answers.mode)
      .then((id) => {
        open(id)
        setIsHistoryOpen(false)
      })
      .catch((error: unknown) =>
        toast.error(a("chat.failed", { reason: reasonOf(error) }))
      )
      .finally(() => setIsCreating(false))
  }
  const history = (
    <History
      agent={agent}
      onNew={create}
      onOpen={(id) => {
        open(id)
        setIsHistoryOpen(false)
      }}
    />
  )

  return (
    <AiLabelsContext value={AI_LABELS}>
      <div ref={ref} className="relative flex size-full min-h-0 min-w-0">
        {isHistoryBeside && (
          <div className="w-64 shrink-0 border-r">{history}</div>
        )}
        {size !== null && (
          <div
            className="flex min-h-0 min-w-0 flex-1 flex-col"
            inert={isHistoryOpen && !isHistoryBeside}
          >
            <WaitingList agent={agent} />
            <div className="min-h-0 flex-1">
              {openId === null ? (
                <EmptyState
                  title={a("empty.title")}
                  description={a("empty.text")}
                  action={
                    <div className="flex flex-wrap justify-center gap-2">
                      <Button disabled={isCreating} onClick={create}>
                        {a("chat.new")}
                      </Button>
                      {!isHistoryBeside && (
                        <Button
                          variant="outline"
                          onClick={() => setIsHistoryOpen(true)}
                        >
                          {a("history.open")}
                        </Button>
                      )}
                    </div>
                  }
                />
              ) : (
                <ConversationView
                  key={openId}
                  agent={agent}
                  id={openId}
                  frame={{
                    onShowHistory: isHistoryBeside
                      ? undefined
                      : () => setIsHistoryOpen(true),
                    onOpenFull: isPanel ? () => run("go.agent") : undefined,
                    hasOverview: width >= ROOM.overview,
                    onNew: create,
                    onSettings,
                  }}
                />
              )}
            </div>
          </div>
        )}
        {isHistoryOpen && !isHistoryBeside && (
          <div
            className="absolute inset-0 z-20 flex flex-col bg-sidebar"
            onKeyDown={(event) => {
              if (event.key === "Escape" && !event.defaultPrevented) {
                setIsHistoryOpen(false)
              }
            }}
          >
            <div className="flex h-9 shrink-0 items-center gap-1 border-b px-2">
              <ActionButton
                autoFocus
                label={a("history.close")}
                variant="ghost"
                size="icon-sm"
                onClick={() => setIsHistoryOpen(false)}
              >
                <ArrowLeftIcon />
              </ActionButton>
              <h2 className="text-xs/5 font-medium">{a("history.title")}</h2>
            </div>
            <div className="min-h-0 flex-1">{history}</div>
          </div>
        )}
      </div>
    </AiLabelsContext>
  )
}
