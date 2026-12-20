import { describe, it, expect } from 'vitest'
import { WAVEFORM_RENDERERS, BARS, type RenderArgs, type RenderState } from '../../shared/waveform'
import { BODIES } from '../../pill/voices'

const MODES = ['idle', 'recording', 'dictation', 'paused', 'processing'] as const

describe('waveform renderers', () => {
  it('renders without touching state it did not initialise', () => {
    // Each renderer lazily seeds its own scratch slot. Reading an unseeded
    // field yields NaN, and a NaN coordinate fails silently on canvas — so
    // a first frame against empty state must still produce draw calls.
    const calls: string[] = []
    const ctx = new Proxy({} as CanvasRenderingContext2D, {
      get: (_t, prop: string) => {
        if (prop === 'canvas') return { width: 42, height: 20 }
        if (prop === 'createLinearGradient') return () => ({ addColorStop: () => {} })
        if (prop === 'measureText') return () => ({ width: 10 })
        return (...args: unknown[]) => {
          calls.push(prop)
          expect(args.every((a) => typeof a !== 'number' || Number.isFinite(a))).toBe(true)
        }
      },
      set: () => true,
    })

    const levels = new Array(BARS).fill(0.5)
    const frame = (render: (a: RenderArgs & { mode: typeof MODES[number] }) => void, name: string, mode: typeof MODES[number]) => {
      calls.length = 0
      render({ ctx, width: 52, height: 36, levels, dt: 0.016, state: {}, mode })
      expect(calls.length, `${name} drew nothing on its first ${mode} frame`).toBeGreaterThan(0)
    }
    for (const [name, render] of Object.entries(WAVEFORM_RENDERERS)) frame(render, name, 'recording')
    for (const [name, render] of Object.entries(BODIES)) for (const mode of MODES) frame(render, name, mode)
  })

  it.each(['memo', 'eq', 'spectrum'] as const)('preserves %s history when the card changes width', style => {
    const ctx = new Proxy({} as CanvasRenderingContext2D, { get: () => () => {}, set: () => true })
    const state: RenderState = {}
    const render = WAVEFORM_RENDERERS[style]
    for (let i = 0; i < 60; i++) render({ ctx, width: 42, height: 20, levels: Array(BARS).fill(.8), dt: 1 / 60, state })
    const before = state[style] as { hist?: number[]; smooth?: number[]; val?: number[] }
    const values = [...(before.hist ?? before.smooth ?? before.val!)]
    render({ ctx, width: 54, height: 20, levels: Array(BARS).fill(.8), dt: 0, state })
    expect(state[style]).toBe(before)
    const after = before.hist ?? before.smooth ?? before.val!
    const mean = (v: number[]) => v.reduce((sum, n) => sum + n, 0) / v.length
    expect(mean(after)).toBeGreaterThan(mean(values) * .9)
  })
})
