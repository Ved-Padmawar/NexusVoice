/**
 * Canvas renderers for the pill's waveform. Every style draws the same
 * `pillWaveform` frame (8 levels, 0–1); `bars` is DOM-drawn by the pill itself.
 * Each renderer keeps its scroll/peak state in the caller's `RenderState`, one per canvas.
 */

import type { WaveformStyle } from '../shared/types'

export const BARS = 8
export const ACCENT_RGB = '120,162,244'

/** Resting thickness, matching `bars`' MIN_H so silence looks the same in every style. */
const REST_H = 3

/** A per-frame smoothing factor tuned at 60 Hz, scaled to the real frame time
 *  so the waveform reacts at the same speed on a 144 Hz display. */
export const ease = (factor: number, dt: number) => 1 - Math.pow(1 - factor, dt * 60)

/** Headroom so a loud syllable doesn't pin a style to its ceiling. */
const PEAK_SCALE = 0.8

/** Mic icon height; bottom-anchored styles sit on its foot. */
const ICON_H = 11

/** Per-canvas scratch. Renderers lazily populate their own slot. */
export type RenderState = Record<string, unknown>

export type RenderArgs = {
  ctx: CanvasRenderingContext2D
  /** CSS pixels, not backing-store pixels — the context is pre-scaled. */
  width: number
  height: number
  levels: number[]
  /** Seconds since the previous frame. */
  dt: number
  state: RenderState
  /** Accent as "r,g,b" so themes can recolour the waveform. */
  accent?: string
  /** Faint motion during silence. Previews only — the pill settles flat. */
  idleMotion?: boolean
}

export const rgba = (accent: string, a: number) => `rgba(${accent},${Math.max(0, Math.min(1, a)).toFixed(3)})`

/** One renderer's scratch, created on first use. */
export function slot<T>(state: RenderState, key: string, init: () => T): T {
  return (state[key] ??= init()) as T
}

/** The 8 bands as a continuous curve over 0–1, low frequencies at 0. */
export function bandAt(levels: number[], t: number) {
  const x = Math.min(1, Math.max(0, t)) * (BARS - 1)
  const i = Math.min(BARS - 2, Math.floor(x))
  const f = x - i
  return (levels[i] ?? 0) * (1 - f) + (levels[i + 1] ?? 0) * f
}

/** Attack fast, release slow: the shared feel of every style. */
export const follow = (value: number, target: number, dt: number, attack = 0.5, release = 0.12) =>
  value + (target - value) * ease(target > value ? attack : release, dt)

export function avg(levels: number[], from: number, to: number) {
  let sum = 0
  for (let i = from; i <= to; i++) sum += levels[i] ?? 0
  return sum / (to - from + 1)
}

export const loudOf = (levels: number[]) => levels.reduce((m, v) => Math.max(m, v), 0)

type MemoState = {
  hist: number[]
  scroll: number
  phase: number
  peakSince: number
  n: number
  slot: number
  barW: number
}

type EqState = {
  smooth: number[]
  peak: number[]
  peakVel: number[]
  phase: number
}

type SpectrumState = {
  bins: number
  val: number[]
  seed: number[]
  t: number
}

