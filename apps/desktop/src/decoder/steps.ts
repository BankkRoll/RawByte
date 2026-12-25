/** The steps of a chain, and what can be said about them without running them. */
import type {
  Argument,
  Param,
  RunRequest,
  SavedStep,
  StepInput,
  Transform,
} from "./source"

/** One step on the screen. */
export type Step = {
  /** Stays the same while the step moves. */
  id: number
  transform: string
  /**
   * Values by name, without keys. An integer that is not valid yet is kept as the text that was
   * typed.
   */
  params: Readonly<Record<string, Argument>>
  isOn: boolean
}

/** Why a step cannot run. */
export type StepProblem =
  | { kind: "unknown" }
  | { kind: "missing" | "keyMissing" | "keyRefused"; param: string }
  | { kind: "number"; param: string; min: number | null; max: number | null }
  | { kind: "choice"; param: string }

/** The transforms by name and by alias. */
export type Library = ReadonlyMap<string, Transform>

/** Prepares the list of the engine for lookups. */
export function libraryOf(transforms: readonly Transform[]): Library {
  const library = new Map<string, Transform>()
  for (const transform of transforms) {
    for (const alias of transform.aliases) library.set(alias, transform)
  }
  for (const transform of transforms) library.set(transform.name, transform)
  return library
}

/** Names the place of a key. The key itself is kept elsewhere. */
export const keyPlace = (step: number, param: string) => `${step} ${param}`

/** Reads what was typed for an integer. Text that is no allowed number stays text. */
export function readInteger(
  { min, max }: Pick<Param, "min" | "max">,
  text: string
): number | string {
  const value = Number(text)
  return /^-?\d+$/.test(text.trim()) &&
    Number.isSafeInteger(value) &&
    value >= (min ?? -Infinity) &&
    value <= (max ?? Infinity)
    ? value
    : text
}

/**
 * Finds the first reason why a step cannot run.
 *
 * @param hasKey Tells whether a key was entered.
 */
export function problemOf(
  step: Step,
  library: Library,
  acceptsKeys: boolean,
  hasKey: (param: string) => boolean
): StepProblem | null {
  const transform = library.get(step.transform)
  if (!transform) return { kind: "unknown" }
  for (const param of transform.params) {
    const { name } = param
    if (param.kind === "key") {
      if (!acceptsKeys && param.required) {
        return { kind: "keyRefused", param: name }
      }
      if (param.required && !hasKey(name)) {
        return { kind: "keyMissing", param: name }
      }
      continue
    }
    const value = Object.hasOwn(step.params, name)
      ? step.params[name]
      : undefined
    if (value === undefined) {
      if (param.required) return { kind: "missing", param: name }
      continue
    }
    if (param.kind === "integer" && typeof value !== "number") {
      return { kind: "number", param: name, min: param.min, max: param.max }
    }
    if (param.kind === "choice" && !param.options.includes(String(value))) {
      return { kind: "choice", param: name }
    }
  }
  return null
}

/** Writes steps the way the engine takes them. */
export const stepInput = ({ transform, params }: Step): StepInput => ({
  transform,
  params: { ...params },
})

/** Leaves out every value of a key parameter. */
function withoutKeys(
  transform: Transform | undefined,
  params: Readonly<Record<string, Argument>>
): Record<string, Argument> {
  const keys = new Set(
    transform?.params
      .filter(({ kind }) => kind === "key")
      .map(({ name }) => name)
  )
  return Object.fromEntries(
    Object.entries(params).filter(([name]) => !keys.has(name))
  )
}

/** Writes steps for a saved chain. */
export function savedSteps(
  steps: readonly Step[],
  library: Library
): SavedStep[] {
  return steps.map(({ transform, params, isOn }) => ({
    transform,
    // SECURITY: Keys never get into `params`. This also covers a chain that came with one.
    params: withoutKeys(library.get(transform), params),
    on: isOn,
  }))
}

/** Reads the steps of a saved chain. */
export function openedSteps(
  steps: readonly SavedStep[],
  library: Library,
  nextId: () => number
): Step[] {
  return steps.map(({ transform, params, on }) => ({
    id: nextId(),
    transform,
    params: withoutKeys(library.get(transform), params),
    isOn: on,
  }))
}

/** The first step that has no way back, or the steps that lead back. */
export type Reversal = { steps: Step[] } | { blockedBy: Step }

/**
 * Builds the chain that leads from the output back to the input.
 *
 * A parameter moves along when the inverse has one with the same name and kind. A step that is off
 * and has no inverse stays as it is, because it changes nothing.
 */
export function reverseSteps(
  steps: readonly Step[],
  library: Library
): Reversal {
  const reversed: Step[] = []
  for (const step of steps.toReversed()) {
    const transform = library.get(step.transform)
    const inverse =
      typeof transform?.inverse !== "string"
        ? undefined
        : library.get(transform.inverse)
    if (!inverse) {
      if (step.isOn) return { blockedBy: step }
      reversed.push(step)
      continue
    }
    const shared = Object.entries(step.params).filter(([name, value]) => {
      const before = transform?.params.find((param) => param.name === name)
      const after = inverse.params.find((param) => param.name === name)
      return (
        after !== undefined &&
        after.kind === before?.kind &&
        (after.kind !== "choice" || after.options.includes(String(value)))
      )
    })
    reversed.push({
      ...step,
      transform: inverse.name,
      params: Object.fromEntries(shared),
    })
  }
  return { steps: reversed }
}

/** Moves a step to another place. */
export function moveStep(
  steps: readonly Step[],
  id: number,
  to: number
): readonly Step[] {
  const from = steps.findIndex((step) => step.id === id)
  const step = steps[from]
  const target = Math.min(steps.length - 1, Math.max(0, to))
  if (!step || from === target) return steps
  return steps.toSpliced(from, 1).toSpliced(target, 0, step)
}

/** What a run needs, for the steps that are on and come before the first problem. */
export function requestOf(
  input: Uint8Array,
  steps: readonly Step[],
  library: Library,
  keys: ReadonlyMap<string, string>
): RunRequest {
  return {
    input,
    steps: steps.map(stepInput),
    keys: steps.flatMap((step, index) =>
      (library.get(step.transform)?.params ?? [])
        .filter(({ kind }) => kind === "key")
        .flatMap(({ name }) => {
          const value = keys.get(keyPlace(step.id, name))
          return value === undefined ? [] : [{ step: index, name, value }]
        })
    ),
  }
}
