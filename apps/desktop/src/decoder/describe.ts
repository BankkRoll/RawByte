/** Turns names and states of the engine into text of the interface. */
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import { d, isDecoderText } from "@/messages/decoder"
import { formatCount } from "@/traffic/formats"

import type { StepProblem } from "./steps"

/** Longest name that is shown. Names can come from a pack or a saved chain. */
const LONGEST_NAME = 80

/** Writes the name of a transform or parameter, such as `base64 decode`. */
export function nameOf(name: string): string {
  return inert(name.replaceAll("_", " "), LONGEST_NAME)
}

/** Names a group of transforms. A group that this release does not know keeps its own name. */
export function groupName(group: string): string {
  const key = `group.${group}`
  return isDecoderText(key) ? d(key) : nameOf(group)
}

/** Explains why a step cannot run. */
export function problemText(problem: StepProblem): string {
  if (problem.kind === "unknown" || problem.kind === "keyRefused") {
    return d(`problem.${problem.kind}`)
  }
  const name = nameOf(problem.param)
  if (problem.kind !== "number") return d(`problem.${problem.kind}`, { name })
  const { min, max } = problem
  // Limits beyond this are those of the number type and help nobody.
  const isUseful = [min, max].every(
    (limit) => limit !== null && Number.isSafeInteger(limit)
  )
  return isUseful
    ? d("problem.number", {
        name,
        min: formatCount(min ?? 0),
        max: formatCount(max ?? 0),
      })
    : d("problem.numberAny", { name })
}
