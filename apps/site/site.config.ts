/**
 * Where the site is served. This is the only place that knows the address: for a custom domain,
 * change it here and set the domain in the Pages settings of the repository.
 */
export const SITE_URL = "https://bankkroll.github.io/RawByte/"

/** The source repository. */
export const REPOSITORY_URL = "https://github.com/BankkRoll/RawByte"

/** The path below the host, with a slash at both ends. */
export const BASE_PATH = new URL(SITE_URL).pathname

/** The page with all releases and their files. It also works before the first one. */
export const DOWNLOAD_URL = `${REPOSITORY_URL}/releases`

/** Shown above the header of every page. `null` removes the banner. */
export const NOTICE: string | null =
  "Rawbyte is in development and not ready for use. Many features described here are not built yet, and there is no release to download."
