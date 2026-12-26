/** The programs that must lie beside the app in every package. The app and the engine find them there. */
export const PROGRAMS = [
  "rawbyte-engine",
  "rawbyte-sandbox-helper",
  "rawbyte-import-worker",
] as const

/** The variable that names the target, set only by `bundle.ts`. */
export const STARTED_HERE = "RAWBYTE_BUNDLE_TARGET"
