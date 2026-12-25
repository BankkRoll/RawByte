import { configure, plugin } from "@rawbyte/config/eslint"

export default [
  ...configure({ root: import.meta.dirname, react: true }),
  {
    files: ["src/**/*.tsx"],
    ignores: ["src/gallery/**"],
    plugins: { rawbyte: plugin },
    rules: {
      "rawbyte/no-dark-variant": "error",
      "rawbyte/no-hardcoded-text": "error",
    },
  },
]
