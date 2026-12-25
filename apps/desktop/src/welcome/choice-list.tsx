import * as React from "react"
import {
  Field,
  FieldContent,
  FieldDescription,
  FieldLabel,
  FieldTitle,
} from "@rawbyte/ui/components/field"
import { RadioGroup, RadioGroupItem } from "@rawbyte/ui/components/radio-group"

/** One of several answers, each with an explanation. The whole row can be clicked. */
export function ChoiceList<Value extends string>({
  labelledBy,
  choices,
  value,
  onChange,
}: {
  labelledBy: string
  choices: readonly { value: Value; title: string; text: string }[]
  value: Value
  onChange: (value: Value) => void
}) {
  const id = React.useId()
  return (
    <RadioGroup
      className="gap-2"
      aria-labelledby={labelledBy}
      value={value}
      onValueChange={(next) => {
        const known = choices.find((choice) => choice.value === next)
        if (known) onChange(known.value)
      }}
    >
      {choices.map((choice) => (
        <FieldLabel key={choice.value} htmlFor={`${id}-${choice.value}`}>
          <Field orientation="horizontal">
            <RadioGroupItem
              id={`${id}-${choice.value}`}
              value={choice.value}
              aria-labelledby={`${id}-${choice.value}-title`}
              aria-describedby={`${id}-${choice.value}-text`}
            />
            <FieldContent>
              <FieldTitle id={`${id}-${choice.value}-title`}>
                {choice.title}
              </FieldTitle>
              <FieldDescription id={`${id}-${choice.value}-text`}>
                {choice.text}
              </FieldDescription>
            </FieldContent>
          </Field>
        </FieldLabel>
      ))}
    </RadioGroup>
  )
}
