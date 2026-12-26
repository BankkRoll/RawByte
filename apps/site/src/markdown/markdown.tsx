/**
 * Turns Markdown into elements.
 *
 * Nothing is passed through as HTML. Anything without a rule here, such as raw HTML or an image,
 * fails the build.
 */

import type { Token, Tokens } from "marked"
import { Fragment, type ReactNode } from "react"

import { CodeBlock } from "../components/code-block.tsx"
import { Figure } from "../components/figure.tsx"
import { FileTree } from "../components/file-tree.tsx"
import { Filter } from "../components/filter.tsx"
import { Keys } from "../components/keys.tsx"
import { Tabs } from "../components/tabs.tsx"
import type { Article, Heading } from "../content/pages.ts"
import { diagramOf } from "../diagrams/index.tsx"
import { href } from "../href.ts"
import type { Highlight } from "./highlight.ts"
import { isPart, readMarkdown, SYSTEMS, type PartToken } from "./parts.ts"
import { collapse, plainText } from "./plain-text.ts"

const CALLOUT = /^\[!([A-Z]+)\][ \t]*(?:\n|$)/

const CALLOUTS = new Map([
  ["NOTE", "Note"],
  ["WARNING", "Warning"],
])

/** A table with more rows gets a field that filters it. */
const LONG_TABLE = 15
/** Longer code may be broken in a table. */
const LONG_CODE = 28
/** Longer names and addresses may wrap between their parts. */
const LONG_NAME = 16
const FIGURE_SIZES = "(width >= 80rem) 45rem, (width >= 60rem) 60vw, 94vw"

interface Context {
  highlight: Highlight
  /** Text of the last heading, which names the table or tabs after it. */
  subject: string
  /** Whether a filter already stands above. */
  isFiltered: boolean
  /** Numbers for the parts that need an address of their own. */
  ids: Iterator<number, never>
  /** Takes the next heading of the page, in reading order. */
  nextHeading: () => Heading
}

/** The body of one page. */
export function Markdown(props: {
  page: Pick<Article, "tokens" | "headings">
  highlight: Highlight
}) {
  const headings = props.page.headings.values()
  const context: Context = {
    highlight: props.highlight,
    subject: "This page",
    isFiltered: false,
    ids: countUp(),
    nextHeading: () => {
      const heading = headings.next().value
      if (heading === undefined) throw new Error("a heading is not at the top")
      context.subject = heading.text
      return heading
    },
  }
  return <>{renderBlocks(props.page.tokens, context)}</>
}

function* countUp(): Generator<number, never> {
  for (let next = 1; ; next += 1) yield next
}

function renderBlocks(tokens: readonly Token[], context: Context): ReactNode[] {
  return tokens.map((token, index) => (
    <Fragment key={index}>{renderBlock(token, context)}</Fragment>
  ))
}

function renderBlock(token: Token, context: Context): ReactNode {
  if (isPart(token)) return renderPart(token, context)
  switch (token.type) {
    case "space":
    case "def":
      return null
    case "hr":
      return <hr />
    case "heading":
      return renderHeading(token as Tokens.Heading, context)
    case "paragraph":
      return <p>{renderInline((token as Tokens.Paragraph).tokens)}</p>
    case "text": {
      const { tokens, text } = token as Tokens.Text
      return tokens === undefined ? renderText(text) : renderInline(tokens)
    }
    case "code": {
      const { text, lang } = token as Tokens.Code
      const language = lang?.split(/\s/)[0] ?? ""
      if (language === "tree") return <FileTree text={text} />
      return (
        <CodeBlock
          code={text}
          language={language}
          highlight={context.highlight}
        />
      )
    }
    case "blockquote":
      return renderQuote(token as Tokens.Blockquote, context)
    case "list": {
      const { ordered, start, items } = token as Tokens.List
      const children = items.map((item, index) => {
        if (item.task) throw new Error("task lists are not supported")
        return <li key={index}>{renderBlocks(item.tokens, context)}</li>
      })
      return ordered ? (
        <ol {...(typeof start === "number" && start !== 1 ? { start } : {})}>
          {children}
        </ol>
      ) : (
        <ul>{children}</ul>
      )
    }
    case "table":
      return renderTable(token as Tokens.Table, context)
    default:
      throw new Error(`not supported: ${token.type} \`${token.raw.trim()}\``)
  }
}

