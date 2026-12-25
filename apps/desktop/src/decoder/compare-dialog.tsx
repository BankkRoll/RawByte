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
import { Label } from "@rawbyte/ui/components/label"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@rawbyte/ui/components/select"
import { toast } from "sonner"

import {
  type ComparedValue,
  ValueComparison,
} from "@/comparison/value-comparison"
import { d } from "@/messages/decoder"
import { bytesOf } from "@/traffic/format/bytes"

import { useDecoderState } from "./decoder-context"
import { nameOf } from "./describe"
import { ExactTextarea } from "./exact-textarea"
import type { DecoderStore } from "./store"

const INPUT = "input"
const OTHER = "other"
/** Time without typing before the other text is compared, in milliseconds. */
const TYPING_DELAY = 250

/** Compares the input, the output of any step and text from elsewhere. */
export function CompareDialog({
  store,
  onClose,
}: {
  store: DecoderStore
  onClose: () => void
}) {
  const id = React.useId()
  const { input, steps, results } = useDecoderState(store)
  const last = store.lastOutput()
  const [first, setFirst] = React.useState(INPUT)
  // The last step may still run when the dialog opens.
  const [chosen, setSecond] = React.useState<string | null>(null)
  const second = chosen ?? (last === null ? OTHER : String(last))
  const [draft, setDraft] = React.useState("")
  const [other, setOther] = React.useState({ text: "", number: 0 })
  React.useEffect(() => {
    const timer = setTimeout(
      () =>
        setOther((old) =>
          old.text === draft ? old : { text: draft, number: old.number + 1 }
        ),
      TYPING_DELAY
    )
    return () => clearTimeout(timer)
  }, [draft])

  const choices = [
    { value: INPUT, name: d("compare.input") },
    ...steps.flatMap(({ transform }, place) =>
      results[place]?.status === "done"
        ? [
            {
              value: String(place),
              name: d("compare.step", {
                place: place + 1,
                name: nameOf(transform),
              }),
            },
          ]
        : []
    ),
    { value: OTHER, name: d("compare.other") },
  ]
  const valueOf = (choice: string): ComparedValue => ({
    name: choices.find(({ value }) => value === choice)?.name ?? "",
    read: async (length, signal) => {
      if (choice === INPUT || choice === OTHER) {
        const bytes = choice === INPUT ? input : bytesOf(other.text)
        return {
          bytes: bytes.subarray(0, length),
          hasMore: bytes.length > length,
        }
      }
      const place = Number(choice)
      return {
        bytes: await store.readOutput(place, 0, length, signal),
        hasMore: (store.resultOf(place)?.size ?? 0) > length,
      }
    },
  })
  const hasOther = first === OTHER || second === OTHER

  return (
    <Dialog open onOpenChange={(isOpen) => !isOpen && onClose()}>
      <DialogContent className="sm:max-w-5xl">
        <DialogHeader>
          <DialogTitle>{d("compare.title")}</DialogTitle>
          <DialogDescription>{d("compare.description")}</DialogDescription>
        </DialogHeader>
        <div className="grid min-w-0 gap-2 sm:grid-cols-2">
          {(
            [
              ["compare.first", first, setFirst],
              ["compare.second", second, setSecond],
            ] as const
          ).map(([label, value, set]) => (
            <div key={label} className="flex min-w-0 flex-col gap-1">
              <Label htmlFor={`${id}-${label}`}>{d(label)}</Label>
              <Select value={value} onValueChange={set}>
                <SelectTrigger id={`${id}-${label}`} className="w-full min-w-0">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {choices.map((choice) => (
                    <SelectItem key={choice.value} value={choice.value}>
                      {choice.name}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
          ))}
        </div>
        {hasOther && (
          <div className="flex min-w-0 flex-col gap-1">
            <Label htmlFor={`${id}-other`}>{d("compare.otherLabel")}</Label>
            <ExactTextarea
              id={`${id}-other`}
              className="max-h-28 wrap-anywhere"
              value={draft}
              onChange={setDraft}
              onBrokenPaste={() => toast.error(d("input.brokenPaste"))}
            />
          </div>
        )}
        <div className="h-[min(26rem,45dvh)] min-w-0 border">
          <ValueComparison
            id={`${first} ${second} ${hasOther ? other.number : ""}`}
            first={valueOf(first)}
            second={valueOf(second)}
          />
        </div>
        <DialogFooter>
          <Button onClick={onClose}>{d("compare.close")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
