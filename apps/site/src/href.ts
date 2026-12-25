import { BASE_PATH } from "../site.config.ts"

/**
 * Turns an address from a page into one that works where the site is served.
 *
 * @param address An address below the base path such as `/docs/`, an anchor, or a full address.
 * @throws {Error} For a relative address, which would depend on the page it stands on.
 */
export function href(address: string): string {
  if (address.startsWith("#") || address.startsWith("https://")) return address
  if (!address.startsWith("/") || address.startsWith("//")) {
    throw new Error(`write the address from the start of the site: ${address}`)
  }
  return BASE_PATH + address.slice(1)
}
