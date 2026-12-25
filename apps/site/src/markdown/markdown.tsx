/**
 * Turns Markdown into elements.
 *
 * Nothing is passed through as HTML. Anything without a rule here, such as raw HTML or an image,
 * fails the build.
 */

import { Marked, type Token, type Tokens } from "marked"
import { Fragment, type ReactNode } from "react"

import { CodeBlock } from "../components/code-block.tsx"
import type { Article, Heading } from "../content/pages.ts"
import { href } from "../href.ts"
import type { Highlight } from "./highlight.ts"

const CALLOUT = /^\[!([A-Z]+)\][ \t]*(?:\n|$)/

const CALLOUTS = new Map([
  ["NOTE", "Note"],
  ["WARNING", "Warning"],
])

const marked = new Marked({ gfm: true })

interface Context {
  highlight: Highlight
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
    nextHeading: () => {
      const heading = headings.next().value
      if (heading === undefined) throw new Error("a heading is not at the top")
      return heading
    },
  }
  return <>{renderBlocks(props.page.tokens, context)}</>
}

function renderBlocks(tokens: readonly Token[], context: Context): ReactNode[] {
  return tokens.map((token, index) => (
    <Fragment key={index}>{renderBlock(token, context)}</Fragment>
  ))
}

function renderBlock(token: Token, context: Context): ReactNode {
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
      return renderTable(token as Tokens.Table)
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
  const body = marked.lexer(token.text.slice(match[0].length))
  return (
    <div className="callout" data-kind={match[1].toLowerCase()} role="note">
      <p className="callout-label">{label}</p>
      {renderBlocks(body, context)}
    </div>
  )
}

function renderTable({ header, rows, align }: Tokens.Table): ReactNode {
  const alignment = (index: number) =>
    align[index] === "right" ? { className: "is-right" } : {}
  return (
    // A region that scrolls must be reachable by keyboard.
    <div className="table-box" role="region" aria-label="Table" tabIndex={0}>
      <table>
        <thead>
          <tr>
            {header.map((cell, index) => (
              <th key={index} scope="col" {...alignment(index)}>
                {renderInline(cell.tokens)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row, rowIndex) => (
            <tr key={rowIndex}>
              {row.map((cell, index) => (
                <td key={index} {...alignment(index)}>
                  {renderInline(cell.tokens)}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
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
    case "codespan":
      return <code>{(token as Tokens.Codespan).text}</code>
    case "br":
      return <br />
    case "link": {
      const { href: address, tokens } = token as Tokens.Link
      return <a href={href(address)}>{renderInline(tokens)}</a>
    }
    default:
      throw new Error(`not supported: ${token.type} \`${token.raw.trim()}\``)
  }
}

function renderText(text: string): ReactNode {
  if (/&(?:#\d+|#x[\da-f]+|[a-z]+);/i.test(text)) {
    throw new Error(`write the character itself instead of an entity: ${text}`)
  }
  return text
}
