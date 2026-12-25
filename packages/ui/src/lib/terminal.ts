// The digits are limited, so that a long run of them cannot make the search slow.
// eslint-disable-next-line no-control-regex -- the escape character is what this looks for
const COLOR = /\u001b\[[0-9;:]{0,64}m/g

/** Takes out codes that only color text. All other control codes stay in the text. */
export function withoutColors(text: string): string {
  return text.replace(COLOR, "").replace(/\r\n/g, "\n")
}