function renderHeading(token: Tokens.Heading, context: Context): ReactNode {
  const { id, text } = context.nextHeading()
  const Tag = token.depth === 2 ? "h2" : "h3"
  return (
    <Tag id={id}>
      {renderInline(token.tokens)}
      <a className="anchor" href={`#${id}`} aria-label={`Link to: ${text}`}>
        #
      </a>
    </Tag>
  )
}

function renderQuote(token: Tokens.Blockquote, context: Context): ReactNode {
  const match = CALLOUT.exec(token.text)
  if (match?.[1] === undefined) {
    return <blockquote>{renderBlocks(token.tokens, context)}</blockquote>
  }
  const label = CALLOUTS.get(match[1])
  if (label === undefined) throw new Error(`unknown callout ${match[1]}`)
  const body = readMarkdown(token.text.slice(match[0].length))
  return (
    <div className="callout" data-kind={match[1].toLowerCase()} role="note">
      <p className="callout-label">{label}</p>
      {renderBlocks(body, context)}
    </div>
  )
}

function renderPart(part: PartToken, context: Context): ReactNode {
  const { name, label, tokens } = part
  switch (name) {
    case "steps":
      return (
        <ol className="steps">
          {byHeading(tokens).map((step, index) => (
            <li key={index}>{renderBlocks(step, context)}</li>
          ))}
        </ol>
      )
    case "tabs": {
      const tabs = tokens.filter((token) => token.type !== "space")
      return (
        <Tabs id={`tabs-${context.ids.next().value}`} label={context.subject}>
          {SYSTEMS.map((system, index) => {
            const tab = tabs[index]
            if (!tab || !isPart(tab) || tab.label !== system) {
              throw new Error(`tabs needs one tab each: ${SYSTEMS.join(", ")}`)
            }
            return renderBlocks(tab.tokens, context)
          })}
        </Tabs>
      )
    }
    case "tab":
      throw new Error("a tab belongs into tabs")
    case "result":
      return (
        <div className="result" role="note">
          <p className="part-label">You should see</p>
          {renderBlocks(tokens, context)}
        </div>
      )
    case "facts":
      return <dl className="facts">{listOf(tokens).map(renderFact)}</dl>
    case "pair": {
      const [first, second, ...others] = tokens.filter(
        (token): token is Tokens.Code => token.type === "code"
      )
      const [left, right] = label.split(" | ")
      if (!first || !second || others.length > 0 || !left || !right) {
        throw new Error("pair needs two names and two code blocks")
      }
      return (
        <div className="pair">
          {[
            { title: left, code: first },
            { title: right, code: second },
          ].map(({ title, code }) => (
            <div key={title}>
              <p className="part-label">{title}</p>
              {renderBlock(code, context)}
            </div>
          ))}
        </div>
      )
    }
    case "details":
      return (
        <details className="more">
          <summary>{label}</summary>
          <div>{renderBlocks(tokens, context)}</div>
        </details>
      )
    case "figure":
      return (
        <Figure name={label} sizes={FIGURE_SIZES}>
          {renderCaption(tokens)}
        </Figure>
      )
    case "diagram": {
      const { text, drawing } = diagramOf(label)
      return (
        <figure className="diagram">
          <div role="img" aria-label={text}>
            {drawing}
          </div>
          <figcaption>{renderCaption(tokens)}</figcaption>
        </figure>
      )
    }
    case "filter": {
      context.isFiltered = true
      const groups = byHeading(tokens).map((group, index) => (
        <section key={index}>{renderBlocks(group, context)}</section>
      ))
      context.isFiltered = false
      return <Filter label={label}>{groups}</Filter>
    }
  }
}

/** Splits blocks so that each group starts with a heading. */
function byHeading(tokens: readonly Token[]): Token[][] {
  const groups: Token[][] = []
  for (const token of tokens) {
    if (token.type === "heading") groups.push([])
    else if (token.type === "space") continue
    const group = groups.at(-1)
    if (!group) throw new Error("this part must start with a heading")
    group.push(token)
  }
  return groups
}

function listOf(tokens: readonly Token[]): Tokens.ListItem[] {
  const [list, ...others] = tokens.filter((token) => token.type !== "space")
  if (list?.type !== "list" || others.length > 0) {
    throw new Error("facts needs one list")
  }
  return (list as Tokens.List).items
}

