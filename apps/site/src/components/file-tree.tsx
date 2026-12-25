/**
 * Files and folders of a `tree` code block. Two spaces go one level deeper, a folder ends with a
 * slash, and the text after `#` explains the entry.
 */
export function FileTree({ text }: { text: string }) {
  return (
    <ul className="tree">
      {text.split("\n").map((line, index) => {
        const [entry = "", note] = line.split(/\s+# /)
        const depth = (entry.length - entry.trimStart().length) / 2
        if (!Number.isInteger(depth) || depth > 4 || entry.trim() === "") {
          throw new Error(`cannot read this line of the tree: ${line}`)
        }
        return (
          <li key={index} data-depth={depth}>
            <code>{entry.trim()}</code>
            {note !== undefined && <span>{note}</span>}
          </li>
        )
      })}
    </ul>
  )
}
