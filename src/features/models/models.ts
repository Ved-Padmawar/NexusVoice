import type { CatalogModel, HardwareProfile } from '../../shared/types'

export type { CatalogModel }

/** Catalog id, e.g. `whisper-medium` or `parakeet-unified-en-0.6b`. */
export type ModelId = string

/** Human-readable download size, e.g. "886 MB". */
export function formatModelSize(bytes: number): string {
  if (bytes >= 1_000_000_000) return `${(bytes / 1_000_000_000).toFixed(1)} GB`
  return `${Math.round(bytes / 1_000_000)} MB`
}

/** Whether a model can be driven by its own streaming session. */
export function isStreaming(model: CatalogModel): boolean {
  return model.pipelines.includes('streaming')
}

/** Family display order. Unlisted families sort after these, alphabetically. */
const FAMILY_ORDER = ['whisper', 'parakeet', 'nemotron', 'qwen3-asr', 'canary', 'moonshine']

/** Group the catalog by family, smallest model first within each. */
export function sortForDisplay(catalog: CatalogModel[]): CatalogModel[] {
  const rank = (family: string) => {
    const i = FAMILY_ORDER.indexOf(family)
    return i === -1 ? FAMILY_ORDER.length : i
  }
  return [...catalog].sort((a, b) => {
    const byRank = rank(a.family) - rank(b.family)
    if (byRank !== 0) return byRank
    // Unlisted families share a rank; keep them deterministic.
    if (a.family !== b.family) return a.family.localeCompare(b.family)
    return a.sizeBytes - b.sizeBytes
  })
}

/** The catalog id of the model recommended for this hardware; the first entry
 *  when its name matches nothing, null without a profile or a catalog. */
export function recommendedModelId(profile: HardwareProfile | undefined, catalog: CatalogModel[]): ModelId | null {
  if (!profile || catalog.length === 0) return null
  const name = profile.recommendedModel.toLowerCase()
  const match = catalog.find(m => m.displayName.toLowerCase() === name)
  return match?.id ?? catalog[0].id
}
