/** One line of a stack trace. */
export type TraceLine = {
  text: string
  kind: "message" | "frame"
  /** Whether the frame belongs to a library and not to the target's own code. */
  isLibrary: boolean
}

const FRAME = /^\s*(?:at\s|File "|from\s|#\d+\s|in\s.{1,300}:line\s\d)/
const LIBRARY =
  /node_modules|node:internal|site-packages|dist-packages|\blib\/python|\/vendor\/|\/gems\/|\b(?:java|javax|jdk|sun|org\.springframework|org\.apache|org\.hibernate)\.|\bat System\.|\bat Microsoft\./

/** Most lines that are read. */
const MAX_LINES = 500

/** Reads traces of Java, JavaScript, Python, PHP, Ruby and .NET well enough to show them. */
export function readStackTrace(text: string): TraceLine[] {
  return text
    .split("\n", MAX_LINES)
    .filter((line) => line.trim() !== "")
    .map((line) => {
      const start = line.slice(0, 1_000)
      const kind = FRAME.test(start) ? "frame" : "message"
      return {
        text: line,
        kind,
        isLibrary: kind === "frame" && LIBRARY.test(start),
      }
    })
}
