/** The eight bits of the letter R, 01010010. The lit ones are ones. */
const BITS = [0, 1, 0, 1, 0, 0, 1, 0] as const

/** The Rawbyte mark: one byte, drawn as two rows of four bits. */
export function BrandMark() {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 23 23"
      width={23}
      height={23}
      shapeRendering="crispEdges"
    >
      {BITS.map((bit, index) => (
        <rect
          key={index}
          x={(index % 4) * 6}
          y={index < 4 ? 0 : 12}
          width={5}
          height={11}
          className={bit ? "fill-link" : "fill-muted-foreground/50"}
        />
      ))}
    </svg>
  )
}
