/**
 * The Replay screen: requests, their versions, the open request and its result.
 *
 * Responsibilities: connect the panes, decide whether a send can start, and offer the actions of the
 * screen to the shared list, so that toolbar, palette and shortcuts all run the same code.
 */
import * as React from "react"
import { inert } from "@rawbyte/ui/lib/untrusted-text"
import { toast } from "sonner"

import { useActions, useScreenActions } from "@/actions/action-context"
import type { LayoutSpec, PaneId } from "@/areas/layouts"
import { PaneTree } from "@/areas/pane-tree"
import { useDecoder } from "@/decoder/decoder-context"
import { t } from "@/messages"
import { r } from "@/messages/replay"
import { MarksDialog } from "@/traffic/dialogs/marks-dialog"
import type { ExchangeId, TrafficRow } from "@/traffic/source"
import type { MessageOptions, Traffic } from "@/traffic/traffic-context"

import { CompareVersionsDialog } from "./compare-dialog"
import { rowOf } from "./compare-versions"
import { GroupPane, groupProblem } from "./group-pane"
import { answerOf } from "./names"
import { useOpenTabState, useReplayState } from "./replay-context"
import { RequestPane, type RequestView } from "./request-pane"
import { ResponsePane, type ResponseView } from "./response-pane"
import type { Tab, TabId, Version, VersionId } from "./source"
import type { ReplayStore } from "./store"
import type { TabState } from "./tab-work"
import { TabsPane } from "./tabs-pane"
import { VersionsPane } from "./versions-pane"

type OpenDialog =
  | { kind: "compare"; tab: TabId; versions: readonly [Version, Version] }
  | { kind: "pin"; row: TrafficRow }

const sayFailure = (title: string) => (error: unknown) =>
  toast.error(title, {
    description: inert(error instanceof Error ? error.message : String(error)),
  })

/** Says why the open request cannot be sent. While the gate is asked it can, because sending asks again. */
function sendProblem(state: TabState | null): string | undefined {
  if (!state) return r("send.noRequest")
  if (state.run) return r("send.running")
  if (!(state.shown ? state.shown.draft : state.draft)) {
    return r("send.checking")
  }
  const { value } = state.check
  if (value?.decision.verdict === "blocked") {
    return r("send.blocked", { reason: inert(value.decision.reason, 300) })
  }
  const missing = (value?.variables ?? []).filter(
    ({ state: known }) => known !== "ready"
  )
  return missing.length === 0
    ? undefined
    : r("send.missing", {
        names: inert(missing.map(({ text }) => text).join(", "), 200),
      })
}