/** Symmetric bars scrolling left to right — the voice-message look. */
function memo({ ctx, width, height, levels, dt, state, accent = ACCENT_RGB, idleMotion = false }: RenderArgs) {
  ctx.clearRect(0, 0, width, height)

  let s = state.memo as MemoState | undefined
  if (!s) {
    const n = 28
    // One spare bar, so both ends slide rather than pop.
    s = { hist: new Array(n + 1).fill(0), scroll: 0, phase: 0, peakSince: 0, n, slot: width / n, barW: 1.8 }
    state.memo = s
  }
  if (s.slot !== width / s.n) {
    const slot = width / s.n
    s.scroll *= slot / s.slot
    s.slot = slot
  }
  s.phase += dt

  // Hold the peak between emitted bars so a short syllable is never missed.
  s.peakSince = Math.max(s.peakSince, Math.max(...levels))

  s.scroll += 22 * dt
  while (s.scroll >= s.slot) {
    s.scroll -= s.slot
    const idle = idleMotion ? 0.04 + (Math.sin(s.phase * 2.1) * 0.5 + 0.5) * 0.05 : 0
    s.hist.push(Math.max(s.peakSince, idle))
    s.hist.shift()
    s.peakSince = 0
  }

  const midY = height / 2
  ctx.lineCap = 'round'
  ctx.lineWidth = s.barW

  const xAt = (i: number) => width - (i * s.slot + s.slot / 2 - s.scroll)
  for (let i = 0; i <= s.n; i++) {
    const v = s.hist[i]
    const half = Math.max(REST_H / 2, (v * PEAK_SCALE * (height - 2)) / 2)
    const x = xAt(i)
    if (x < -s.barW || x > width + s.barW) continue

    const recency = i / s.n
    const alpha = Math.min(1, 0.32 + recency * 0.55 + v * 0.18)
    ctx.strokeStyle = `rgba(${accent},${alpha.toFixed(3)})`
    ctx.beginPath()
    ctx.moveTo(x, midY - half)
    ctx.lineTo(x, midY + half)
    ctx.stroke()
  }

  const leadX = xAt(s.n)
  const leadHalf = Math.max(REST_H / 2, (s.hist[s.n] * PEAK_SCALE * (height - 2)) / 2)
  ctx.beginPath()
  ctx.arc(leadX, midY - leadHalf, 1.3, 0, Math.PI * 2)
  ctx.fillStyle = `rgba(${accent},1)`
  ctx.fill()
}

/** Retro stereo equalizer — LED segments with peak-hold dots. */
function eq({ ctx, width, height, levels, dt, state, accent = ACCENT_RGB, idleMotion = false }: RenderArgs) {
  ctx.clearRect(0, 0, width, height)

  let s = state.eq as EqState | undefined
  if (!s) {
    s = {
      smooth: new Array(BARS).fill(0),
      peak: new Array(BARS).fill(0),
      peakVel: new Array(BARS).fill(0),
      phase: 0,
    }
    state.eq = s
  }
  s.phase += dt

  const SEG = 10
  const slot = width / BARS
  const barW = Math.max(1.2, slot - 1.4)
  // Scale the ladder, not just how many rungs light.
  const segH = ((height - 2) * PEAK_SCALE) / SEG
  const midY = height / 2

  for (let i = 0; i < BARS; i++) {
    const rising = levels[i] > s.smooth[i]
    s.smooth[i] += (levels[i] - s.smooth[i]) * ease(rising ? 0.55 : 0.10 + i * 0.006, dt)

    if (s.smooth[i] > s.peak[i]) {
      s.peak[i] = s.smooth[i]
      s.peakVel[i] = 0
    } else {
      s.peakVel[i] += 0.9 * dt
      s.peak[i] -= s.peakVel[i] * dt
      if (s.peak[i] < s.smooth[i]) {
        s.peak[i] = s.smooth[i]
        s.peakVel[i] = 0
      }
    }
  }

  for (let i = 0; i < BARS; i++) {
    const cx = i * slot + slot / 2
    const litCount = s.smooth[i] * SEG
    const idle = idleMotion ? 0.10 + (Math.sin(s.phase * 2.0 + i * 0.6) * 0.5 + 0.5) * 0.10 : 0
    // 0..1, the scale `segMid` is on — a 0..SEG count lights every segment.
    const baseLit = Math.max(s.smooth[i], idle)

    // The segment grid goes dark at zero, which reads as broken.
    ctx.fillStyle = `rgba(${accent},0.85)`
    ctx.fillRect(cx - barW / 2, midY - REST_H / 2, barW, REST_H)

    for (let seg = 0; seg < SEG; seg++) {
      const segMid = (seg + 0.5) / SEG
      const lit = baseLit >= segMid + 0.5 / SEG
      const halfLit = !lit && baseLit > segMid - 0.5 / SEG
      if (!lit && !halfLit) continue

      const half = ((seg + 1) * segH) / 2
      const alpha = lit ? 1 : (baseLit - segMid) * SEG * 0.9
      ctx.fillStyle = `rgba(${accent},${(0.85 * alpha).toFixed(3)})`
      ctx.fillRect(cx - barW / 2, midY - half, barW, segH * 0.78)
      ctx.fillRect(cx - barW / 2, midY + half - segH * 0.78, barW, segH * 0.78)
    }

    if (s.peak[i] * SEG > 0.05) {
      const peakHalf = (s.peak[i] * PEAK_SCALE * (height - 2)) / 2
      ctx.fillStyle = `rgba(${accent},1)`
      ctx.beginPath()
      ctx.arc(cx, midY - peakHalf, 1.1, 0, Math.PI * 2)
      ctx.fill()
      ctx.beginPath()
      ctx.arc(cx, midY + peakHalf, 1.1, 0, Math.PI * 2)
      ctx.fill()
    }

    if (litCount > 0.5) {
      ctx.beginPath()
      ctx.arc(cx, midY - Math.min(litCount, SEG) * segH, 2.2, 0, Math.PI * 2)
      ctx.fillStyle = `rgba(${accent},0.18)`
      ctx.fill()
    }
  }
}

