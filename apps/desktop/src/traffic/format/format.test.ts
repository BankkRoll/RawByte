import { describe, expect, it } from "vitest"

import { randomFrom } from "../test/random.ts"
import { bytesOf, textOf } from "./bytes.ts"
import { charsetFacts, charsetNamed, declaredCharset } from "./charset.ts"
import { decodeField, formatForm } from "./form.ts"
import { codingsOf, readHead, valuesOf } from "./head.ts"
import { formatJson } from "./json.ts"
import { formatMarkup, markupParts } from "./markup.ts"
import { readPage } from "./reading.ts"
import { runInSlices } from "./slices.ts"
import {
  formTree,
  jsonTree,
  markupTree,
  MAX_NODES,
  visibleNodes,
} from "./tree.ts"

function finish<Result>(work: Generator<undefined, Result>): Result {
  for (;;) {
    const step = work.next()
    if (step.done) return step.value
  }
}

const pretty = (text: string) => {
  const { bytes, brokenAt } = finish(formatJson(bytesOf(text)))
  return { text: textOf(bytes), brokenAt }
}
const withoutSpace = (text: string) => text.replace(/\s+/g, "")

/** Work on hostile input must take time in proportion to its size, and little of it. */
function expectFast(work: () => unknown, limit = 3_000) {
  const start = performance.now()
  work()
  expect(performance.now() - start).toBeLessThan(limit)
}

describe("JSON", () => {
  it("indents values and keeps their exact spelling", () => {
    expect(
      pretty('{"a":[1,{"b":null}],"a":1e999,"n":12345678901234567890,"e":{}}')
    ).toEqual({
      text: '{\n  "a": [\n    1,\n    {\n      "b": null\n    }\n  ],\n  "a": 1e999,\n  "n": 12345678901234567890,\n  "e": {}\n}',
      brokenAt: null,
    })
    expect(pretty(' "x" ')).toEqual({ text: '"x"', brokenAt: null })
  })

  it("keeps bytes that are not text", () => {
    const input = Uint8Array.of(0x5b, 0x22, 0xff, 0x22, 0x5d)
    const { bytes } = finish(formatJson(input))
    expect([...bytes]).toEqual([
      0x5b, 0x0a, 0x20, 0x20, 0x22, 0xff, 0x22, 0x0a, 0x5d,
    ])
  })

  it("shows the rest unchanged where the format breaks", () => {
    for (const [text, brokenAt] of [
      ['{"a":1,}', 7],
      ["[1 2]", 3],
      ['{"a" 1}', 5],
      ["[1]]", 3],
      ["{]", 1],
      ["nope", 0],
      ['["open', 1],
      ["[1", 2],
      ["", 0],
      ["{} {}", 3],
    ] as const) {
      const result = pretty(text)
      expect(result.brokenAt, text).toBe(brokenAt)
      expect(withoutSpace(result.text), text).toBe(withoutSpace(text))
    }
  })

  it("agrees with the JSON parser on random input and loses nothing", () => {
    const random = randomFrom(21)
    const pieces = ["{", "}", "[", "]", ",", ":", '"a"', "1", "true", " ", '"']
    for (let round = 0; round < 4_000; round += 1) {
      const text = Array.from(
        { length: 1 + random(8) },
        () => pieces[random(pieces.length)] ?? ""
      ).join("")
      let isValid = true
      try {
        JSON.parse(text)
      } catch {
        isValid = false
      }
      const result = pretty(text)
      // Numbers are read loosely, so only `11` and the like could differ, and both accept those.
      expect(result.brokenAt === null, text).toBe(isValid)
      expect(withoutSpace(result.text)).toBe(withoutSpace(text))
    }
  })

  it("survives a million open brackets", () => {
    const deep = bytesOf("[".repeat(1_000_000))
    expectFast(() => {
      const { bytes } = finish(formatJson(deep))
      expect(bytes.length).toBeLessThan(70_000_000)
    })
    expectFast(() => finish(jsonTree(deep)))
  })
})

