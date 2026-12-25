import { describe, expect, it } from "vitest"

import {
  MAX_SCROLL_HEIGHT,
  type ScrollPlace,
  scrollScale,
} from "../src/lib/scroll-scale.ts"

const WINDOW = 800

describe("scrollScale", () => {
  it("changes nothing for a list that fits", () => {
    const scale = scrollScale(10_000, WINDOW)
    expect(scale.height).toBe(10_000)
    expect(scale.placeAt(500)).toEqual({
      listTop: 500,
      scrollTop: 500,
      offset: 0,
    })
    expect(scale.placeAt(99_999).listTop).toBe(9_200)
  })

  for (const count of [180_000, 1_000_000, 5_000_000]) {
    const total = count * 28
    const scale = scrollScale(total, WINDOW)

    it(`never makes the element too tall for ${count} rows`, () => {
      expect(scale.height).toBeLessThanOrEqual(MAX_SCROLL_HEIGHT)
    })

    it(`maps every place of ${count} rows into the element`, () => {
      for (let step = 0; step <= 5_000; step += 1) {
        const listTop = (step / 5_000) * (total - WINDOW)
        const place = scale.placeAt(listTop)
        expect(place.scrollTop + place.offset).toBeCloseTo(listTop, 3)
        expect(place.scrollTop).toBeGreaterThanOrEqual(0)
        expect(place.scrollTop).toBeLessThanOrEqual(
          scale.height - WINDOW + 0.001
        )
      }
    })

    it(`moves one pixel per pixel with the wheel in ${count} rows`, () => {
      let place = scale.placeAt(total / 3)
      for (let step = 0; step < 3_000; step += 1) {
        const before = place.listTop
        place = scale.follow(place.scrollTop + 120, place)
        expect(place.listTop - before).toBeCloseTo(120, 3)
      }
    })

    it(`reaches both ends of ${count} rows by dragging`, () => {
      const start = scale.placeAt(0)
      const bottom = scale.follow(scale.height - WINDOW, start)
      expect(bottom.listTop).toBeCloseTo(total - WINDOW, 0)
      const middle = scale.follow((scale.height - WINDOW) / 2, bottom)
      expect(middle.listTop / total).toBeCloseTo(0.5, 1)
      expect(scale.follow(0, middle).listTop).toBe(0)
    })

    it(`reaches the last of ${count} rows with the wheel`, () => {
      let place: ScrollPlace = scale.placeAt(total - WINDOW - 5_000)
      for (let step = 0; step < 60; step += 1) {
        const lowest = scale.height - WINDOW
        place = scale.follow(Math.min(lowest, place.scrollTop + 100), place)
      }
      expect(place.listTop).toBeCloseTo(total - WINDOW, 0)
    })
  }
})
