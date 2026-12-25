/** The keys of the site, their list, and the switch that turns single keys off. */

import { closeFromOutside, make } from "./dom.ts"
import { recall, remember } from "./storage.ts"

const SETTING = "single-keys"

const KEYS = [
  ["Ctrl+K", "Search. Cmd+K on a Mac"],
  ["/", "Search"],
  ["N", "Next page"],
  ["P", "Previous page"],
  ["?", "This list"],
] as const

const IN_LISTS = [
  ["Up, Down", "Move through the list of pages"],
  ["Right, Left", "Open or close a section"],
] as const

const areSingleKeysOn = () => recall(SETTING) !== "off"

/** Calls back for each key that is not typed into a field and not meant for an open dialog. */
export function onKey(handle: (event: KeyboardEvent) => void): void {
  document.addEventListener("keydown", (event) => {
    const { target } = event
    const isTyping =
      target instanceof HTMLElement &&
      target.matches("input:not([type=radio], [type=checkbox]), textarea")
    const isInDialog = document.querySelector("dialog[open]") !== null
    if (event.defaultPrevented || isInDialog) return
    // Ctrl+K is no text, so it also works in a field.
    if (isTyping && !event.ctrlKey && !event.metaKey) return
    handle(event)
  })
}

/** Whether this is one letter or sign without Ctrl, Cmd or Alt, and such keys are on. */
export const isSingleKey = (event: KeyboardEvent, key: string): boolean =>
  event.key.toLowerCase() === key &&
  !event.ctrlKey &&
  !event.metaKey &&
  !event.altKey &&
  areSingleKeysOn()

/** Connects the list of keys, and the keys for the pages before and after this one. */
export function startKeys(): void {
  let dialog: HTMLDialogElement | undefined
  const open = () => {
    dialog ??= createDialog()
    dialog.showModal()
  }
  for (const button of document.querySelectorAll("[data-open-keys]")) {
    button.addEventListener("click", open)
  }
  onKey((event) => {
    if (isSingleKey(event, "?")) open()
    else if (isSingleKey(event, "n")) follow("next")
    else if (isSingleKey(event, "p")) follow("prev")
  })
}

function follow(relation: "next" | "prev"): void {
  document.querySelector<HTMLAnchorElement>(`.pager [rel=${relation}]`)?.click()
}

function createDialog(): HTMLDialogElement {
  const close = make("button", { type: "button" }, "Close")
  const box = make("input", { type: "checkbox" })
  const dialog = make(
    "dialog",
    { id: "site-keys", "aria-labelledby": "site-keys-title" },
    make(
      "div",
      { class: "dialog-head" },
      make("h2", { id: "site-keys-title" }, "Keyboard"),
      close
    ),
    list("On every page", KEYS),
    list("In the list of pages", IN_LISTS),
    make("label", {}, box, "Use keys without Ctrl or Cmd")
  )
  box.checked = areSingleKeysOn()
  box.addEventListener("change", () =>
    remember(SETTING, box.checked ? "on" : "off")
  )
  close.addEventListener("click", () => dialog.close())
  closeFromOutside(dialog)
  document.body.append(dialog)
  return dialog
}

function list(
  title: string,
  rows: readonly (readonly [string, string])[]
): HTMLElement {
  return make(
    "section",
    {},
    make("h3", {}, title),
    make(
      "dl",
      {},
      ...rows.map(([keys, text]) =>
        make(
          "div",
          {},
          make("dt", {}, make("kbd", {}, keys)),
          make("dd", {}, text)
        )
      )
    )
  )
}
