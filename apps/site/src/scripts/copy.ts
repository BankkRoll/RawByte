const SHOWN_FOR = 2000

/** Lets each code block be copied, and says whether it worked. */
export function startCopyButtons(): void {
  for (const button of document.querySelectorAll("[data-copy]")) {
    const code = button.parentElement?.querySelector("pre")?.textContent ?? ""
    let timer: number | undefined
    const say = (text: string) => {
      button.textContent = text
      button.setAttribute("aria-live", "polite")
      clearTimeout(timer)
      timer = window.setTimeout(() => (button.textContent = "Copy"), SHOWN_FOR)
    }
    button.addEventListener("click", () => {
      navigator.clipboard.writeText(code).then(
        () => say("Copied"),
        () => say("Not copied")
      )
    })
  }
}
