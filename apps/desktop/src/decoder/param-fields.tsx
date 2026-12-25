import * as React from "react"
import { XIcon } from "@phosphor-icons/react"
import { Button } from "@rawbyte/ui/components/button"
import { Input } from "@rawbyte/ui/components/input"
import { Label } from "@rawbyte/ui/components/label"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@rawbyte/ui/components/select"
import { inert } from "@rawbyte/ui/lib/untrusted-text"
import { toast } from "sonner"

import { d } from "@/messages/decoder"

import { nameOf } from "./describe"
import { ExactTextarea } from "./exact-textarea"
import type { Argument, Param } from "./source"
import { readInteger, type Step } from "./steps"
import type { DecoderStore } from "./store"

const UNSET = "unset"
const LONGEST_DEFAULT = 40

/** What happens without a value, or that nothing is known about it. */
function withoutValue({ required, default: value }: Param): string {
  if (required) return d("param.required")
  if (value === undefined || value === null) return d("param.optional")
  if (value === "") return d("param.emptyDefault")
  // The largest number stands for "no limit", and its digits help nobody.
  if (typeof value === "number" && !Number.isSafeInteger(value)) {
    return d("param.optional")
  }
  const shown =
    typeof value === "boolean"
      ? d(value ? "param.on" : "param.off")
      : inert(String(value), LONGEST_DEFAULT)
  return d("param.default", { value: shown })
}

type FieldProps = {
  store: DecoderStore
  step: Step
  param: Param
}

/** One field for each parameter of a step, built from what the engine lists. */
export function ParamFields({
  store,
  step,
  params,
}: {
  store: DecoderStore
  step: Step
  params: readonly Param[]
}) {
  return (
    <div className="grid grid-cols-[repeat(auto-fill,minmax(min(100%,13rem),1fr))] gap-x-3 gap-y-2 border-b p-2">
      {params.map((param) =>
        param.kind === "key" ? (
          <KeyField key={param.name} store={store} step={step} param={param} />
        ) : (
          <ValueField
            key={param.name}
            store={store}
            step={step}
            param={param}
          />
        )
      )}
    </div>
  )
}

function ValueField({ store, step, param }: FieldProps) {
  const id = React.useId()
  const { name, kind, required, summary, options } = param
  const value = Object.hasOwn(step.params, name) ? step.params[name] : undefined
  const set = (next: Argument | undefined) =>
    store.setParam(step.id, name, next)
  const isInvalid =
    (value === undefined && required) ||
    (kind === "integer" && typeof value === "string")
  const shared = {
    id,
    "aria-describedby": `${id}-help`,
    "aria-required": required || undefined,
    "aria-invalid": isInvalid || undefined,
  }
  const choices =
    kind === "choice"
      ? options.map((option) => ({ value: option, label: inert(option, 80) }))
      : [
          { value: "true", label: d("param.on") },
          { value: "false", label: d("param.off") },
        ]
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <Label htmlFor={id}>{nameOf(name)}</Label>
      <div className="flex items-start gap-1">
        {kind === "choice" || kind === "switch" ? (
          <Select
            value={value === undefined ? UNSET : `=${String(value)}`}
            onValueChange={(next) => {
              if (next === UNSET) set(undefined)
              else if (kind === "switch") set(next === "=true")
              else set(next.slice(1))
            }}
          >
            <SelectTrigger {...shared} className="w-full">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={UNSET}>{d("param.unset")}</SelectItem>
              {choices.map((choice) => (
                <SelectItem key={choice.value} value={`=${choice.value}`}>
                  {choice.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        ) : kind === "integer" ? (
          <Input
            {...shared}
            inputMode="numeric"
            autoComplete="off"
            value={value === undefined ? "" : String(value)}
            onChange={({ target }) =>
              set(
                target.value === ""
                  ? undefined
                  : readInteger(param, target.value)
              )
            }
          />
        ) : (
          <>
            <ExactTextarea
              {...shared}
              rows={1}
              className="max-h-32 min-h-(--control-height) py-0.5 wrap-anywhere"
              value={value === undefined ? "" : String(value)}
              onChange={set}
              onBrokenPaste={() => toast.error(d("input.brokenPaste"))}
            />
            {value !== undefined && (
              <Button
                variant="ghost"
                size="icon-sm"
                aria-label={d("param.reset", { name: nameOf(name) })}
                onClick={() => {
                  set(undefined)
                  document.getElementById(id)?.focus()
                }}
              >
                <XIcon />
              </Button>
            )}
          </>
        )}
      </div>
      <p
        id={`${id}-help`}
        className="text-2xs/4 wrap-anywhere text-muted-foreground"
      >
        {`${inert(summary, 300)}. ${withoutValue(param)}`}
      </p>
    </div>
  )
}

/**
 * Takes a key.
 *
 * SECURITY: The field holds the only text of the key in the page, and it is hidden like a password.
 * The store takes it and gives it to nobody but the run.
 */
function KeyField({ store, step, param }: FieldProps) {
  const id = React.useId()
  const { name, required } = param
  const isAccepted = store.source.acceptsKeys
  const ref = React.useRef<HTMLInputElement>(null)
  const [hasKey, setHasKey] = React.useState(() => store.hasKey(step.id, name))
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <Label htmlFor={id}>{nameOf(name)}</Label>
      <div className="flex items-center gap-1">
        <Input
          id={id}
          type="password"
          autoComplete="off"
          spellCheck={false}
          disabled={!isAccepted}
          aria-required={required || undefined}
          aria-describedby={`${id}-help`}
          aria-invalid={(isAccepted && required && !hasKey) || undefined}
          placeholder={hasKey ? "\u2022\u2022\u2022\u2022" : undefined}
          // SECURITY: React copies the value of a controlled field into an attribute, where every
          // copy of the page would contain it.
          ref={ref}
          onChange={({ target }) => {
            setHasKey(target.value !== "")
            store.setKey(step.id, name, target.value)
          }}
        />
        {hasKey && (
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label={d("param.reset", { name: nameOf(name) })}
            onClick={() => {
              setHasKey(false)
              store.setKey(step.id, name, "")
              if (!ref.current) return
              ref.current.value = ""
              ref.current.focus()
            }}
          >
            <XIcon />
          </Button>
        )}
      </div>
      <p id={`${id}-help`} className="text-2xs/4 text-muted-foreground">
        {d(isAccepted ? "param.key" : "param.keyRefused")}
      </p>
    </div>
  )
}