/** Analyser columns, low frequencies left. The 8 bands are interpolated across
 *  a finer grid and jittered per column, or they move in lockstep as blocks. */
function spectrum({ ctx, width, height, levels, dt, state, accent = ACCENT_RGB, idleMotion = false }: RenderArgs) {
  ctx.clearRect(0, 0, width, height)

  const BINS = Math.max(12, Math.min(30, Math.round(width / 3)))
  let s = state.spectrum as SpectrumState | undefined
  if (!s) {
    s = {
      bins: BINS,
      val: new Array(BINS).fill(0),
      seed: Array.from({ length: BINS }, () => Math.random() * Math.PI * 2),
      t: 0,
    }
    state.spectrum = s
  }
  if (s.bins !== BINS) {
    const resample = (values: number[]) => Array.from({ length: BINS }, (_, i) => {
      const x = i * (values.length - 1) / (BINS - 1)
      const left = Math.floor(x)
      return values[left] + (values[Math.min(left + 1, values.length - 1)] - values[left]) * (x - left)
    })
    s.val = resample(s.val)
    s.seed = resample(s.seed)
    s.bins = BINS
  }
  s.t += dt

  const bandAt = (t: number) => {
    const x = t * (BARS - 1)
    const i = Math.min(BARS - 2, Math.floor(x))
    const f = x - i
    const v = (levels[i] ?? 0) * (1 - f) + (levels[i + 1] ?? 0) * f
    return v * (1 + t * 1.15)
  }

  const slot = width / BINS
  const colW = Math.max(1.4, Math.min(2.6, slot * 0.55))
  const r = colW / 2
  const floorY = height / 2 + ICON_H / 2
  const maxH = (floorY - 1) * PEAK_SCALE

  ctx.fillStyle = `rgba(${accent},0.92)`

  for (let i = 0; i < BINS; i++) {
    const t = BINS === 1 ? 0 : i / (BINS - 1)
    const jitter = 0.72 + (Math.sin(s.t * 9 + s.seed[i]) * 0.5 + 0.5) * 0.55
    const idle = idleMotion ? 0.05 + (Math.sin(s.t * 1.8 + i * 0.4) * 0.5 + 0.5) * 0.06 : 0
    const target = Math.min(1, Math.max(bandAt(t) * jitter, idle))
    const rising = target > s.val[i]
    s.val[i] += (target - s.val[i]) * ease(rising ? 0.55 : 0.16, dt)

    const x = i * slot + (slot - colW) / 2
    const h = Math.max(REST_H, s.val[i] * maxH)

    ctx.beginPath()
    ctx.roundRect(x, floorY - h, colW, h, [r, r, 0, 0])
    ctx.fill()
  }
}

