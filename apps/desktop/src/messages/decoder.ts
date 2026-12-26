/** English text of the Decoder and of the comparison of two values. */
import { fill } from "./fill.ts"

const decoderText = {
  "input.view": "Form of the input",
  "input.text": "Text",
  "input.hex": "Hex",
  "input.label": "Input as text",
  "input.hexLabel": "Input as hex",
  "input.placeholder": "Type or paste text",
  "input.hexPlaceholder": "Pairs of hexadecimal digits, such as 48 69",
  "input.clear": "Clear input",
  "input.empty": "Empty",
  "input.notText":
    "These bytes are not valid text, so they can only be edited as hex.",
  "input.large":
    "Inputs above {size} are shown but not edited here. Paste to replace it.",
  "input.returns":
    "{count} carriage returns are kept, although a text field cannot show them.",
  "input.removeReturns": "Remove them",
  "input.hidden":
    "{count} characters are invisible or change the direction of the text. Hex shows them.",
  "input.hexCharacter":
    "Character {at} is no hexadecimal digit. The input is unchanged until this is corrected.",
  "input.hexHalf":
    "The pair at character {at} is not complete. The input is unchanged until this is corrected.",
  "input.brokenPaste":
    "The clipboard holds text with broken characters. Pasting would change them, so nothing was pasted.",

  "steps.list": "Transforms in order",
  "steps.emptyTitle": "No transforms yet",
  "steps.empty": "Add a transform, or choose one that may fit this input.",
  "steps.move": "Move {name}. Step {place} of {count}",
  "steps.moveHint": "Drag it, or press the up and down arrow keys.",
  "steps.moved": "{name} is now step {place} of {count}.",
  "steps.on": "Run {name}",
  "steps.menu": "Actions of step {place}",
  "steps.moveUp": "Move up",
  "steps.moveDown": "Move down",
  "steps.remove": "Remove",
  "steps.removed": "{name} was removed.",
  "steps.show": "Show in Output",
  "steps.useAsInput": "Use output as input",
  "steps.off": "Off",
  "steps.running": "Running",
  "steps.waiting": "Did not run, because an earlier step did not finish.",
  "steps.failed": "Failed",
  "steps.preview": "Output of step {place}",
  "steps.previewCut": "First {shown} of {size}",
  "steps.noOutput": "No bytes",
  "steps.legacy": "For analysis only",
  "steps.guess": "One reading of many",
  "steps.guessText":
    "The value does not prove its format. Another reading can be right.",
  "steps.lossy": "Loses data",
  "steps.lossyText": "The exact input cannot always be recovered.",
  "steps.runFailed": "The chain could not run. {reason}",
  "steps.tooLarge":
    "The input has {size}. The engine takes up to {limit}, so nothing was run.",
  "steps.tooMany": "At most {limit} transforms can run in one chain.",
  "steps.retry": "Try again",
  "steps.clear": "Remove all",
  "steps.undo": "Undo",
  "steps.redo": "Redo",
  "steps.count": "{count} transforms",
  "steps.count.one": "1 transform",
  "steps.changed": "changed",
  "steps.version": "Version {version}",

  "problem.unknown": "This transform is not installed.",
  "problem.missing": "Needs a value for {name}.",
  "problem.keyMissing": "Needs a secret value for {name}.",
  "problem.keyRefused":
    "Needs a key. The engine does not accept keys for a transform.",
  "problem.number": "{name} must be a whole number from {min} to {max}.",
  "problem.numberAny": "{name} must be a whole number.",
  "problem.choice": "{name} has a value that is not offered.",

  "param.required": "Required.",
  "param.default": "Without a value: {value}.",
  "param.emptyDefault": "Without a value: empty.",
  "param.optional": "Optional.",
  "param.unset": "Not set",
  "param.on": "On",
  "param.off": "Off",
  "param.key": "Kept in memory until the app closes. It is never saved.",
  "param.keyRefused": "The engine does not accept keys for a transform.",
  "param.reset": "Remove the value of {name}",

  "add.title": "Add transform",
  "add.description": "Find a transform by its name or by what it does.",
  "add.placeholder": "Base64, gzip, hash\u2026",
  "add.empty": "No transform matches.",

  "group.encoding": "Encoding",
  "group.compression": "Compression",
  "group.hash_and_signature": "Hash and signature",
  "group.encryption": "Encryption",
  "group.structured_data": "Structured data",
  "group.text": "Text",
  "group.time_and_identity": "Time and identity",
  "group.custom": "Custom",

  "guess.title": "What this may be",
  "guess.of": "Guesses about the output. Choose one to add it.",
  "guess.ofInput": "Guesses about the input. Choose one to add it.",
  "guess.none": "No known format was recognized.",
  "guess.notReady": "Formats are checked when every transform has finished.",
  "guess.loading": "Looking for formats",
  "guess.failed": "The formats could not be checked. {reason}",
  "guess.high": "Strong sign",
  "guess.medium": "Possible",
  "guess.low": "Weak guess",
  "guess.reason": "It {reason}.",
  "guess.add": "Add {name}",

  "output.of": "After step {place}, {name}",
  "output.showLast": "Show the last output",
  "output.label": "Output",
  "output.view": "Form of the output",
  "output.text": "Text",
  "output.hex": "Hex",
  "output.tree": "Tree",
  "output.copy": "Copy output",
  "output.copyText": "Copy as text",
  "output.copyBase64": "Copy as Base64",
  "output.copyHex": "Copy as hex",
  "output.notText":
    "These bytes are not valid text. Invalid ones are labeled, and copying needs Base64 or hex.",
  "output.earlier": "A later step did not finish. This is the last result.",
  "output.emptyTitle": "No output yet",
  "output.empty": "Add a transform to see its result here.",
  "output.zeroTitle": "The output is empty",
  "output.zero": "The transform returned no bytes.",
  "output.noTree": "A tree needs JSON, XML or a form.",
  "output.noTreeTitle": "No tree for this output",
  "output.treeLimit": "The tree reads only the first {size}.",
  "output.treeBroken": "The format breaks, so the tree ends early.",
  "output.treeCut": "The tree stops after {count} rows.",
  "output.failed": "The output cannot be read",
  "output.gone":
    "The rest of this output is no longer held. Run the transforms again.",
  "output.tooLarge": "This output is too large to be read in parts.",
  "output.loading": "output",

  "swap.noSteps": "Add a transform first.",
  "swap.notReady": "Every transform must finish first.",
  "swap.noInverse": "{name} has no way back.",
  "swap.failed": "Input and output were not swapped",
  "swap.done":
    "Input and output are swapped. Check the result, because a step that loses data may give other bytes.",

  "library.failed": "The transforms could not be loaded",
  "library.loading": "transforms",

  "save.title": "Save chain",
  "save.newVersion": "Save as version {version} of this chain",
  "save.asNew": "Save as a new chain",
  "save.how": "How to save",
  "save.name": "Name",
  "save.versionText":
    "Earlier versions stay as they are. Whatever uses one keeps it.",
  "save.noKeys": "Keys are not saved. They are asked for again.",
  "save.save": "Save",
  "save.cancel": "Cancel",
  "save.failed": "The chain was not saved. {reason}",
  "save.saved": "Saved as version {version}.",
  "save.nameMissing": "Enter a name.",
  "save.nameLong": "Use at most {count} characters.",
  "save.unavailable": "Open a project to save chains in it.",
  "save.noSteps": "There is no transform to save.",
  "save.unfinished": "Correct the marked parameters first.",

  "open.title": "Open saved chain",
  "open.description":
    "It replaces the transforms on the screen. Undo brings them back.",
  "open.chains": "Saved chains",
  "open.versions": "Versions of {name}",
  "open.empty": "No chain is saved yet.",
  "open.failed": "The saved chains could not be read",
  "open.loading": "saved chains",
  "open.latest": "Latest",
  "open.open": "Open",
  "open.saved": "{time}, {steps}",

  "compare.title": "Compare values",
  "compare.description": "Choose two values. Nothing leaves this window.",
  "compare.first": "First value",
  "compare.second": "Second value",
  "compare.input": "Input",
  "compare.step": "Output of step {place}, {name}",
  "compare.other": "Other text",
  "compare.otherLabel": "Text to compare with",
  "compare.views": "Way of comparing",
  "compare.lines": "Text",
  "compare.bytes": "Bytes",
  "compare.structure": "Structure",
  "compare.close": "Close",
  "compare.equal": "Both values have the same bytes.",
  "compare.equalPart": "The compared parts have the same bytes.",
  "compare.loading": "comparison",
  "compare.failed": "The values cannot be compared",
  "compare.partial":
    "Only the first {size} of each value were compared. They may differ after that.",
  "compare.lineCount": "Removed lines: {removed}. Added lines: {added}.",
  "compare.rough":
    "There are too many changes to match lines one by one, so whole parts are listed.",
  "compare.linesCut":
    "Only the first {count} lines of each value were compared.",
  "compare.gap": "{count} equal lines",
  "compare.gap.one": "1 equal line",
  "compare.table": "Differences by line",
  "compare.removedRow": "Removed",
  "compare.addedRow": "Added",
  "compare.byteCount":
    "{count} places differ. The first is byte {offset}. Sizes: {first} and {second}.",
  "compare.byteCount.one":
    "1 place differs. It is byte {offset}. Sizes: {first} and {second}.",
  "compare.byteTable": "Bytes at the same place",
  "compare.sameOffset":
    "Bytes are compared at the same place. After an inserted byte, everything behind it differs.",
  "compare.next": "Next difference",
  "compare.toFirst": "First difference",
  "compare.offset": "Offset",
  "compare.structureIgnored":
    "Everything that differs in the structure is ignored here.",
  "compare.actions": "Actions",
  "compare.ignore": "Ignore",
  "compare.ignorePlace": "Ignore {path}",
  "compare.structureSame":
    "Both have the same names and values. Spacing, order of names and spelling of text can differ.",
  "compare.structureNone":
    "Both values must be JSON, or both must be form fields.",
  "compare.structureNoneTitle": "No common structure",
  "compare.structureBroken":
    "{name} is not complete or not valid. Compare it as text.",
  "compare.structureLarge":
    "{name} is nested too deep or has too many values. Compare it as text.",
  "compare.structureMore": "Only the first {count} differences are listed.",
  "compare.structureTable": "Differences by name",
  "compare.place": "Place",
  "compare.missing": "Not present",
  "compare.whole": "Whole value",
} as const

type Key = keyof typeof decoderText

/** Names one text of the Decoder. */
export type DecoderTextKey = Exclude<Key, `${string}.one`>

const isKey = (key: string): key is Key => Object.hasOwn(decoderText, key)

/** Whether there is a text with this name. Use it for names that come from the engine. */
export const isDecoderText = (key: string): key is DecoderTextKey => isKey(key)

/**
 * Returns text of the Decoder. For a `count` of one it takes the `.one` form, if there is one.
 *
 * @example d("compare.gap", { count: 3 })
 */
export function d(
  key: DecoderTextKey,
  values: Readonly<Record<string, string | number>> = {}
): string {
  const single = `${key}.one`
  const isSingle = String(values.count) === "1" && isKey(single)
  return fill(decoderText[isSingle ? single : key], values)
}
