/** Key combinations: reading them from events, writing them for people, and finding reserved ones. */

/** The operating systems that differ in keys. */
export type Platform = "windows" | "macos" | "linux"

/**
 * A key combination in one fixed order, such as `Mod+Alt+Shift+K`.
 *
 * `Mod` is Cmd on macOS and Ctrl elsewhere. Letters are uppercase.
 */
export type Chord = string

type KeyInput = Pick<
  KeyboardEvent,
  "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey"
> & {
  isComposing?: boolean
  getModifierState?: (key: string) => boolean
}

const MODIFIER_KEYS: ReadonlySet<string> = new Set([
  "Alt",
  "AltGraph",
  "CapsLock",
  "Control",
  "Dead",
  "Fn",
  "Meta",
  "NumLock",
  "OS",
  "Process",
  "ScrollLock",
  "Shift",
  "Unidentified",
])

/**
 * Reads the key itself, independent of layout where the layout cannot type it.
 *
 * NOTE: A Russian or Greek layout reports its own letters, so those fall back to the physical key.
 * With a modifier, digits use the physical key too, because some layouts need Shift to type them.
 */
function readKey(event: KeyInput): string | null {
  const { key, code } = event
  if (MODIFIER_KEYS.has(key)) return null
  if (event.ctrlKey || event.metaKey || event.altKey) {
    const digit = /^(?:Digit|Numpad)(\d)$/.exec(code)?.[1]
    if (digit !== undefined) return digit
  }
  if (/^[a-z]$/i.test(key)) return key.toUpperCase()
  const letter = /^Key([A-Z])$/.exec(code)?.[1]
  if (letter !== undefined) return letter
  if (key === " ") return "Space"
  if (key === "+") return "Plus"
  return key
}

/** Whether a key types a symbol, so that the layout decides if Shift is part of it. */
const isSymbol = (key: string) => key.length === 1 && !/[A-Z0-9]/.test(key)

/**
 * Reads the chord of a keyboard event.
 *
 * @returns The chord, or null for a modifier alone, text composition, or a modifier that the
 *   system keeps for itself.
 */
export function chordOf(event: KeyInput, platform: Platform): Chord | null {
  if (event.isComposing || event.getModifierState?.("AltGraph")) return null
  const isMac = platform === "macos"
  if (isMac ? event.ctrlKey : event.metaKey) return null
  const key = readKey(event)
  if (key === null) return null
  return [
    (isMac ? event.metaKey : event.ctrlKey) && "Mod",
    event.altKey && "Alt",
    event.shiftKey && !isSymbol(key) && "Shift",
    key,
  ]
    .filter(Boolean)
    .join("+")
}

/** Whether a chord would also type text, and so must not work while someone is typing. */
export function typesText(chord: Chord): boolean {
  if (/(?:^|\+)(?:Mod|Alt)\+/.test(chord)) return false
  return !/^(?:Shift\+)?(?:F\d{1,2}|Escape)$/.test(chord)
}

const KEY_LABELS: ReadonlyMap<string, string> = new Map([
  ["ArrowUp", "Up"],
  ["ArrowDown", "Down"],
  ["ArrowLeft", "Left"],
  ["ArrowRight", "Right"],
  ["Escape", "Esc"],
  ["Plus", "+"],
])

/** Writes a chord the way the system does: `Ctrl+Shift+F`, or `⇧⌘F` on macOS. */
export function displayChord(chord: Chord, platform: Platform): string {
  const parts = chord.split("+")
  const key = parts.at(-1) ?? ""
  const label = KEY_LABELS.get(key) ?? key
  if (platform === "macos") {
    return [
      parts.includes("Alt") && "⌥",
      parts.includes("Shift") && "⇧",
      parts.includes("Mod") && "⌘",
      label,
    ]
      .filter(Boolean)
      .join("")
  }
  return [...parts.slice(0, -1), label].join("+").replace("Mod", "Ctrl")
}

const RESERVED: Readonly<Record<Platform, ReadonlySet<Chord>>> = {
  windows: new Set([
    "Mod+Shift+Escape",
    "Mod+Escape",
    "Mod+Alt+Delete",
    "Mod+Alt+Tab",
    "Alt+Tab",
    "Alt+Shift+Tab",
    "Alt+Escape",
    "Alt+Shift+Escape",
    "Alt+Space",
    "Alt+F4",
  ]),
  macos: new Set([
    "Mod+Q",
    "Mod+H",
    "Mod+Alt+H",
    "Mod+M",
    "Mod+Tab",
    "Mod+Shift+Tab",
    "Mod+Space",
    "Mod+Alt+Space",
    "Mod+Alt+Escape",
    "Mod+Shift+Q",
    "Mod+Shift+3",
    "Mod+Shift+4",
    "Mod+Shift+5",
  ]),
  linux: new Set([
    "Alt+Tab",
    "Alt+Shift+Tab",
    "Alt+F2",
    "Alt+F4",
    "Mod+Alt+Delete",
    "Mod+Alt+T",
    "Mod+Alt+L",
  ]),
}

/** Whether the system takes this chord before the app can see it. */
export function isReserved(chord: Chord, platform: Platform): boolean {
  return RESERVED[platform].has(chord)
}
