import { expect, it } from "vitest"

import { dropPlaceAt } from "./drop-place.ts"

it.each([
  [0.5, 0.5, "center"],
  [0.1, 0.5, "left"],
  [0.9, 0.5, "right"],
  [0.5, 0.1, "top"],
  [0.5, 0.9, "bottom"],
  [0.05, 0.1, "left"],
  [0.1, 0.05, "top"],
  [0.25, 0.5, "center"],
])("drops at %f, %f into %s", (x, y, place) => {
  expect(dropPlaceAt(x, y)).toBe(place)
})
