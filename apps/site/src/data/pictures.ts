/**
 * The pictures of the app. `build/pictures.ts` takes them, and each page says in a caption that the
 * data in them is made up.
 */

import { href } from "../href.ts"
import sizes from "./picture-sizes.json"

/** Size of each picture in CSS pixels, written by `build/pictures.ts`. */
export type PictureSizes = Record<
  string,
  Size & {
    /** The same scene in a window as wide as a phone. */
    phone: Size
  }
>

interface Size {
  width: number
  height: number
}

const TEXTS = {
  overview:
    "The whole window of Rawbyte, with the areas on the left and the state of the engine at the bottom. It shows the Traffic area. A query filters the table to JSON requests of one host. The first row is selected, and its message is shown below the table.",
  traffic:
    "The Traffic area. A query filters the table to JSON requests of one host. The first row is selected, and its message is shown below the table.",
  details:
    "The Details tab below the table in Traffic. It shows how long each phase of the request took, the connection, the TLS version and certificate, and the program that sent the request.",
  decoder:
    "The Decoder. One Base64 step has turned an encoded value into JSON, and formatting the JSON is suggested as the next step.",
  agent:
    "A conversation with the agent. It lists the tools that it used, names an order that the wrong buyer can read, and suggests the next steps.",
  welcome:
    "The first step of the welcome screen, with links to the terms of service and the privacy policy and a box to accept them.",
} as const

/** Name of a picture. */
export type PictureName = keyof typeof TEXTS

/** One picture in both themes. */
export interface Picture {
  /** Says what can be seen, for people who cannot see it. */
  text: string
  width: number
  height: number
  /** Address in the size of the window. */
  small: (theme: "dark" | "light") => string
  /** Address with twice as many pixels. */
  large: (theme: "dark" | "light") => string
  /** The picture for phones, with twice as many pixels as its size says. */
  phone: Size & { file: (theme: "dark" | "light") => string }
}

/**
 * Finds a picture.
 *
 * @throws {Error} When there is none with this name.
 */
export function pictureOf(name: string): Picture {
  const text = (TEXTS as Record<string, string>)[name]
  const size = (sizes as PictureSizes)[name]
  if (text === undefined || size === undefined) {
    throw new Error(
      `unknown picture ${name}, use one of: ${Object.keys(TEXTS).join(", ")}`
    )
  }
  const file = (theme: string, scale: string) =>
    href(`/pictures/${name}-${theme}${scale}.webp`)
  return {
    text,
    ...size,
    small: (theme) => file(theme, ""),
    large: (theme) => file(theme, "@2x"),
    phone: { ...size.phone, file: (theme) => file(theme, "-phone@2x") },
  }
}
