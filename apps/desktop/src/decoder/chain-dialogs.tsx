import * as React from "react"
import { Button } from "@rawbyte/ui/components/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@rawbyte/ui/components/dialog"
import { Input } from "@rawbyte/ui/components/input"
import { Label } from "@rawbyte/ui/components/label"
import { RadioGroup, RadioGroupItem } from "@rawbyte/ui/components/radio-group"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { inert } from "@rawbyte/ui/lib/untrusted-text"
import { toast } from "sonner"

import { d } from "@/messages/decoder"
import { EmptyState, ErrorState, LoadingState } from "@/states/screen-states"
import { formatMoment } from "@/traffic/formats"
import { useLoaded } from "@/traffic/use-loaded"

import { useDecoderState } from "./decoder-context"
import type { ChainStore, SavedChain } from "./source"
import type { DecoderStore } from "./store"

/** Longest name of a chain, in characters. */
const LONGEST_NAME = 100

const reasonOf = (error: unknown) =>
  inert(error instanceof Error ? error.message : String(error))

/** Stores the steps as a new chain, or as the next version of the one that is open. */
export function SaveDialog({
  store,
  chains,
  onClose,
}: {
  store: DecoderStore
  chains: ChainStore
  onClose: () => void
}) {
  const id = React.useId()
  const { origin } = useDecoderState(store)
  const [isNew, setIsNew] = React.useState(origin === null)
  const [name, setName] = React.useState("")
  const [problem, setProblem] = React.useState<string | null>(null)
  const [isBusy, setIsBusy] = React.useState(false)

  const save = async () => {
    const base = isNew ? null : origin
    const chosen = base?.name ?? name.trim()
    if (chosen === "") {
      setProblem(d("save.nameMissing"))
      return
    }
    if (Array.from(chosen).length > LONGEST_NAME) {
      setProblem(d("save.nameLong", { count: LONGEST_NAME }))
      return
    }
    const steps = store.savedSteps()
    setIsBusy(true)
    try {
      const saved = await chains.save({
        id: base?.id ?? null,
        name: chosen,
        after: base?.version ?? null,
        steps,
      })
      store.markSaved({ ...saved, name: chosen, steps })
      toast.success(d("save.saved", { version: saved.version }))
      onClose()
    } catch (error) {
      setProblem(d("save.failed", { reason: reasonOf(error) }))
      setIsBusy(false)
    }
  }

  return (
    <Dialog open onOpenChange={(isOpen) => !isOpen && !isBusy && onClose()}>
      <DialogContent>
        <form
          className="contents"
          onSubmit={(event) => {
            event.preventDefault()
            if (!isBusy) void save()
          }}
        >
          <DialogHeader>
            <DialogTitle>{d("save.title")}</DialogTitle>
            <DialogDescription>{d("save.noKeys")}</DialogDescription>
          </DialogHeader>
          {origin && (
            <RadioGroup
              aria-label={d("save.how")}
              value={isNew ? "new" : "version"}
              onValueChange={(value) => {
                setIsNew(value === "new")
                setProblem(null)
              }}
              className="[&_input]:appearance-none [&_input]:rounded-none"
            >
              <div className="flex items-start gap-2">
                <RadioGroupItem id={`${id}-version`} value="version" />
                <Label htmlFor={`${id}-version`} className="flex-wrap">
                  {d("save.newVersion", { version: origin.version + 1 })}
                  <UntrustedText text={origin.name} limit={LONGEST_NAME} />
                </Label>
              </div>
              <div className="flex items-start gap-2">
                <RadioGroupItem id={`${id}-new`} value="new" />
                <Label htmlFor={`${id}-new`}>{d("save.asNew")}</Label>
              </div>
            </RadioGroup>
          )}
          {isNew ? (
            <div className="flex flex-col gap-1">
              <Label htmlFor={`${id}-name`}>{d("save.name")}</Label>
              <Input
                id={`${id}-name`}
                value={name}
                autoComplete="off"
                aria-invalid={problem !== null || undefined}
                aria-describedby={`${id}-problem`}
                onChange={({ target }) => {
                  setName(target.value)
                  setProblem(null)
                }}
              />
            </div>
          ) : (
            <p className="text-muted-foreground">{d("save.versionText")}</p>
          )}
          <p
            id={`${id}-problem`}
            role="alert"
            className="text-destructive empty:hidden"
          >
            {problem}
          </p>
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              disabled={isBusy}
              onClick={onClose}
            >
              {d("save.cancel")}
            </Button>
            <Button type="submit" disabled={isBusy}>
              {d("save.save")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

const describe = (savedAt: number, steps: number) =>
  d("open.saved", {
    time: formatMoment(savedAt),
    steps: d("steps.count", { count: steps }),
  })

/** Lists the saved chains, and the versions of the chosen one. */
export function OpenDialog({
  store,
  chains,
  onClose,
}: {
  store: DecoderStore
  chains: ChainStore
  onClose: () => void
}) {
  const list = useLoaded("chains", (signal) => chains.list(signal))
  const [chosen, setChosen] = React.useState<SavedChain | null>(null)
  const chain = chosen ?? list.value?.[0] ?? null
  return (
    <Dialog open onOpenChange={(isOpen) => !isOpen && onClose()}>
      <DialogContent className="sm:max-w-3xl">
        <DialogHeader>
          <DialogTitle>{d("open.title")}</DialogTitle>
          <DialogDescription>{d("open.description")}</DialogDescription>
        </DialogHeader>
        <div className="h-80 min-w-0 border">
          {list.error !== null ? (
            <ErrorState
              title={d("open.failed")}
              reason={inert(list.error)}
              code="chain.list"
              isDataSafe
              onRetry={list.retry}
            />
          ) : !list.value ? (
            <LoadingState name={d("open.loading")} />
          ) : chain === null ? (
            <EmptyState description={d("open.empty")} />
          ) : (
            <div className="grid size-full min-h-0 grid-rows-2 sm:grid-cols-2 sm:grid-rows-1">
              <ul
                aria-label={d("open.chains")}
                className="min-h-0 overflow-y-auto border-b sm:border-r sm:border-b-0"
              >
                {list.value.map((item) => (
                  <li key={item.id} className="border-b">
                    <button
                      type="button"
                      aria-pressed={item.id === chain.id}
                      className="flex w-full min-w-0 flex-col items-start px-2 py-1 text-left outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset aria-pressed:bg-accent aria-pressed:text-accent-foreground"
                      onClick={() => setChosen(item)}
                    >
                      <UntrustedText
                        text={item.name}
                        limit={LONGEST_NAME}
                        className="max-w-full truncate"
                      />
                      <span className="text-2xs/4">
                        {describe(item.savedAt, item.steps)}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
              <Versions
                key={chain.id}
                chain={chain}
                chains={chains}
                onOpen={async (version) => {
                  const { signal } = new AbortController()
                  try {
                    store.openChain(await chains.get(chain.id, version, signal))
                    onClose()
                  } catch (error) {
                    toast.error(d("open.failed"), {
                      description: reasonOf(error),
                    })
                  }
                }}
              />
            </div>
          )}
        </div>
      </DialogContent>
    </Dialog>
  )
}

function Versions({
  chain,
  chains,
  onOpen,
}: {
  chain: SavedChain
  chains: ChainStore
  onOpen: (version: number) => Promise<void>
}) {
  const { value, error, retry } = useLoaded(chain.id, (signal) =>
    chains.versions(chain.id, signal)
  )
  if (error !== null) {
    return (
      <ErrorState
        title={d("open.failed")}
        reason={inert(error)}
        code="chain.versions"
        isDataSafe
        onRetry={retry}
      />
    )
  }
  if (!value) return <LoadingState name={d("open.loading")} />
  return (
    <ul
      aria-label={d("open.versions", { name: inert(chain.name, LONGEST_NAME) })}
      className="min-h-0 overflow-y-auto"
    >
      {value.map(({ version, savedAt, steps }) => (
        <li
          key={version}
          className="flex items-center gap-2 border-b py-1 pr-1 pl-2"
        >
          <span className="flex min-w-0 flex-1 flex-col">
            <span>
              {d("steps.version", { version })}
              {version === chain.version && ` (${d("open.latest")})`}
            </span>
            <span className="text-2xs/4 text-muted-foreground">
              {describe(savedAt, steps)}
            </span>
          </span>
          <Button
            variant="outline"
            size="sm"
            aria-label={`${d("open.open")}, ${d("steps.version", { version })}`}
            onClick={() => void onOpen(version)}
          >
            {d("open.open")}
          </Button>
        </li>
      ))}
    </ul>
  )
}
