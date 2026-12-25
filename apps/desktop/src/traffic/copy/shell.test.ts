// @vitest-environment node
import { spawnSync } from "node:child_process"
import { existsSync } from "node:fs"
import { describe, expect, it } from "vitest"

import { bytesOf } from "../format/bytes.ts"
import { randomFrom } from "../test/random.ts"
import {
  type CapturedRequest,
  curlArguments,
  curlCommand,
  type Quoted,
  quoteBash,
  quoteCmd,
  quotePowerShell,
} from "./shell.ts"

const IS_WINDOWS = process.platform === "win32"
const BASH = ["C:/Program Files/Git/bin/bash.exe", "/bin/bash"].find((path) =>
  existsSync(path)
)

/** Prints its arguments as numbers, so that no console can change them. */
const PRINT =
  `console.log("ARG:" + Buffer.from(JSON.stringify(process.argv.slice(1))).toString("hex"))`
    .replaceAll('"', "`")
    .replaceAll(" ", "")

const HOSTILE = [
  "",
  " ",
  "plain",
  "it's",
  "'; touch pwned; '",
  '"; whoami; "',
  '" & calc & "',
  "a & b | c > d < e",
  "$(whoami) `whoami` ${PATH} $PATH",
  "%PATH% %PATH %% %PATH:~0,3% %CD:a=b% %",
  "100%",
  "^%PATH^% ^^ ^",
  "!PATH! !! !$",
  "back\\slash\\",
  'quote\\"',
  'a b\\\\"c d\\\\',
  "two words\\",
  "@file",
  "-o out",
  "(a) {b} [c] *?~#;,=",
  '{"a":"b c","d":[1,2]}',
  "'\"'\"'",
  "\\'",
]
const WITH_CONTROLS = [
  "a\nb",
  "a\r\nb'c\"d",
  "\n; whoami\n",
  "\x1b[2Jx\x07",
  "tab\there",
  "\x7f1",
]
const UNICODE = [
  "é 日本 😀",
  "\u202Eevil",
  "a\u2028b",
  "\u2019; whoami; \u2019",
]

function randomTexts(seed: number, count: number, alphabet: string): string[] {
  const random = randomFrom(seed)
  const letters = Array.from(alphabet)
  return Array.from({ length: count }, () =>
    Array.from(
      { length: 1 + random(14) },
      () => letters[random(letters.length)] ?? ""
    ).join("")
  )
}

const PROPERTY = randomTexts(11, 400, "ab1 '\"\\%^&|<>()!$`;,=@-~*?#[]{}")
const PROPERTY_CONTROLS = randomTexts(5, 200, "a1 '\"\\%$`\n\r\t\x1b!")

function textOf(quoted: Quoted): string {
  if ("problem" in quoted) throw new Error(quoted.problem)
  return quoted.text
}

function argumentsIn(output: string): string[] {
  return [...output.matchAll(/ARG:([0-9a-f]+)/g)].flatMap(
    ([, hex = ""]) => JSON.parse(Buffer.from(hex, "hex").toString()) as string[]
  )
}

function run(program: string, args: string[], input: string): string[] {
  const { stdout, error } = spawnSync(program, args, {
    input,
    encoding: "utf8",
    maxBuffer: 1 << 28,
    windowsVerbatimArguments: true,
  })
  if (error) throw error
  return argumentsIn(stdout)
}

/** Passes many values in each call, because starting a program for each one would take minutes. */
function inGroups(values: readonly string[], size: number): string[][] {
  return Array.from({ length: Math.ceil(values.length / size) }, (_, index) =>
    values.slice(index * size, (index + 1) * size)
  )
}

