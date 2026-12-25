import type { Model, ModelChoice, ModelList, Provider } from "./source.ts"

/** Finds the model of a choice in the list. */
export function findModel(
  list: ModelList | null,
  choice: ModelChoice | null
): { provider: Provider; model: Model } | null {
  const provider = list?.providers.find(({ id }) => id === choice?.provider)
  const model = provider?.models.find(({ id }) => id === choice?.model)
  return provider && model ? { provider, model } : null
}

/** Whether the models of a provider can be chosen now. */
export function canUse(provider: Provider, isLocalOnly: boolean): boolean {
  return (
    provider.state.kind === "ready" &&
    (!isLocalOnly || provider.place === "this_computer")
  )
}

/** The choice that a model starts with: its own defaults, and nothing that it does not have. */
export function firstChoice(provider: Provider, model: Model): ModelChoice {
  return {
    provider: provider.id,
    model: model.id,
    effort: model.default_effort,
    thinking: model.thinking === "switchable" ? true : null,
  }
}
