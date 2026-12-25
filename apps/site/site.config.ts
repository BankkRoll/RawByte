/**
 * Where the site is served. This is the only place that knows the address: for a custom domain,
 * change it here and set the domain in the Pages settings of the repository.
 */
export const SITE_URL = "https://bankkroll.github.io/RawByte/"

/** The source repository. */
export const REPOSITORY_URL = "https://github.com/BankkRoll/RawByte"

/** The path below the host, with a slash at both ends. */
export const BASE_PATH = new URL(SITE_URL).pathname

/** The page with the newest release and its files. */
export const DOWNLOAD_URL = `${REPOSITORY_URL}/releases/latest`
