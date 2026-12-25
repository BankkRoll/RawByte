/** The eight bits of the letter R, 01010010. */
const BITS = [0, 1, 0, 1, 0, 0, 1, 0] as const

/** The mark of the app: one byte as two rows of four bits, with the ones lit. */
export function BrandMark({ size = 23 }: { size?: number }) {
  return (
    <svg
      className="mark"
      aria-hidden="true"
      viewBox="0 0 23 23"
      width={size}
      height={size}
      shapeRendering="crispEdges"
    >
      {BITS.map((bit, index) => (
        <rect
          key={index}
          x={(index % 4) * 6}
          y={index < 4 ? 0 : 12}
          width={5}
          height={11}
          className={bit ? "is-one" : "is-zero"}
        />
      ))}
    </svg>
  )
}
