/** Samples of what the Decoder shares with other screens. */
import {
  type ComparedValue,
  ValueComparison,
} from "@/comparison/value-comparison"
import { bytesOf } from "@/traffic/format/bytes"

const valueOf = (name: string, text: string): ComparedValue => ({
  name,
  read: () => Promise.resolve({ bytes: bytesOf(text), hasMore: false }),
})

const FIRST = valueOf(
  "First value",
  '{\n  "id": 9007199254740993,\n  "role": "user",\n  "tags": ["a"]\n}'
)
const SECOND = valueOf(
  "Second value",
  '{\n  "id": 9007199254740993,\n  "role": "\u202eadmin",\n  "tags": ["a", "b"]\n}'
)

/** Every sample by its name in the address. */
export const DECODER_SAMPLES = {
  "value-comparison": () => (
    <div className="h-96 w-full border">
      <ValueComparison id="sample" first={FIRST} second={SECOND} />
    </div>
  ),
}
