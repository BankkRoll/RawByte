/** Longest time to work before the window gets a turn, in milliseconds. */
const SLICE = 8

const nextTurn = () =>
  new Promise<void>((resolve) => {
    const { port1, port2 } = new MessageChannel()
    port1.onmessage = () => {
      port1.close()
      resolve()
    }
    port2.postMessage(null)
  })

/**
 * Runs long work in short slices, so that the window stays usable.
 *
 * NOTE: The content policy forbids workers, and hostile messages are a poor reason to loosen it. The
 * work here is linear and limited in size, so slices are enough.
 *
 * @param work Yields often. What it returns is the result.
 * @param signal Stops the work between two slices.
 */
export async function runInSlices<Result>(
  work: Generator<undefined, Result>,
  signal: AbortSignal
): Promise<Result> {
  for (;;) {
    signal.throwIfAborted()
    const end = performance.now() + SLICE
    while (performance.now() < end) {
      const step = work.next()
      if (step.done) return step.value
    }
    await nextTurn()
  }
}
