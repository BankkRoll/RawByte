/** Reads the theme tokens and measures WCAG contrast between them. */

type Rgb = readonly [red: number, green: number, blue: number]

/** A color in linear light, with its opacity. */
export type Color = { rgb: Rgb; alpha: number }

/**
 * Reads the custom properties of one CSS rule.
 *
 * @param css The whole stylesheet.
 * @param selector The exact selector, such as `.dark`.
 * @returns Property names without dashes, and their values.
 * @throws {Error} When the rule does not exist.
 */
export function readTokens(css: string, selector: string): Map<string, string> {
  const start = css.indexOf(`\n${selector} {`)
  if (start === -1) throw new Error(`no rule for ${selector}`)
  const body = css.slice(start, css.indexOf("\n}", start))
  return new Map(
    [...body.matchAll(/--([\w-]+):\s*([^;]+);/g)].map((match) => [
      match[1] ?? "",
      match[2] ?? "",
    ])
  )
}

/**
 * Converts `oklch(L C H / A%)` to linear sRGB, clipped to the visible range.
 *
 * @throws {Error} When the value has another form.
 */
export function parseColor(value: string): Color {
  const match = /^oklch\(([\d.]+) ([\d.]+) ([\d.]+)(?: \/ ([\d.]+)%)?\)$/.exec(
    value
  )
  if (!match) throw new Error(`not an oklch color: ${value}`)
  const [lightness = 0, chroma = 0, hue = 0, alpha = 100] = match
    .slice(1)
    .map((part: string | undefined) =>
      part === undefined ? undefined : Number(part)
    )
  const radians = (hue * Math.PI) / 180
  const a = chroma * Math.cos(radians)
  const b = chroma * Math.sin(radians)
  const l = (lightness + 0.3963377774 * a + 0.2158037573 * b) ** 3
  const m = (lightness - 0.1055613458 * a - 0.0638541728 * b) ** 3
  const s = (lightness - 0.0894841775 * a - 1.291485548 * b) ** 3
  const clip = (channel: number) => Math.min(1, Math.max(0, channel))
  return {
    rgb: [
      clip(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
      clip(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
      clip(-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s),
    ],
    alpha: alpha / 100,
  }
}

/** Measures the WCAG contrast ratio of a color drawn over an opaque one. */
export function contrast(front: Color, back: Color): number {
  const encode = (channel: number) =>
    channel <= 0.0031308
      ? channel * 12.92
      : 1.055 * channel ** (1 / 2.4) - 0.055
  const decode = (channel: number) =>
    channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4
  const luminance = ([red, green, blue]: Rgb) =>
    0.2126 * red + 0.7152 * green + 0.0722 * blue
  const mix = (index: 0 | 1 | 2) =>
    decode(
      encode(front.rgb[index]) * front.alpha +
        encode(back.rgb[index]) * (1 - front.alpha)
    )
  const first = luminance([mix(0), mix(1), mix(2)])
  const second = luminance(back.rgb)
  return (Math.max(first, second) + 0.05) / (Math.min(first, second) + 0.05)
}