/** Three sine lines, loudest in the middle and pinned at the ends. */
function ribbon({ ctx, width, height, levels, dt, state, accent = ACCENT_RGB, idleMotion = false }: RenderArgs) {
  ctx.clearRect(0, 0, width, height)
  const s = slot(state, 'ribbon', () => ({ t: 0, amp: new Array<number>(BARS).fill(0) }))
  s.t += dt
  for (let i = 0; i < BARS; i++) {
    const idle = idleMotion ? 0.08 + (Math.sin(s.t * 1.6 + i) * 0.5 + 0.5) * 0.06 : 0
    s.amp[i] = follow(s.amp[i], Math.max(levels[i] ?? 0, idle), dt, 0.35, 0.08)
  }

  const mid = height / 2
  const maxA = (height / 2 - 1) * 0.95
  const layers = [
    { freq: 1.5, speed: 4.2, phase: 3.1, alpha: 0.28, w: 1, gain: 0.55 },
    { freq: 3.1, speed: -2.3, phase: 1.7, alpha: 0.5, w: 1.2, gain: 0.75 },
    { freq: 2.2, speed: 3.1, phase: 0, alpha: 1, w: 1.6, gain: 1 },
  ]
  ctx.lineCap = 'round'
  ctx.lineJoin = 'round'
  for (const l of layers) {
    ctx.beginPath()
    for (let x = 0; x <= width; x++) {
      const u = x / width
      const envelope = Math.pow(Math.sin(Math.PI * u), 1.4)
      // Low bands in the middle, where the envelope is tallest.
      const a = bandAt(s.amp, Math.abs(u * 2 - 1)) * l.gain
      const y = mid + Math.sin(u * Math.PI * 2 * l.freq + s.t * l.speed + l.phase) * envelope * a * maxA
      if (x === 0) ctx.moveTo(x, y)
      else ctx.lineTo(x, y)
    }
    ctx.strokeStyle = rgba(accent, l.alpha)
    ctx.lineWidth = l.w
    ctx.stroke()
  }
}

/** A scrolling oscilloscope trace that fades in from the left. */
function scope({ ctx, width, height, levels, dt, state, accent = ACCENT_RGB, idleMotion = false }: RenderArgs) {
  ctx.clearRect(0, 0, width, height)
  const STEP = 1.5
  const n = Math.ceil(width / STEP) + 2
  const s = slot(state, 'scope', () => ({ pts: new Array<number>(n).fill(0), phase: 0, energy: 0, acc: 0, t: 0 }))
  while (s.pts.length < n) s.pts.unshift(0)
  if (s.pts.length > n) s.pts.splice(0, s.pts.length - n)
  s.t += dt

  const idle = idleMotion ? 0.06 + (Math.sin(s.t * 1.9) * 0.5 + 0.5) * 0.05 : 0
  s.energy = follow(s.energy, Math.max(0, ...levels, idle), dt)
  s.acc += 46 * dt
  while (s.acc >= STEP) {
    s.acc -= STEP
    s.phase += 0.95 + Math.random() * 0.5
    s.pts.push(Math.sin(s.phase) * s.energy * (0.7 + Math.random() * 0.3))
    s.pts.shift()
  }

  const mid = height / 2
  const maxA = (height / 2 - 1) * PEAK_SCALE
  const xAt = (i: number) => width - (n - 1 - i) * STEP - s.acc
  const fade = ctx.createLinearGradient(0, 0, width, 0)
  fade.addColorStop(0, rgba(accent, 0))
  fade.addColorStop(0.35, rgba(accent, 0.55))
  fade.addColorStop(1, rgba(accent, 1))

  ctx.beginPath()
  for (let i = 0; i < n; i++) {
    const y = mid - s.pts[i] * maxA
    if (i === 0) ctx.moveTo(xAt(i), y)
    else ctx.lineTo(xAt(i), y)
  }
  ctx.strokeStyle = fade
  ctx.lineWidth = 1.4
  ctx.lineJoin = 'round'
  ctx.stroke()

  ctx.beginPath()
  ctx.arc(xAt(n - 1), mid - s.pts[n - 1] * maxA, 1.5, 0, Math.PI * 2)
  ctx.fillStyle = rgba(accent, 1)
  ctx.fill()
}

