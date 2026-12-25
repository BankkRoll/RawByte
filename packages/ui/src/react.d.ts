import "react"

declare module "react" {
  /** Lets components pass custom properties to their styles without a cast. */
  interface CSSProperties extends Record<
    `--${string}`,
    string | number | undefined
  > {}
}
