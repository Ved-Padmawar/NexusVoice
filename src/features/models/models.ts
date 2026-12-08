import type { ModelPicks } from '../../shared/bindings'
import type { CatalogModel } from '../../shared/types'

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

export type PickRole = keyof ModelPicks

export const PICK_LABEL: Record<PickRole, string> = {
  best: 'Recommended',
  fast: 'Faster',
  accurate: 'More accurate',
}

/** The strongest role `id` holds among Rust's picks, or null. */
export function pickRole(picks: ModelPicks, id: ModelId): PickRole | null {
  return (['best', 'fast', 'accurate'] as const).find(role => picks[role] === id) ?? null
}

/** Accuracy in Handy's grade bands: A under 5% of words wrong, B under 10%,
 *  C under 20%, D under 30%. As signal bars, 0–4. */
export function accuracyBars(errorPercent: number): number {
  return [30, 20, 10, 5].filter(ceiling => errorPercent < ceiling).length
}

/** Handy's grade letter; each +/− step inside a band is a factor of ∛2. */
export function accuracyGrade(errorPercent: number): string {
  if (errorPercent >= 30) return 'F'
  if (errorPercent >= 20) return 'D'
  const [letter, ceiling] = errorPercent < 5 ? ['A', 5] : errorPercent < 10 ? ['B', 10] : ['C', 20] as const
  const step = Math.cbrt(2)
  if (errorPercent < ceiling / step ** 2) return `${letter}+`
  return errorPercent < ceiling / step ? letter : `${letter}−`
}

/** The wait for a 30 s dictation as signal bars, 0–4, on Handy's speed
 *  bands: under 1.5 s is instant. */
export function speedBars(waitSeconds: number): number {
  return [10, 5, 3, 1.5].filter(ceiling => waitSeconds < ceiling).length
}

export function formatWait(seconds: number): string {
  return `${seconds.toFixed(seconds < 10 ? 1 : 0)} s`
}
