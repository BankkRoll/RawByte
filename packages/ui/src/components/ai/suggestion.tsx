/** Ready-made messages to begin with. A press puts one into the input and sends nothing. */
export function Suggestions({
  label,
  suggestions,
  onChoose,
}: {
  label: string
  suggestions: readonly string[]
  onChoose: (text: string) => void
}) {
  return (
    <ul
      data-slot="suggestions"
      aria-label={label}
      className="flex w-full min-w-0 flex-col border-t"
    >
      {suggestions.map((text) => (
        <li key={text} className="border-b">
          <button
            type="button"
            className="min-h-(--row-height) w-full cursor-pointer px-3 py-1 text-left text-xs/5 outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
            onClick={() => onChoose(text)}
          >
            {text}
          </button>
        </li>
      ))}
    </ul>
  )
}
