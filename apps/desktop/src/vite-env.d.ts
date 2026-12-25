/// <reference types="vite/client" />

/** The saved appearance, which the desktop shell defines before the page loads. */
// `var` is the only declaration that adds a property to `globalThis`.
// eslint-disable-next-line no-var
declare var __RAWBYTE_APPEARANCE__:
  { theme?: string; density?: string } | undefined
