import { describe, expect, it } from "vitest"

import { findProblems, utilityOf } from "./class-names.js"

describe("utilityOf", () => {
  it("removes simple, arbitrary and nested variants", () => {
    expect(utilityOf("hover:bg-muted")).toBe("bg-muted")
    expect(utilityOf("data-[state=open]:dark:flex")).toBe("flex")
    expect(utilityOf("[&:not(:first-child)]:border-l")).toBe("border-l")
    expect(utilityOf("bg-[color:var(--card)]")).toBe("bg-[color:var(--card)]")
    expect(utilityOf("size-3!")).toBe("size-3")
  })
})

describe("findProblems", () => {
  it.each([
    "rounded",
    "rounded-md",
    "hover:rounded-full",
    "[&>*:first-child]:rounded-l-[4px]",
    "rounded-(--cell)",
    "shadow-sm",
    "focus:shadow-[0_0_4px_red]",
    "drop-shadow-lg",
    "text-red-500",
    "dark:bg-zinc-900/50",
    "border-t-lime-300",
    "bg-black/80",
    "text-white",
    "bg-[#fff]",
    "text-[oklch(0.5_0_0)]",
    "bg-linear-to-r",
    "text-[13px]",
    "text-2xl",
    "#0a0a0a",
    "rgb(0 0 0 / 50%)",
    "1px solid #fff",
  ])("rejects %s", (text) => {
    expect(findProblems(text)).not.toHaveLength(0)
  })

  it.each([
    "rounded-none shadow-none",
    "bg-background text-muted-foreground",
    "border-border/50 ring-1 ring-ring",
    "text-2xs text-xs/5 text-sm text-base",
    "bg-[color-mix(in_oklch,var(--secondary),var(--foreground)_5%)]",
    "h-(--row-height) w-[calc(100%-1px)]",
    "Request #42 was blocked",
  ])("accepts %s", (text) => {
    expect(findProblems(text)).toEqual([])
  })
})
