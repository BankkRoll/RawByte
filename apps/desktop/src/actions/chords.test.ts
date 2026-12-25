import { describe, expect, it } from "vitest"

import { chordOf, displayChord, isReserved, typesText } from "./chords.ts"

const press = (
  key: string,
  code: string,
  modifiers: Partial<{
    ctrlKey: boolean
    metaKey: boolean
    altKey: boolean
    shiftKey: boolean
    isComposing: boolean
    getModifierState: (key: string) => boolean
  }> = {}
) => ({
  key,
  code,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  shiftKey: false,
  ...modifiers,
})

describe("chordOf", () => {
  it("maps Mod to Ctrl or Cmd and ignores the other one", () => {
    const ctrl = press("k", "KeyK", { ctrlKey: true })
    const cmd = press("k", "KeyK", { metaKey: true })
    expect(chordOf(ctrl, "windows")).toBe("Mod+K")
    expect(chordOf(cmd, "macos")).toBe("Mod+K")
    expect(chordOf(cmd, "windows")).toBeNull()
    expect(chordOf(ctrl, "macos")).toBeNull()
  })

  it("orders modifiers and keeps Shift for letters and named keys", () => {
    const all = { ctrlKey: true, altKey: true, shiftKey: true }
    expect(chordOf(press("F", "KeyF", all), "linux")).toBe("Mod+Alt+Shift+F")
    expect(chordOf(press("Tab", "Tab", { shiftKey: true }), "linux")).toBe(
      "Shift+Tab"
    )
  })

  it("finds a symbol wherever the layout puts it", () => {
    expect(chordOf(press("/", "Slash"), "windows")).toBe("/")
    expect(chordOf(press("/", "Digit7", { shiftKey: true }), "windows")).toBe(
      "/"
    )
    expect(chordOf(press(",", "Comma", { ctrlKey: true }), "windows")).toBe(
      "Mod+,"
    )
  })

  it("uses the physical key for digits and other alphabets", () => {
    const ctrl = { ctrlKey: true }
    expect(chordOf(press("&", "Digit1", ctrl), "linux")).toBe("Mod+1")
    expect(chordOf(press("л", "KeyK", ctrl), "linux")).toBe("Mod+K")
  })

  it("ignores modifiers alone, composition and AltGr", () => {
    expect(
      chordOf(press("Control", "ControlLeft", { ctrlKey: true }), "linux")
    ).toBeNull()
    expect(
      chordOf(press("a", "KeyA", { isComposing: true }), "linux")
    ).toBeNull()
    expect(
      chordOf(
        press("@", "KeyQ", {
          ctrlKey: true,
          altKey: true,
          getModifierState: (key) => key === "AltGraph",
        }),
        "windows"
      )
    ).toBeNull()
  })
})

describe("typesText", () => {
  it("separates typing from commands", () => {
    expect(["/", "F", "Shift+F", "Enter", "Space"].every(typesText)).toBe(true)
    expect(["Mod+F", "Alt+F", "F5", "Shift+F5", "Escape"].some(typesText)).toBe(
      false
    )
  })
})

describe("displayChord", () => {
  it("follows each system", () => {
    expect(displayChord("Mod+Shift+F", "windows")).toBe("Ctrl+Shift+F")
    expect(displayChord("Mod+Shift+F", "macos")).toBe("⇧⌘F")
    expect(displayChord("Mod+Plus", "linux")).toBe("Ctrl++")
    expect(displayChord("Mod+Shift+Escape", "linux")).toBe("Ctrl+Shift+Esc")
  })
})

describe("isReserved", () => {
  it("knows that Windows opens Task Manager with Ctrl+Shift+Esc", () => {
    expect(isReserved("Mod+Shift+Escape", "windows")).toBe(true)
    expect(isReserved("Mod+Shift+Escape", "linux")).toBe(false)
  })
})
