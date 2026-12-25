import { BrandMark } from "../components/brand-mark.tsx"
import { SAMPLES } from "../data/samples.ts"

/** The picture that other sites show next to a link. Only the share image task opens it. */
export function ShareImage() {
  const checks =
    SAMPLES.gate.cases
      .find((entry) => entry.id === "excluded")
      ?.requests.at(-1)
      ?.explanation.checks.slice(0, 7) ?? []
  return (
    <main className="share">
      <div>
        <p className="brand">
          <BrandMark size={46} />
          Rawbyte
        </p>
        <h1>
          A workbench for authorized security testing, where every connection
          passes one gate
        </h1>
        <p>Free and open source, for Windows, macOS and Linux.</p>
      </div>
      <ol>
        {checks.map((check) => (
          <li key={check.step} data-outcome={check.outcome}>
            <span>{check.step.replaceAll("_", " ")}</span>
            <span>{check.outcome}</span>
          </li>
        ))}
      </ol>
    </main>
  )
}
