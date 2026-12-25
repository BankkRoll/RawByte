/**
 * The picture of the app on the start page.
 *
 * To replace it, save both files under `public/` with these names and size, then change the texts
 * here. A test compares the size with the files.
 */
export const SCREENSHOT = {
  files: { dark: "/app-dark.png", light: "/app-light.png" },
  width: 1440,
  height: 900,
  caption: "Traffic, with the request and response below the table.",
  alt: "The Rawbyte window on the Traffic page. The areas are listed on the left, the table of requests is in the center, and panes for the request and the response are below it.",
} as const