/** An LED dot matrix, mirrored about its middle row, low bands at the centre. */
function dots({ ctx, width, height, levels, dt, state, accent = ACCENT_RGB, idleMotion = false }: RenderArgs) {
  ctx.clearRect(0, 0, width, height)
  const s = slot(state, 'dots', () => ({ v: new Array<number>(BARS).fill(0), t: 0 }))
  s.t += dt

  const ROWS = 5
  const ORDER = [7, 5, 3, 1, 0, 2, 4, 6]
  const sx = width / BARS
  const sy = height / ROWS
  const r = Math.min(sx, sy) * 0.32
  const middle = (ROWS - 1) / 2

  for (let c = 0; c < BARS; c++) {
    const b = ORDER[c]
    const idle = idleMotion ? 0.12 + (Math.sin(s.t * 2.2 + c * 0.7) * 0.5 + 0.5) * 0.18 : 0
    s.v[b] = follow(s.v[b], Math.max(levels[b] ?? 0, idle), dt, 0.55, 0.14)
    const lit = s.v[b] * (middle + 0.6) * 1.15
    for (let row = 0; row < ROWS; row++) {
      const d = Math.abs(row - middle)
      const on = Math.min(1, Math.max(0, lit - d + 0.4))
      // The middle row never goes dark, like every style's resting line.
      const alpha = d === 0 ? Math.max(0.85, on) : 0.14 + on * 0.86
      ctx.fillStyle = rgba(accent, alpha)
      ctx.beginPath()
      ctx.arc(c * sx + sx / 2, row * sy + sy / 2, r, 0, Math.PI * 2)
      ctx.fill()
    }
  }
}

/** Spokes around an empty hub, slowly turning. */
function radial({ ctx, width, height, levels, dt, state, accent = ACCENT_RGB, idleMotion = false }: RenderArgs) {
  ctx.clearRect(0, 0, width, height)
  const SPOKES = 20
  const s = slot(state, 'radial', () => ({
    v: new Array<number>(SPOKES).fill(0),
    seed: Array.from({ length: SPOKES }, () => Math.random() * Math.PI * 2),
    rot: 0,
    t: 0,
  }))
  s.t += dt
  s.rot += dt * 0.35

  const cx = width / 2
  const cy = height / 2
  const R = Math.min(width, height) / 2 - 0.5
  const r0 = R * 0.42
  ctx.lineCap = 'round'
  ctx.lineWidth = 1.3

  for (let i = 0; i < SPOKES; i++) {
    const u = i / SPOKES
    const jitter = 0.75 + (Math.sin(s.t * 7 + s.seed[i]) * 0.5 + 0.5) * 0.4
    const idle = idleMotion ? 0.08 + (Math.sin(s.t * 1.7 + i * 0.5) * 0.5 + 0.5) * 0.08 : 0
    s.v[i] = follow(s.v[i], Math.max(bandAt(levels, Math.abs(u * 2 - 1)) * jitter, idle), dt)

    const len = 0.8 + Math.min(1, s.v[i]) * (R - r0)
    const a = u * Math.PI * 2 + s.rot
    const cos = Math.cos(a)
    const sin = Math.sin(a)
    ctx.strokeStyle = rgba(accent, 0.55 + Math.min(1, s.v[i]) * 0.45)
    ctx.beginPath()
    ctx.moveTo(cx + cos * r0, cy + sin * r0)
    ctx.lineTo(cx + cos * (r0 + len), cy + sin * (r0 + len))
    ctx.stroke()
  }
}

