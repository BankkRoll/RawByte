import { keysOf } from "../markdown/plain-text.ts"

/**
 * Keys to press together.
 *
 * @param props.text Names joined by `+`. `Mod` is Cmd on a Mac and Ctrl elsewhere.
 */
export function Keys({ text }: { text: string }) {
  if (!text.includes("Mod")) return <kbd>{text}</kbd>
  return (
    <>
      <kbd className="only-other-system">{keysOf(text)}</kbd>
      <kbd className="only-mac">{text.replace("Mod", "Cmd")}</kbd>
    </>
  )
}
