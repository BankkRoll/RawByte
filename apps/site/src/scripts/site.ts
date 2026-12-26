/** The parts of a page that need scripts. Everything else works without them. */

import { startContents } from "./contents.ts"
import { startCopying } from "./copy.ts"
import { startFilters } from "./filter.ts"
import { startKeys } from "./keys.ts"
import { startNotice } from "./notice.ts"
import { startSearch } from "./search-dialog.ts"
import { startSidebar } from "./sidebar.ts"
import { startTabs } from "./tabs.ts"
import { startTheme } from "./theme.ts"

startTheme()
startNotice()
startTabs()
startFilters()
startCopying()
startContents()
startSidebar()
startSearch()
startKeys()
