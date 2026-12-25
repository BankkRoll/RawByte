import type { DropPlace } from "./layout"

const EDGE = 0.25

/**
 * Decides where a tab lands when it is dropped on a pane.
 *
 * The outer quarter of each side splits the pane there. In a corner, the nearer side wins.
 *
 * @param x The horizontal position, from 0 at the left to 1 at the right.
 * @param y The vertical position, from 0 at the top to 1 at the bottom.
 */
export function dropPlaceAt(x: number, y: number): DropPlace {
  const sides: [DropPlace, number][] = [
    ["left", x],
    ["right", 1 - x],
    ["top", y],
    ["bottom", 1 - y],
  ]
  const [place, distance] = sides.reduce((nearest, side) =>
    side[1] < nearest[1] ? side : nearest
  )
  return distance < EDGE ? place : "center"
}
