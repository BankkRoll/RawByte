const SHOWN_FOR = 2000

/** Copies a text, and says beside the button or link whether it worked. */
async function copy(
  text: string | Promise<string>,
  say: (result: string) => void
): Promise<void> {
  try {
    await navigator.clipboard.writeText(await text)
    say("Copied")
  } catch {
    say("Not copied")
  }
}

/** Changes the words of an element for a moment. */
function speaker(element: Element): (text: string) => void {
  const usual = element.textContent
  let timer: number | undefined
  return (text) => {
    element.setAttribute("aria-live", "polite")
    element.textContent = text
    clearTimeout(timer)
    timer = window.setTimeout(() => (element.textContent = usual), SHOWN_FOR)
  }
}

async function read(address: string): Promise<string> {
  const response = await fetch(address)
  if (!response.ok) throw new Error(`status ${response.status}`)
  return response.text()
}

/** Lets a reader copy code, the whole page as Markdown, and the address of a heading. */
export function startCopying(): void {
  for (const button of document.querySelectorAll("[data-copy]")) {
    const code = button.parentElement?.querySelector("pre")?.textContent ?? ""
    const say = speaker(button)
    button.addEventListener("click", () => void copy(code, say))
  }
  for (const button of document.querySelectorAll<HTMLElement>(
    "[data-copy-page]"
  )) {
    const say = speaker(button.querySelector("span") ?? button)
    const address = button.dataset.copyPage ?? ""
    button.addEventListener("click", () => void copy(read(address), say))
  }
  for (const link of document.querySelectorAll<HTMLAnchorElement>(".anchor")) {
    const say = speaker(link)
    // The link also works as one, so the address bar shows what was copied.
    link.addEventListener("click", () => void copy(link.href, say))
  }
}
