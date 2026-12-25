import type { Highlight } from "../markdown/highlight.ts"

/** Code with colors and a copy button. The button appears only when scripts run. */
export function CodeBlock(props: {
  code: string
  language: string
  highlight: Highlight
}) {
  const lines = props.highlight(props.code, props.language)
  return (
    <div className="code">
      <pre tabIndex={0}>
        <code>
          {lines.map((line, index) => (
            <span key={index}>
              {line.map((part, position) =>
                part.kind === "" ? (
                  part.text
                ) : (
                  <span key={position} className={`token-${part.kind}`}>
                    {part.text}
                  </span>
                )
              )}
              {index < lines.length - 1 && "\n"}
            </span>
          ))}
        </code>
      </pre>
      <button type="button" className="copy needs-script" data-copy>
        Copy
      </button>
    </div>
  )
}
