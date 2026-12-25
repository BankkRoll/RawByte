/** The parts of a page that need scripts. Everything else works without them. */

import { showCurrentPage, startContents } from "./contents.ts"
import { startCopyButtons } from "./copy.ts"
import { startSearch } from "./search-dialog.ts"
import { startTheme } from "./theme.ts"

startTheme()
startCopyButtons()
startContents()
showCurrentPage()
startSearch()
