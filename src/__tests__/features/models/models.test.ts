import { describe, it, expect } from 'vitest'
import {
  formatModelSize,
  isStreaming,
  accuracyGrade,
  pickRole,
  type CatalogModel,
} from '../../../features/models/models'

function model(overrides: Partial<CatalogModel> = {}): CatalogModel {
  return {
    id: 'whisper-medium',
    displayName: 'Whisper Medium',
    family: 'whisper',
    pipelines: ['single-shot'],
    defaultPipeline: 'single-shot',
    sizeBytes: 582_669_056,
    multilingual: false,
    description: 'Balanced performance',
    detail: 'Great for most machines.',
    waitSeconds: 2,
    ...overrides,
  }
}

describe('formatModelSize', () => {
  it('reports sub-gigabyte sizes in MB', () => {
    expect(formatModelSize(582_669_056)).toBe('583 MB')
  })

  it('reports gigabyte-scale sizes in GB with one decimal', () => {
    expect(formatModelSize(1_668_741_440)).toBe('1.7 GB')
  })
})

describe('isStreaming', () => {
  it('is true when streaming is among the supported paths', () => {
    expect(isStreaming(model({ pipelines: ['streaming', 'single-shot'] }))).toBe(true)
  })

  it('is false for single-shot-only models', () => {
    expect(isStreaming(model())).toBe(false)
  })
})

describe('pickRole', () => {
  const picks = { best: 'parakeet', fast: 'parakeet', accurate: 'whisper-large' }

  it('names the strongest role a model holds', () => {
    expect(pickRole(picks, 'parakeet')).toBe('best')
    expect(pickRole({ ...picks, best: 'other' }, 'parakeet')).toBe('fast')
    expect(pickRole(picks, 'whisper-large')).toBe('accurate')
  })

  it('is null for a model that is no pick', () => {
    expect(pickRole(picks, 'whisper-tiny')).toBeNull()
  })
})

describe('accuracyGrade', () => {
  it("follows Handy's bands, a step of ∛2 per sign", () => {
    expect([2, 3.5, 4.5, 5, 9.9, 15, 25, 30].map(accuracyGrade)).toEqual(['A+', 'A', 'A−', 'B+', 'B−', 'C', 'D', 'F'])
  })
})
