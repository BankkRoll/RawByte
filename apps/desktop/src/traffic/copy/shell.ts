/**
 * Writes a captured request as a `curl` command.
 *
 * SECURITY: Everything in the command was chosen by a target or its traffic, and the person will
 * paste it into a shell. Each shell has one quoting function here, and tests run the results in the
 * real shells. A value that a shell cannot carry exactly is refused, never repaired.
 */
import type { ExchangeId } from "../source.ts"
import { exactTextOf } from "../format/bytes.ts"
import { readHead } from "../format/head.ts"

/** The shells that a command can be written for. */
export const SHELLS = ["bash", "cmd", "powershell"] as const

/** Names one shell. */
export type Shell = (typeof SHELLS)[number]

/** Why a request cannot be written for a shell. */
export type ShellProblem = "bytes" | "control" | "ascii" | "length" | "header"

/** Quotes one argument, or says why this shell cannot carry it. */
export type Quoted = { text: string } | { problem: ShellProblem }

/** The parts of a request that a command needs. */
export type CapturedRequest = {
  id: ExchangeId
  url: string
  method: string
  /** Start line and headers, exactly as captured. */
  head: Uint8Array
  body: Uint8Array
}

/** `cmd.exe` cuts longer lines. */
const LONGEST_CMD = 8_000

// Pasted controls act like keys, and the others change how the command looks before it runs.
const CONTROL = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u

/** Quotes an argument for Bash. */
export function quoteBash(value: string): Quoted {
  if (value.includes("\0")) return { problem: "bytes" }
  if (!CONTROL.test(value))
    return { text: `'${value.replaceAll("'", "'\\''")}'` }
  const escaped = Array.from(value, (character) => {
    if (character === "\n") return "\\n"
    if (/[\\'!]/.test(character) || CONTROL.test(character)) {
      return Array.from(
        new TextEncoder().encode(character),
        (byte) => `\\x${byte.toString(16).padStart(2, "0")}`
      ).join("")
    }
    return character
  })
  // A hexadecimal escape ends after two digits, so the text after it cannot join it.
  return { text: `$'${escaped.join("")}'` }
}

/** Escapes an argument so that a Windows program reads it back, without the quotes around it. */
const forWindowsProgram = (value: string) =>
  value.replace(/(\\*)"/g, '$1$1\\"').replace(/(\\+)$/, "$1$1")

function windowsProblem(value: string): ShellProblem | null {
  if (value.includes("\0")) return "bytes"
  // The curl of Windows reads its arguments in the old character set of the system.
  return /^\p{ASCII}*$/u.test(value) ? null : "ascii"
}

/** Quotes an argument for the interactive prompt of `cmd.exe`. */
export function quoteCmd(value: string): Quoted {
  const problem = windowsProblem(value)
  if (problem) return { problem }
  if (CONTROL.test(value)) return { problem: "control" }
  const argument = `"${forWindowsProgram(value)}"`
  // A caret before every character leaves no quotes, variables or operators for the prompt to see.
  // The one before the second percent sign becomes part of the name, so no variable is found.
  return { text: argument.replace(/[^A-Za-z0-9]/g, "^$&") }
}

/** Quotes an argument for PowerShell, for a call that passes arguments in the old way. */
export function quotePowerShell(value: string): Quoted {
  const problem = windowsProblem(value)
  if (problem) return { problem }
  // PowerShell adds its own quotes when it sees a space after an even number of quotes, escaped or
  // not, and Windows PowerShell gets that wrong. A quote written as two keeps the number odd.
  const escaped = `"${value.replace(/(\\*)"/g, '$1$1""').replace(/(\\+)$/, "$1$1")}"`
  const pieces = escaped
    .split(/(\p{Cc})/u)
    .filter((piece) => piece !== "")
    .map((piece) =>
      CONTROL.test(piece)
        ? `[char]${piece.charCodeAt(0)}`
        : `'${piece.replaceAll("'", "''")}'`
    )
  if (pieces.length === 1 && pieces[0]?.startsWith("'")) {
    return { text: pieces[0] }
  }
  return { text: `('' + ${pieces.join(" + ")})` }
}

const QUOTE: Readonly<Record<Shell, (value: string) => Quoted>> = {
  bash: quoteBash,
  cmd: quoteCmd,
  powershell: quotePowerShell,
}

/** Headers that curl writes itself from the address and the body. */
const WRITTEN_BY_CURL = new Set(["content-length", "transfer-encoding"])

/** Lists the arguments of the command, before any quoting. */
export function curlArguments(
  request: CapturedRequest
): string[] | ShellProblem {
  const { method, url } = request
  const args = ["--globoff", "--path-as-is"]
  if (method === "HEAD") args.push("--head")
  else args.push("--request", method)
  args.push("--url", url)
  for (const { name, line } of readHead(request.head).headers) {
    // HTTP/2 keeps the method and address in names like `:path`.
    if (name.startsWith(":") || WRITTEN_BY_CURL.has(name.toLowerCase())) {
      continue
    }
    const text = exactTextOf(line)
    if (text === null) return "bytes"
    // SECURITY: curl reads a file when a header starts with `@`.
    if (name === "" || text.startsWith("@")) return "header"
    // Without a value curl removes the header, unless a semicolon asks for an empty one.
    const isEmpty = text.slice(text.indexOf(":") + 1).trim() === ""
    args.push("--header", isEmpty ? `${name};` : text)
  }
  if (request.body.length > 0) {
    const body = exactTextOf(request.body)
    if (body === null) return "bytes"
    // `--data-raw` does not read a file when the body starts with `@`.
    args.push("--data-raw", body)
  }
  return args
}

/** Writes the whole command, or says why it cannot be written. */
export function curlCommand(request: CapturedRequest, shell: Shell): Quoted {
  const args = curlArguments(request)
  if (typeof args === "string") return { problem: args }
  const words: string[] = []
  for (const argument of args) {
    if (/^--[a-z-]+$/.test(argument)) {
      words.push(argument)
      continue
    }
    const quoted = QUOTE[shell](argument)
    if ("problem" in quoted) return quoted
    words.push(quoted.text)
  }
  const line = words.join(" ")
  if (shell === "bash") return { text: `curl ${line}` }
  if (shell === "powershell") {
    // PowerShell 7.3 changed how it passes quotes. This asks every version for the old way.
    return {
      text: `& { $PSNativeCommandArgumentPassing = 'Legacy'; curl.exe ${line} }`,
    }
  }
  const text = `curl.exe ${line}`
  return text.length > LONGEST_CMD ? { problem: "length" } : { text }
}
