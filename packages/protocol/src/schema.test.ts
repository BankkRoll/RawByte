import { describe, expect, it } from "vitest"

import { facts } from "./generated/facts.ts"
import { definitions, received } from "./generated/schemas.ts"
import { findProblem, type Schema } from "./schema.ts"

const person: Schema = {
  type: "object",
  properties: {
    name: { type: "string", pattern: "^[a-z]+$" },
    age: { type: ["integer", "null"], minimum: 0, maximum: 200 },
  },
  required: ["name"],
}

describe("findProblem", () => {
  it.each([
    [person, { name: "ann" }],
    [person, { name: "ann", age: null }],
    [{ type: "array", items: { type: "boolean" } }, [true, false]],
    [{ oneOf: [{ const: "a" }, { enum: ["b", "c"] }] }, "c"],
    [{ type: "object", additionalProperties: { type: "integer" } }, { x: 1 }],
    [true, { anything: [] }],
  ] satisfies [Schema, unknown][])("accepts %j with %j", (schema, value) => {
    expect(findProblem(schema, value)).toBeUndefined()
  })

  it.each([
    [person, {}, "$.name"],
    [person, { name: "ANN" }, "$.name"],
    [person, { name: "ann", age: -1 }, "$.age"],
    [person, { name: "ann", age: 201 }, "$.age"],
    [person, { name: "ann", age: 1.5 }, "$.age"],
    [person, { name: "ann", secret: 1 }, "$.*"],
    [person, JSON.parse('{"name":"ann","__proto__":{}}'), "$.*"],
    [person, { name: "ann", toString: 1 }, "$.*"],
    [person, [], "$"],
    [person, null, "$"],
    [{ type: "array", items: { type: "boolean" } }, [true, 1], "$[1]"],
    [{ oneOf: [{ const: "a" }, { const: "b" }] }, "c", "$"],
    [{ enum: ["a"] }, "b", "$"],
    [
      { type: "object", additionalProperties: { type: "integer" } },
      { x: "1" },
      "$.*",
    ],
    [{ $ref: "NoSuchType" }, 1, "$"],
  ] satisfies [Schema, unknown, string][])(
    "refuses for %j the value %j",
    (schema, value, path) => {
      expect(findProblem(schema, value)).toBe(path)
    }
  )
})

describe("the generated files", () => {
  it("have a schema for every output and every reference", () => {
    for (const { output } of Object.values(facts)) {
      expect(received).toHaveProperty(output)
    }
    const text = JSON.stringify([definitions, received])
    for (const [, name] of text.matchAll(/"\$ref":"([^"]+)"/g)) {
      expect(definitions).toHaveProperty(name ?? "")
    }
  })
})
