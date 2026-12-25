import { SAMPLES, type QuerySample } from "../data/samples.ts"

const MEANINGS = [
  "Server errors from one host whose body mentions a trace",
  "Slow writes, without images",
  "Refused requests to the API in the last day",
]

/** Queries as the parser reads them, with two mistakes and their corrections. */
export function Queries() {
  const good = SAMPLES.queries.filter((query) => query.formatted !== undefined)
  const bad = SAMPLES.queries.filter((query) => query.message !== undefined)
  return (
    <div className="queries">
      <dl>
        {good.map((query, index) => (
          <div key={query.text}>
            <dt>
              <code>{query.text}</code>
            </dt>
            <dd>{MEANINGS[index]}</dd>
          </div>
        ))}
      </dl>
      <h4>When a query is wrong, the parser marks it and offers a fix</h4>
      {bad.map((query) => (
        <Mistake key={query.text} query={query} />
      ))}
    </div>
  )
}

function Mistake({ query }: { query: QuerySample }) {
  const { text, start = 0, end = 0, message, fix } = query
  return (
    <div className="mistake">
      <code>
        {text.slice(0, start)}
        <mark>{text.slice(start, end)}</mark>
        {text.slice(end)}
      </code>
      <p>{message}</p>
      {fix && (
        <p className="fix">
          <span>Fix</span> <code>{fix}</code>
        </p>
      )}
    </div>
  )
}

/** One chain with the output of every step, and a request with a secret in it. */
export function Transforms() {
  const { chain, template } = SAMPLES.transforms
  return (
    <div className="transforms">
      <ol className="chain">
        <li>
          <span>input</span>
          <code>{chain.input}</code>
        </li>
        {chain.outputs.map((step) => (
          <li key={step.transform}>
            <span>{step.transform}</span>
            <code>{step.output}</code>
          </li>
        ))}
      </ol>
      <h4>Secrets stay labels until the bytes are sent</h4>
      <dl className="template">
        <dt>You write</dt>
        <dd>
          <pre tabIndex={0}>{template.text}</pre>
        </dd>
        <dt>Screens and agents see</dt>
        <dd>
          <pre tabIndex={0}>{template.shown}</pre>
        </dd>
      </dl>
    </div>
  )
}
