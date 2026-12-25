import { Linter } from "eslint"
import { expect, it } from "vitest"

import { plugin } from "./rules.js"

/**
 * @param {string} rule
 * @param {string} code
 */
const lint = (rule, code) =>
  new Linter().verify(code, {
    plugins: { rawbyte: plugin },
    rules: { [`rawbyte/${rule}`]: "error" },
    languageOptions: {
      parserOptions: { ecmaFeatures: { jsx: true } },
    },
  })

it.each([
  'const a = <p className="rounded-md" />',
  "const a = <p className={`flex ${b} shadow-lg`} />",
  'const a = cn("p-2", { "text-red-500": b })',
  'const a = <p style={{ color: "#ff0000" }} />',
])("design-tokens rejects %s", (code) => {
  expect(lint("design-tokens", code)).toHaveLength(1)
})

it("design-tokens accepts token classes", () => {
  const code = 'const a = <p className="bg-card text-xs/5 rounded-none" />'
  expect(lint("design-tokens", code)).toEqual([])
})

it("no-dark-variant rejects only the variant", () => {
  expect(
    lint("no-dark-variant", 'const a = "hover:dark:bg-card dark:p-1"')
  ).toHaveLength(2)
  expect(lint("no-dark-variant", 'const a = "theme.dark: bg-card"')).toEqual([])
})

it.each([
  "const a = <p>Hello</p>",
  'const a = <p>{"Hello"}</p>',
  'const a = <p aria-label="Hello" />',
  'const a = <p title={"Hello"} />',
])("no-hardcoded-text rejects %s", (code) => {
  expect(lint("no-hardcoded-text", code)).toHaveLength(1)
})

it.each([
  'const a = <p>{t("greeting")}</p>',
  'const a = <p className="flex" id="x">{" "}</p>',
  "const a = <p>/ 42</p>",
])("no-hardcoded-text accepts %s", (code) => {
  expect(lint("no-hardcoded-text", code)).toEqual([])
})