/** A filled droplet: lows bend it slowly, highs ripple its edge. */
function blob({ ctx, width, height, levels, dt, state, accent = ACCENT_RGB, idleMotion = false }: RenderArgs) {
  ctx.clearRect(0, 0, width, height)
  const s = slot(state, 'blob', () => ({ t: 0, e: [0, 0, 0] }))
  s.t += dt

  const idle = idleMotion ? 0.1 + (Math.sin(s.t * 1.3) * 0.5 + 0.5) * 0.08 : 0
  const targets = [avg(levels, 0, 2), avg(levels, 3, 5), avg(levels, 6, 7)]
  for (let k = 0; k < 3; k++) s.e[k] = follow(s.e[k], Math.max(targets[k], idle), dt, 0.4, 0.1)
  const loud = Math.max(...s.e)

  const cx = width / 2
  const cy = height / 2
  const ryMax = (height / 2 - 1) / 1.3
  const ry = Math.min(ryMax, REST_H + loud * PEAK_SCALE * (ryMax - REST_H) * 1.4)
  const rx = Math.min((width / 2 - 1) / 1.3, ry * 1.25 + 4 + loud * 6)

  const trace = (phase: number, scale: number) => {
    const N = 48
    ctx.beginPath()
    for (let k = 0; k <= N; k++) {
      const th = (k / N) * Math.PI * 2
      const wob = 1
        + s.e[0] * 0.16 * Math.sin(2 * th + s.t * 2.3 + phase)
        + s.e[1] * 0.14 * Math.sin(3 * th - s.t * 3.1 + phase)
        + s.e[2] * 0.12 * Math.sin(5 * th + s.t * 4.7 + phase)
      const x = cx + Math.cos(th) * rx * wob * scale
      const y = cy + Math.sin(th) * ry * wob * scale
      if (k === 0) ctx.moveTo(x, y)
      else ctx.lineTo(x, y)
    }
    ctx.closePath()
  }

  trace(1.3, 1.12)
  ctx.strokeStyle = rgba(accent, 0.35)
  ctx.lineWidth = 1
  ctx.stroke()
  trace(0, 1)
  ctx.fillStyle = rgba(accent, 0.9)
  ctx.fill()
}

/** Eight balls on the mic's baseline; each band kicks its ball as high as it is loud. */
function bounce({ ctx, width, height, levels, dt, state, accent = ACCENT_RGB, idleMotion = false }: RenderArgs) {
  ctx.clearRect(0, 0, width, height)
  const s = slot(state, 'bounce', () => ({
    y: new Array<number>(BARS).fill(0),
    vy: new Array<number>(BARS).fill(0),
    squash: new Array<number>(BARS).fill(0),
    t: 0,
  }))
  s.t += dt

  const GRAVITY = 420
  const r = 1.8
  const floorY = height / 2 + ICON_H / 2
  const maxH = floorY - r * 2 - 1
  const slotW = width / BARS

  for (let i = 0; i < BARS; i++) {
    const idle = idleMotion && Math.sin(s.t * 3 + i * 0.8) > 0.9 ? 0.18 : 0
    const level = Math.max(levels[i] ?? 0, idle)
    if (s.y[i] <= 0 && level > 0.08) s.vy[i] = Math.sqrt(2 * GRAVITY * level * PEAK_SCALE * maxH)
    s.vy[i] -= GRAVITY * dt
    s.y[i] += s.vy[i] * dt
    if (s.y[i] <= 0) {
      if (s.vy[i] < -20) s.squash[i] = Math.min(1, -s.vy[i] / 160)
      s.y[i] = 0
      s.vy[i] = 0
    }
    s.squash[i] = follow(s.squash[i], 0, dt, 0, 0.25)

    const cx = i * slotW + slotW / 2
    const lift = s.y[i] / maxH
    ctx.fillStyle = rgba(accent, 0.22 * (1 - lift))
    ctx.beginPath()
    ctx.ellipse(cx, floorY - 0.5, r * (1.4 - lift * 0.6), 0.7, 0, 0, Math.PI * 2)
    ctx.fill()

    const sq = s.squash[i]
    ctx.fillStyle = rgba(accent, 1)
    ctx.beginPath()
    ctx.ellipse(cx, floorY - r * (1 - sq * 0.3) - s.y[i], r * (1 + sq * 0.35), r * (1 - sq * 0.3), 0, 0, Math.PI * 2)
    ctx.fill()
  }
}

/** Every style but `bars`, which the pill draws in the DOM. */
export type CanvasStyle = Exclude<WaveformStyle, 'bars'>

export const WAVEFORM_RENDERERS: Record<CanvasStyle, (a: RenderArgs) => void> = {
  memo, eq, spectrum, ribbon, scope, dots, radial, blob, bounce,
}