describe("trees", () => {
  it("lists JSON with repeated keys and exact numbers", () => {
    const { nodes, isBroken } = finish(
      jsonTree(bytesOf('{"a":{"b":[1,2]},"a":1.0,"__proto__":"x"}'))
    )
    expect(isBroken).toBe(false)
    expect(
      nodes.map(({ depth, name, value, size, end }) => [
        depth,
        name,
        value,
        size,
        end,
      ])
    ).toEqual([
      [0, null, null, 3, 7],
      [1, "a", null, 1, 5],
      [2, "b", null, 2, 5],
      [3, null, "1", 0, 4],
      [3, null, "2", 0, 5],
      [1, "a", "1.0", 0, 6],
      [1, "__proto__", '"x"', 0, 7],
    ])
  })

  it("hides what is inside a collapsed node", () => {
    const tree = finish(jsonTree(bytesOf('{"a":{"b":1},"c":2}')))
    expect(visibleNodes(tree, new Set())).toEqual([0, 1, 2, 3])
    expect(visibleNodes(tree, new Set([1]))).toEqual([0, 1, 3])
    expect(visibleNodes(tree, new Set([0]))).toEqual([0])
  })

  it("says when it is cut or broken", () => {
    const large = bytesOf(`[${"1,".repeat(MAX_NODES + 10)}1]`)
    const { nodes, isCut } = finish(jsonTree(large))
    expect([nodes.length, isCut]).toEqual([MAX_NODES, true])
    expect(finish(jsonTree(bytesOf("[1"))).isBroken).toBe(true)
  })

  it("reads markup and forms", () => {
    const { nodes } = finish(
      markupTree(bytesOf('<A x="1>2"><b/>hi<br></p></a><i>'))
    )
    expect(nodes.map(({ depth, name, value }) => [depth, name, value])).toEqual(
      [
        [0, "a", 'x="1>2"'],
        [1, "b", null],
        [1, null, "hi"],
        [1, "br", null],
        [0, "i", null],
      ]
    )
    const form = finish(formTree(bytesOf("a=1&a=%3Cb%3E+c&&d&=e&f=%zz")))
    expect(form.nodes.map(({ name, value }) => [name, value])).toEqual([
      ["a", "1"],
      ["a", "<b> c"],
      ["d", ""],
      ["", "e"],
      ["f", "%zz"],
    ])
  })
})

describe("markup", () => {
  it("covers every byte once, whatever the input", () => {
    const random = randomFrom(4)
    const pieces = "<|>|/|!|--|-->|<!--|a|script|</script|\"|'| |=|?|\r".split(
      "|"
    )
    for (let round = 0; round < 3_000; round += 1) {
      const text = Array.from(
        { length: random(14) },
        () => pieces[random(pieces.length)] ?? ""
      ).join("")
      const bytes = bytesOf(text)
      let at = 0
      for (const { start, end } of markupParts(bytes)) {
        expect(start, text).toBe(at)
        expect(end, text).toBeGreaterThan(start)
        at = end
      }
      expect(at, text).toBe(bytes.length)
    }
  })

  it("formats tags without touching scripts", () => {
    const { bytes } = finish(
      formatMarkup(
        bytesOf("<div><p>a</p><script>if (a<b) {}</script><br></div>")
      )
    )
    expect(textOf(bytes)).toBe(
      "<div>\n  <p>\n    a\n  </p>\n  <script>\n    if (a<b) {}\n  </script>\n  <br>\n</div>"
    )
  })

  it("stays linear when nothing ever ends", () => {
    for (const piece of ["<", '<a "', "<!--", "<script>", "</", "<a>", "<p "]) {
      const bytes = bytesOf(piece.repeat(1_000_000 / piece.length))
      expectFast(() => finish(formatMarkup(bytes)))
      expectFast(() => finish(readPage(bytes)))
    }
  })
})