/** Shows the open requests of the project. */
export function ReplayScreen({
  store,
  traffic,
  layout,
  name,
}: {
  store: ReplayStore
  traffic: Traffic
  layout: LayoutSpec
  name: string
}) {
  const { tabs, active, plans } = useReplayState(store)
  const { run } = useActions()
  const tab: Tab | null =
    active?.kind === "tab"
      ? (tabs.find(({ id }) => id === active.id) ?? null)
      : null
  const group = active?.kind === "group" ? (plans.get(active.id) ?? null) : null
  const work = tab ? store.work(tab.id) : null
  const state = useOpenTabState(work)

  const [shownPane, setShownPane] = React.useState<PaneId>("replayRequest")
  const [requestView, setRequestView] = React.useState<RequestView>("fields")
  const [responseView, setResponseView] =
    React.useState<ResponseView>("response")
  const [marks, setMarks] = React.useState<{
    tab: TabId
    versions: readonly VersionId[]
  } | null>(null)
  const [dialog, setDialog] = React.useState<OpenDialog | null>(null)

  const versions = state?.versions ?? []
  const versionOf = (id: VersionId | null | undefined) =>
    versions.find((version) => version.id === id)
  const marked = marks && marks.tab === tab?.id ? marks.versions : []
  const openVersion = versionOf(state?.shown?.id ?? state?.base)
  const exchange = openVersion ? answerOf(openVersion)?.exchange : null

  const mark = (id: VersionId) => {
    if (!tab) return
    const rest = marked.filter((known) => known !== id)
    setMarks({
      tab: tab.id,
      versions: rest.length < marked.length ? rest : [...rest.slice(-1), id],
    })
  }
  const compare = (one: Version, other: Version) => {
    if (!tab) return
    const pair = one.number < other.number ? [one, other] : [other, one]
    const [first = one, second = other] = pair
    setDialog({ kind: "compare", tab: tab.id, versions: [first, second] })
  }
  const pairToCompare = (): [Version, Version] | null => {
    const [first, second] = marked.map(versionOf)
    if (first && second) return [first, second]
    const before = versionOf(openVersion?.parent)
    return marked.length === 0 && openVersion && before
      ? [before, openVersion]
      : null
  }
  const pair = pairToCompare()
  const compareReason = () => {
    if (!pair) return r("compare.needTwo")
    return pair.every((version) => answerOf(version) !== null)
      ? undefined
      : r("compare.notAnswered")
  }

  const restore = async (id: VersionId) => {
    if (!work) return
    try {
      const draft = await store.source.readVersion(
        id,
        new AbortController().signal
      )
      work.restore(id, draft)
      setShownPane("replayRequest")
      toast.success(
        r("request.restored", { number: versionOf(id)?.number ?? "" })
      )
    } catch (error) {
      sayFailure(r("request.failed"))(error)
    }
  }
  const send = async () => {
    if (!tab || !work) return
    setShownPane((pane) =>
      pane === "replayVersions" || pane === "replayTabs"
        ? "replayRequest"
        : pane
    )
    await work.send()
    const now = store.get().active
    if (now?.kind === "tab" && now.id === tab.id && !work.get().refusal) {
      setShownPane("replayResponse")
    }
  }
  const create = (origin: { kind: "blank" } | { kind: "tab"; id: TabId }) => {
    store
      .create(origin, tab?.group ?? group?.id ?? null)
      .then(
        () => setShownPane("replayRequest"),
        sayFailure(r("list.changeFailed"))
      )
  }
  const pin = async (id: ExchangeId) => {
    try {
      const row = await rowOf(traffic.source, id, new AbortController().signal)
      setDialog({ kind: "pin", row })
    } catch (error) {
      sayFailure(r("response.failed"))(error)
    }
  }

  const running = state?.run ?? group?.run ?? null
  const noVersion = exchange ? undefined : r("compare.notAnswered")
  const { setOptions, selectedBytes } = traffic
  const decoder = useDecoder()
  const hasBytes = React.useSyncExternalStore(
    selectedBytes.subscribe,
    selectedBytes.isSet
  )
  const flips = (option: "isWrapped" | "showHidden") => ({
    run: () =>
      setOptions((old: MessageOptions) => ({
        ...old,
        [option]: !old[option],
      })),
    reason: noVersion,
  })
  const noFind = {
    run: () => undefined,
    reason: t("unavailable.noFind"),
  }
  const isDraftOpen = state?.shown === null

  useScreenActions({
    "replay.send": { run: () => void send(), reason: sendProblem(state) },
    "replay.cancel": {
      run: () => {
        if (group) store.cancelGroup(group.id)
        else work?.cancel()
      },
      reason: running
        ? running.isCancelling
          ? r("send.cancelling")
          : undefined
        : r("send.notRunning"),
    },
    "replay.new": { run: () => create({ kind: "blank" }) },
    "replay.duplicate": {
      run: () => {
        if (tab) create({ kind: "tab", id: tab.id })
      },
      reason: tab ? undefined : r("send.noRequest"),
    },
    "replay.restore": {
      run: () => {
        if (openVersion) void restore(openVersion.id)
      },
      reason: state?.shown ? undefined : r("request.noVersionShown"),
    },
    "replay.compare": {
      run: () => {
        if (pair) compare(...pair)
      },
      reason: compareReason(),
    },
    "replay.groupSend": group
      ? {
          run: () => void store.sendGroup(group.id),
          reason: groupProblem(group, tabs),
        }
      : {
          // The group is shown first, because its order and count have to be seen before it is sent.
          run: () => {
            if (tab?.group) store.openGroup(tab.group)
            setShownPane("replayRequest")
          },
          reason: tab?.group ? undefined : r("group.noGroup"),
        },
    "message.saveEvidence": {
      run: () => {
        if (exchange) void pin(exchange)
      },
      reason: noVersion,
    },
    "message.toDecoder": {
      run: () => {
        const bytes = selectedBytes.read()
        if (!bytes || !decoder) return
        decoder.setInput(bytes)
        run("go.decoder")
      },
      reason: !decoder
        ? t("unavailable.engine")
        : hasBytes
          ? undefined
          : t("unavailable.noBytes"),
    },
    "message.find": {
      run: () => {
        const side = responseView === "request" ? "request" : "response"
        setResponseView(side)
        setShownPane("replayResponse")
        setOptions((old) => ({ ...old, findSide: side, wantsFindFocus: true }))
      },
      reason: noVersion,
    },
    "message.findNext": noFind,
    "message.findPrevious": noFind,
    "message.wrap": flips("isWrapped"),
    "message.showHidden": flips("showHidden"),
    "project.undo": {
      run: () => work?.undo(),
      reason:
        isDraftOpen && state.canUndo
          ? undefined
          : t("unavailable.nothingToUndo"),
    },
    "project.redo": {
      run: () => work?.redo(),
      reason:
        isDraftOpen && state.canRedo
          ? undefined
          : t("unavailable.nothingToRedo"),
    },
  })

  const compared =
    dialog?.kind === "compare" ? tabs.find(({ id }) => id === dialog.tab) : null
  return (
    <>
      <PaneTree
        spec={layout}
        name={name}
        panes={{
          shown: shownPane,
          onShownChange: setShownPane,
          content: {
            replayTabs: (
              <TabsPane
                store={store}
                onOpened={() => setShownPane("replayRequest")}
              />
            ),
            replayVersions: work && (
              <VersionsPane
                key={work.id}
                work={work}
                marked={marked}
                onMark={mark}
                onShow={(id) => {
                  work.show(id)
                  setShownPane("replayResponse")
                }}
                onRestore={(id) => void restore(id)}
                onComparePrevious={(version) => {
                  const before = versionOf(version.parent)
                  if (!before) return
                  if (answerOf(before) && answerOf(version)) {
                    compare(before, version)
                  } else toast.warning(r("compare.notAnswered"))
                }}
              />
            ),
            replayRequest: work ? (
              <RequestPane
                key={work.id}
                source={store.source}
                work={work}
                view={requestView}
                onViewChange={setRequestView}
                onRestore={() => {
                  const id = state?.shown?.id
                  if (id) void restore(id)
                }}
              />
            ) : group ? (
              <GroupPane
                key={group.id}
                store={store}
                id={group.id}
                onOpenResult={(id) => {
                  store.open(id)
                  setShownPane("replayResponse")
                }}
              />
            ) : undefined,
            replayResponse: work && (
              <ResponsePane
                key={work.id}
                source={store.source}
                traffic={traffic}
                work={work}
                view={responseView}
                onViewChange={(view) => {
                  setResponseView(view)
                  // Find moves along, so that it never searches a message that is out of view.
                  if (view === "request" || view === "response") {
                    setOptions((old) =>
                      old.findSide === null ? old : { ...old, findSide: view }
                    )
                  }
                }}
              />
            ),
          },
        }}
      />
      {dialog?.kind === "compare" && compared && (
        <CompareVersionsDialog
          source={traffic.source}
          first={dialog.versions[0]}
          second={dialog.versions[1]}
          ignored={compared.ignored}
          onIgnoredChange={(ignored) => {
            store
              .changeTab(compared.id, { ignored })
              .catch(sayFailure(r("list.changeFailed")))
          }}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog?.kind === "pin" && (
        <MarksDialog
          kind="pin"
          rows={[dialog.row]}
          traffic={traffic}
          history={traffic.history}
          onClose={() => setDialog(null)}
        />
      )}
    </>
  )
}