function renderFact(item: Tokens.ListItem, index: number): ReactNode {
  const block = item.tokens[0] as Tokens.Text | undefined
  const [name, ...text] = block?.tokens ?? []
  if (name?.type !== "strong") {
    throw new Error(`start this fact with a bold name: ${item.text}`)
  }
  return (
    <div key={index}>
      <dt>{renderInline((name as Tokens.Strong).tokens)}</dt>
      <dd>{renderInline(text)}</dd>
    </div>
  )
}

function renderCaption(tokens: readonly Token[]): ReactNode {
  const [caption, ...others] = tokens.filter((token) => token.type !== "space")
  if (caption?.type !== "paragraph" || others.length > 0) {
    throw new Error("a picture needs one paragraph as its caption")
  }
  return renderInline((caption as Tokens.Paragraph).tokens)
}

/** Lets another page link to one row, as in `#row-host`, when a filter holds the table. */
function addressOf([first]: Tokens.TableCell[], context: Context) {
  const name = first?.tokens[0]
  return context.isFiltered && name?.type === "codespan"
    ? { id: `row-${(name as Tokens.Codespan).text}` }
    : {}
}

function renderTable(token: Tokens.Table, context: Context): ReactNode {
  const { header, rows, align } = token
  const alignment = (index: number) =>
    align[index] === "right" ? { className: "is-right" } : {}
  const names = header.map((cell) => collapse(plainText(cell.tokens)))
  // The roles keep it a table for screen readers when a phone shows it as rows.
  const table = (
    <div
      className="table-box"
      data-columns={header.length}
      data-first={names[0]}
    >
      <table role="table" aria-label={context.subject}>
        <thead role="rowgroup">
          <tr role="row">
            {header.map((cell, index) => (
              <th
                key={index}
                role="columnheader"
                scope="col"
                {...alignment(index)}
              >
                {renderInline(cell.tokens)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody role="rowgroup">
          {rows.map((row, rowIndex) => (
            <tr key={rowIndex} role="row" {...addressOf(row, context)}>
              {row.map((cell, index) => (
                <td
                  key={index}
                  role="cell"
                  data-label={names[index]}
                  {...alignment(index)}
                >
                  <div>{renderInline(cell.tokens)}</div>
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
  return rows.length < LONG_TABLE || context.isFiltered ? (
    table
  ) : (
    <Filter label="rows">{table}</Filter>
  )
}

function renderInline(tokens: readonly Token[]): ReactNode[] {
  return tokens.map((token, index) => (
    <Fragment key={index}>{renderSpan(token)}</Fragment>
  ))
}

function renderSpan(token: Token): ReactNode {
  switch (token.type) {
    case "text": {
      const { tokens, text } = token as Tokens.Text
      return tokens === undefined ? renderText(text) : renderInline(tokens)
    }
    case "escape":
      return (token as Tokens.Escape).text
    case "strong":
      return <strong>{renderInline((token as Tokens.Strong).tokens)}</strong>
    case "em":
      return <em>{renderInline((token as Tokens.Em).tokens)}</em>
    case "del":
      return <del>{renderInline((token as Tokens.Del).tokens)}</del>
    case "codespan": {
      const { text } = token as Tokens.Codespan
      return (
        <code className={isLong(text) ? "is-long" : undefined}>
          {wrapped(text)}
        </code>
      )
    }
    case "br":
      return <br />
    case "keys":
      return <Keys text={(token as Tokens.Text).text} />
    case "link": {
      const { href: address, tokens } = token as Tokens.Link
      return <a href={href(address)}>{renderInline(tokens)}</a>
    }
    default:
      throw new Error(`not supported: ${token.type} \`${token.raw.trim()}\``)
  }
}

/** Whether a part without a space is too wide for a column of a table. */
function isLong(code: string): boolean {
  return code.split(" ").some((part) => part.length > LONG_CODE)
}

/** Lets a long name or address wrap after a separator instead of inside a word. */
function wrapped(code: string): ReactNode {
  if (code.split(" ").every((part) => part.length <= LONG_NAME)) return code
  const separator = code.includes("://")
    ? /(?<=\/)(?=[\w%])/
    : /(?<=[_./])(?=\w)/
  return code.split(separator).map((part, index) => (
    <Fragment key={index}>
      {index > 0 && <wbr />}
      {part}
    </Fragment>
  ))
}

function renderText(text: string): ReactNode {
  if (/&(?:#\d+|#x[\da-f]+|[a-z]+);/i.test(text)) {
    throw new Error(`write the character itself instead of an entity: ${text}`)
  }
  if (text.includes(":::")) throw new Error(`this part is not closed: ${text}`)
  return text
}
