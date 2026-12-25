import type { ReactNode } from "react"

import { pictureOf } from "../data/pictures.ts"

const THEMES = ["dark", "light"] as const

/**
 * A picture of the app with its caption. It is only shown, and does nothing when clicked.
 *
 * @param props.name Name in `src/data/pictures.ts`.
 * @param props.sizes How wide the picture is shown, as in the `sizes` attribute of an image.
 * @param props.children The caption.
 */
export function Figure(props: {
  name: string
  sizes: string
  className?: string
  children: ReactNode
}) {
  const { text, width, height, small, large } = pictureOf(props.name)
  return (
    <figure className={props.className ?? "figure"}>
      {THEMES.map((theme) => (
        <div key={theme} className={`picture only-${theme}`}>
          <img
            src={small(theme)}
            srcSet={`${small(theme)} ${width}w, ${large(theme)} ${width * 2}w`}
            sizes={props.sizes}
            width={width}
            height={height}
            loading="lazy"
            decoding="async"
            alt={text}
          />
        </div>
      ))}
      <figcaption>{props.children}</figcaption>
    </figure>
  )
}
