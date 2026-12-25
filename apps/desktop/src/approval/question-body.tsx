import * as React from "react"
import { ChangeTable, FactList } from "@rawbyte/ui/components/ai/confirmation"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { inert, labelOf } from "@rawbyte/ui/lib/untrusted-text"

import { q } from "@/messages/approval"

import type { ApprovalQuestion, Fact, Part, Time } from "./source"

const FULL_TIME = new Intl.DateTimeFormat("en", {
  dateStyle: "medium",
  timeStyle: "medium",
  hourCycle: "h23",
})

/** Writes words of the engine in full, for places that take only a string. */
export const words = (text: string): string => inert(text, Infinity)

/** Everything about an action between its sentence and the buttons. Nothing is folded or cut. */
export function QuestionBody({
  question,
  children,
}: {
  question: ApprovalQuestion
  /** Stands below the rule, such as the choice of its reach. */
  children?: React.ReactNode
}) {
  const { changes, contents, ends, facts, notes, rule } = question
  return (
    <>
      {changes.length > 0 && (
        <ChangeTable
          names={{
            what: q("what"),
            before: q("before"),
            after: q("after"),
            none: q("none"),
          }}
          lines={changes.map(({ label, before, after, opens }) => ({
            label,
            before: before && <Value parts={before} />,
            after: after && <Value parts={after} />,
            meaning: opens ? <Value parts={opens} /> : undefined,
          }))}
        />
      )}
      <FactList
        facts={[
          ...factsOf(facts),
          { label: q("ends"), value: q("endsText", { time: fullTime(ends) }) },
        ]}
      />
      {contents.length > 0 && (
        <ForeignContents>
          <FactList facts={factsOf(contents)} />
        </ForeignContents>
      )}
      {rule !== null && (
        <div className="border-l-2 pl-3">
          <p className="text-2xs text-muted-foreground">{q("rule")}</p>
          <p className="wrap-anywhere">
            <UntrustedText text={rule} limit={Infinity} />
          </p>
          {children}
        </div>
      )}
      {notes.map((note, index) => (
        <p key={index} className="wrap-anywhere">
          <UntrustedText text={note} limit={Infinity} />
        </p>
      ))}
    </>
  )
}

/** A box for text that Rawbyte did not write, so that it cannot pass for words of Rawbyte. */
export function ForeignContents({ children }: { children: React.ReactNode }) {
  const id = React.useId()
  return (
    <section
      aria-labelledby={id}
      data-slot="foreign-contents"
      className="flex min-w-0 flex-col gap-1 border bg-muted/40 px-3 py-2"
    >
      <h4 id={id} className="text-2xs text-muted-foreground">
        {q("contents")}
      </h4>
      {children}
    </section>
  )
}

function factsOf(facts: readonly Fact[]) {
  return facts.map(({ label, value }) => ({
    label,
    value: <Value parts={value} />,
  }))
}

function Value({ parts }: { parts: readonly Part[] }) {
  if (parts.every(({ text }) => text === "")) {
    return <span className="text-muted-foreground">{q("empty")}</span>
  }
  return parts.map(({ kind, text }, index) =>
    kind === "code" ? (
      <span key={index} data-mark="" className="bg-muted text-warning">
        {words(codeOf(text))}
      </span>
    ) : (
      <UntrustedText
        key={index}
        text={kind === "time" ? timeOf(text) : text}
        limit={Infinity}
      />
    )
  )
}

/** Writes the code of a character as everywhere else, whichever way the engine wrote it. */
function codeOf(text: string): string {
  const digits = /^\\u\{([0-9a-f]{1,6})\}$/i.exec(text)?.[1]
  const code = parseInt(digits ?? "", 16)
  return code <= 0x10ffff ? labelOf(String.fromCodePoint(code)) : text
}

const fullTime = (time: Time) => FULL_TIME.format(time)

/** Writes a time for this computer. Text that is not a time stays as it is. */
function timeOf(text: string): string {
  const time = /^-?\d+$/.test(text) ? Number(text) : Date.parse(text)
  return Number.isNaN(new Date(time).getTime()) ? text : fullTime(time)
}