describe("the reading view", () => {
  it("keeps text and drops everything that could act", () => {
    const page = finish(
      readPage(
        bytesOf(
          `<title>Hi &amp; bye</title><style>x{}</style><h1 onclick=x>Head</h1>
           <p>One <b>two</b> &lt;script&gt; &#x202E;</p>
           <script>alert(1)</script><iframe src=//e.test>in</iframe>
           <a href="javascript:alert(1)">Click</a>
           <img src=https://e.test/x.png onerror=alert(1) alt=Logo>
           <form><input type=password name=pw></form><svg><p>no</p></svg>`
        )
      )
    )
    expect(page).toEqual({
      title: "Hi & bye",
      isCut: false,
      blocks: [
        { kind: "heading", text: "Head" },
        { kind: "text", text: "One two <script> \u202E" },
        { kind: "text", text: "Click" },
        { kind: "link", text: "javascript:alert(1)" },
        { kind: "image", text: "Logo https://e.test/x.png" },
        { kind: "field", text: "password pw" },
      ],
    })
  })

  it("stops at its limit", () => {
    const page = finish(readPage(bytesOf("<p>x</p>".repeat(5_000))))
    expect([page.blocks.length, page.isCut]).toEqual([2_000, true])
  })
})

describe("forms", () => {
  it("decodes only valid escapes", () => {
    expect(textOf(decodeField(bytesOf("a+%41%4%zz%")))).toBe("a A%4%zz%")
    expect(textOf(finish(formatForm(bytesOf("a=1&b=2&"))).bytes)).toBe(
      "a=1&\nb=2&\n"
    )
  })
})

describe("heads", () => {
  it("keeps order, repeats and strange lines", () => {
    const head = readHead(
      bytesOf("GET / HTTP/1.1\r\nA: 1\na:2\r\nnothing\r\n:path: /x\r\n\r\n")
    )
    expect(head.start).toBe("GET / HTTP/1.1")
    expect(head.headers.map(({ name, value }) => [name, value])).toEqual([
      ["A", "1"],
      ["a", "2"],
      ["", "nothing"],
      [":path", "/x"],
    ])
    expect(valuesOf(head, "A")).toEqual(["1", "2"])
  })

  it("reads 10,000 headers quickly", () => {
    const head = bytesOf(`GET / HTTP/1.1\r\n${"X-Y: z\r\n".repeat(10_000)}`)
    expectFast(() => expect(readHead(head).headers).toHaveLength(10_000), 500)
  })

  it("lists the codings of a body", () => {
    const head = readHead(
      bytesOf(
        "HTTP/1.1 200 OK\r\nContent-Encoding: GZIP, br\r\nTransfer-Encoding: chunked\r\n"
      )
    )
    expect(codingsOf(head)).toEqual(["gzip", "br", "chunked"])
  })
})

describe("character sets", () => {
  it("keeps what is declared apart from what is found", () => {
    const facts = charsetFacts('text/html; charset="latin1"', bytesOf("é"))
    expect(facts).toEqual({
      declared: "latin1",
      detected: "utf-8",
      suggested: "windows-1252",
    })
    expect(charsetFacts(null, Uint8Array.of(0xff, 0xfe, 0x61, 0))).toEqual({
      declared: null,
      detected: "utf-16le",
      suggested: "utf-16le",
    })
    expect(charsetFacts("text/html; charset=nonsense", bytesOf("a"))).toEqual({
      declared: "nonsense",
      detected: null,
      suggested: "utf-8",
    })
  })

  it("knows the usual names and rejects others", () => {
    expect(charsetNamed("Shift-JIS")).toBe("shift_jis")
    expect(charsetNamed("iso-2022-jp")).toBeNull()
    expect(charsetNamed("\u202E")).toBeNull()
    expect(declaredCharset("text/html")).toBeNull()
  })
})

describe("slices", () => {
  it("gives the window its turn and can be stopped", async () => {
    const forever = function* (): Generator<undefined, never> {
      for (;;) yield
    }
    const stop = new AbortController()
    setTimeout(() => stop.abort(new Error("stopped")), 30)
    await expect(runInSlices(forever(), stop.signal)).rejects.toThrow("stopped")
  })
})
