import js from "@eslint/js"
import { defineConfig, globalIgnores } from "eslint/config"
import reactHooks from "eslint-plugin-react-hooks"
import globals from "globals"
import tseslint from "typescript-eslint"

import { plugin } from "./rules.js"

/**
 * Builds the shared, type-aware lint configuration for one package.
 *
 * @param {object} options
 * @param {string} options.root Absolute path of the package.
 * @param {boolean} [options.react] Adds the React and design rules.
 * @returns The configuration for `eslint.config.js`.
 */
export function configure({ root, react = false }) {
  return defineConfig([
    globalIgnores(["dist", "dist-browser", "src-tauri"]),
    { linterOptions: { reportUnusedDisableDirectives: "error" } },
    js.configs.recommended,
    tseslint.configs.strictTypeChecked,
    tseslint.configs.stylisticTypeChecked,
    {
      languageOptions: {
        globals: react ? globals.browser : globals.node,
        parserOptions: { projectService: true, tsconfigRootDir: root },
      },
      rules: {
        eqeqeq: "error",
        "no-console": "error",
        "@typescript-eslint/consistent-type-assertions": [
          "error",
          { assertionStyle: "as", objectLiteralTypeAssertions: "never" },
        ],
        "@typescript-eslint/consistent-type-definitions": "off",
        "@typescript-eslint/no-confusing-void-expression": [
          "error",
          { ignoreArrowShorthand: true },
        ],
        "@typescript-eslint/no-empty-object-type": [
          "error",
          { allowInterfaces: "with-single-extends" },
        ],
        "@typescript-eslint/restrict-template-expressions": [
          "error",
          { allowNumber: true },
        ],
        "@typescript-eslint/switch-exhaustiveness-check": [
          "error",
          { considerDefaultExhaustiveForUnions: true },
        ],
      },
    },
    react
      ? [
          reactHooks.configs.flat.recommended,
          {
            plugins: { rawbyte: plugin },
            rules: {
              "rawbyte/design-tokens": "error",
              "no-restricted-syntax": [
                "error",
                {
                  selector: "JSXAttribute[name.name='dangerouslySetInnerHTML']",
                  message: "Do not set raw HTML.",
                },
                {
                  selector: "JSXOpeningElement[name.name='select']",
                  message: "Use the Select component.",
                },
              ],
              "no-restricted-imports": [
                "error",
                {
                  patterns: [
                    {
                      group: ["**/native-select*"],
                      message: "Use the Select component.",
                    },
                  ],
                },
              ],
            },
          },
          {
            // Tests compare against the real values of the tokens.
            files: ["**/*.test.ts"],
            rules: { "rawbyte/design-tokens": "off" },
          },
        ]
      : [],
  ])
}

export { plugin }