describe("quoting in the real shells", () => {
  it.skipIf(!BASH)("gives Bash back every value", { timeout: 60_000 }, () => {
    const values = [
      ...HOSTILE,
      ...WITH_CONTROLS,
      ...UNICODE,
      ...PROPERTY,
      ...PROPERTY_CONTROLS,
    ]
    // A null byte cannot be part of an argument, so it can end each one.
    const script = `printf '%s\\0' ${values.map((value) => textOf(quoteBash(value))).join(" ")}`
    const { stdout } = spawnSync(BASH ?? "", ["--noprofile", "--norc"], {
      input: script,
    })
    expect(stdout.toString().split("\0").slice(0, -1)).toEqual(values)
  })

  it.skipIf(!IS_WINDOWS)(
    "gives a program the same values through cmd",
    { timeout: 120_000 },
    () => {
      const values = [...HOSTILE, ...PROPERTY]
      const lines = inGroups(values, 60).map(
        (group) =>
          `node -e "${PRINT}" -- ${group.map((value) => textOf(quoteCmd(value))).join(" ")}`
      )
      // Commands from the standard input follow the rules of the prompt, not of a batch file.
      expect(run("cmd.exe", ["/q", "/d"], `${lines.join("\r\n")}\r\n`)).toEqual(
        values
      )
    }
  )

  for (const program of ["powershell.exe", "pwsh.exe"]) {
    const isInstalled =
      IS_WINDOWS && spawnSync("where.exe", [program]).status === 0
    it.skipIf(!isInstalled)(
      `gives a program the same values through ${program}`,
      { timeout: 120_000 },
      () => {
        const values = [
          ...HOSTILE,
          ...WITH_CONTROLS,
          ...PROPERTY,
          ...PROPERTY_CONTROLS,
        ]
        const lines = inGroups(values, 60).map(
          (group) =>
            `& { $PSNativeCommandArgumentPassing = 'Legacy'; node -e '${PRINT.replaceAll("'", "''")}' -- ${group.map((value) => textOf(quotePowerShell(value))).join(" ")} }`
        )
        const script = `${lines.join("\n")}\n`
        expect(
          run(
            program,
            ["-NoProfile", "-NonInteractive", "-Command", "-"],
            script
          )
        ).toEqual(values)
      }
    )
  }
})

describe("what a shell cannot carry", () => {
  it("refuses instead of changing a value", () => {
    expect(quoteBash("a\0b")).toEqual({ problem: "bytes" })
    expect(quoteCmd("a\nb")).toEqual({ problem: "control" })
    expect(quoteCmd("a\tb")).toEqual({ problem: "control" })
    for (const text of UNICODE) {
      expect(quoteCmd(text)).toEqual({ problem: "ascii" })
      expect(quotePowerShell(text)).toEqual({ problem: "ascii" })
    }
  })

  it("never puts a control or direction character into the command", () => {
    for (const value of [...WITH_CONTROLS, ...UNICODE, ...PROPERTY_CONTROLS]) {
      for (const quote of [quoteBash, quoteCmd, quotePowerShell]) {
        const quoted = quote(value)
        if ("text" in quoted) {
          expect(quoted.text).not.toMatch(/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u)
        }
      }
    }
  })
})

const request = (
  head: string,
  body: string | Uint8Array = "",
  method = "POST"
): CapturedRequest => ({
  id: "exc_1",
  url: "https://app.test/a?b=[1-3]&c={x}",
  method,
  head: bytesOf(`${method} / HTTP/1.1\r\n${head}\r\n`),
  body: typeof body === "string" ? bytesOf(body) : body,
})

describe("curl", () => {
  it("writes the request as it was sent", () => {
    expect(
      curlArguments(
        request(
          "Host: app.test\r\nX-A: 1\r\nX-A: 2\r\nX-Empty:\r\nContent-Length: 3\r\n",
          "@me"
        )
      )
    ).toEqual([
      "--globoff",
      "--path-as-is",
      "--request",
      "POST",
      "--url",
      "https://app.test/a?b=[1-3]&c={x}",
      "--header",
      "Host: app.test",
      "--header",
      "X-A: 1",
      "--header",
      "X-A: 2",
      "--header",
      "X-Empty;",
      "--data-raw",
      "@me",
    ])
  })

  it("never lets a header make curl read a file", () => {
    expect(curlArguments(request("@/etc/passwd: x\r\n"))).toBe("header")
    expect(curlArguments(request("no colon here\r\n"))).toBe("header")
  })

  it("refuses bodies and headers that are not text", () => {
    expect(curlArguments(request("", Uint8Array.of(0xff)))).toBe("bytes")
    const broken = {
      ...request(""),
      head: Uint8Array.from([
        ...bytesOf("GET / HTTP/1.1\r\nX: "),
        0xff,
        13,
        10,
      ]),
    }
    expect(curlArguments(broken)).toBe("bytes")
    expect(curlCommand(request("", "a\0"), "bash")).toEqual({
      problem: "bytes",
    })
  })

  it("asks for a head without a method of its own", () => {
    expect(curlArguments(request("", "", "HEAD"))).toContain("--head")
  })

  it("writes one line for each shell, and says when cmd would cut it", () => {
    const small = request("X: it's 100%\r\n", '{"a": 1}')
    for (const shell of ["bash", "cmd", "powershell"] as const) {
      expect(textOf(curlCommand(small, shell))).not.toMatch(/\n/)
    }
    expect(curlCommand(request("", "x".repeat(9_000)), "cmd")).toEqual({
      problem: "length",
    })
  })
})
