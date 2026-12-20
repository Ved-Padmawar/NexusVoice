/**
 * Voices for the shapes other than the capsule. Each draws the shape's whole
 * body, not a strip inside it, so it also knows the pill's mode. Same frame
 * contract as `src/shared/waveform.ts` plus `mode`.
 */

import { fmtClock } from '../shared/utils'
import { ACCENT_RGB, avg, bandAt, follow, loudOf, rgba, slot, type RenderArgs } from '../shared/waveform'
import type { BodyVoice, Mode } from './looks'

type BodyArgs = RenderArgs & { mode: Mode }
type Body = (a: BodyArgs) => void

const TAU = Math.PI * 2
const ERROR_RGB = '248,113,113'

/** Recording, dictating or paused: the body is "on". */
const awake = (m: Mode) => m === 'recording' || m === 'dictation' || m === 'paused'
/** Faint motion for silent settings tiles. */
const idleWave = (on: boolean, t: number, k = 0) => (on ? 0.1 + (Math.sin(t * 1.5 + k) * 0.5 + 0.5) * 0.12 : 0)

/* ------------------------------------------------------------------ Orb */

/** A droplet inside the orb: lows bend it, highs ripple its edge. */
function liquid({ ctx, width: S, levels, dt, state, accent = ACCENT_RGB, idleMotion = false, mode }: BodyArgs) {
  ctx.clearRect(0, 0, S, S)
  const R = S / 2
  const s = slot(state, 'liquid', () => ({ t: 0, e: [0, 0, 0], r: 0 }))
  s.t += dt
  const groups = [avg(levels, 0, 2), avg(levels, 3, 5), avg(levels, 6, 7)]
  for (let k = 0; k < 3; k++) {
    s.e[k] = follow(s.e[k], Math.max(groups[k], idleWave(idleMotion && awake(mode), s.t, k)), dt, 0.4, 0.1)
  }
  s.r = follow(s.r, awake(mode) ? R * 0.3 + Math.max(...s.e) * R * 0.3 : 0, dt, 0.3, 0.15)
  if (s.r < 0.3) return

  const alpha = mode === 'paused' ? 0.45 : 0.92
  const shape = (phase: number, scale: number) => {
    ctx.beginPath()
    for (let k = 0; k <= 56; k++) {
      const th = (k / 56) * TAU
      const wob = 1
        + s.e[0] * 0.18 * Math.sin(2 * th + s.t * 2.1 + phase)
        + s.e[1] * 0.15 * Math.sin(3 * th - s.t * 2.9 + phase)
        + s.e[2] * 0.12 * Math.sin(5 * th + s.t * 4.3 + phase)
        + 0.03 * Math.sin(4 * th + s.t * 1.1)
      const x = R + Math.cos(th) * s.r * wob * scale
      const y = R + Math.sin(th) * s.r * wob * scale
      if (k === 0) ctx.moveTo(x, y)
      else ctx.lineTo(x, y)
    }
    ctx.closePath()
  }
  shape(1.4, 1.25)
  ctx.fillStyle = rgba(accent, alpha * 0.22)
  ctx.fill()
  shape(0, 1)
  ctx.fillStyle = rgba(accent, alpha)
  ctx.fill()
}

/** A core that swells with you and sends out a ring on each syllable. */
function ripple({ ctx, width: S, levels, dt, state, accent = ACCENT_RGB, idleMotion = false, mode }: BodyArgs) {
  ctx.clearRect(0, 0, S, S)
  const R = S / 2
  const s = slot(state, 'ripple', () => ({ t: 0, rings: [] as { r: number; a: number }[], prev: 0, since: 1, core: 0 }))
  s.t += dt
  s.since += dt
  const speaking = mode === 'recording' || mode === 'dictation'
  const loud = Math.max(loudOf(levels), speaking ? idleWave(idleMotion, s.t) : 0)

  if (speaking && loud > 0.16 && (loud - s.prev > 0.08 || s.since > 0.34)) {
    s.rings.push({ r: R * 0.28, a: Math.min(1, 0.35 + loud) })
    s.since = 0
  }
  s.prev = follow(s.prev, loud, dt, 0.9, 0.25)

  ctx.lineWidth = 1.4
  s.rings = s.rings.filter((ring) => {
    ring.r += R * 0.85 * dt
    ring.a -= dt * 0.9
    return ring.a > 0 && ring.r < R
  })
  for (const ring of s.rings) {
    ctx.strokeStyle = rgba(accent, ring.a * (1 - ring.r / R))
    ctx.beginPath()
    ctx.arc(R, R, ring.r, 0, TAU)
    ctx.stroke()
  }

  s.core = follow(s.core, awake(mode) ? R * 0.2 + loud * R * 0.18 : 0, dt, 0.5, 0.15)
  if (s.core < 0.3) return
  ctx.fillStyle = rgba(accent, mode === 'paused' ? 0.45 : 0.92)
  ctx.beginPath()
  ctx.arc(R, R, s.core, 0, TAU)
  ctx.fill()
}

/** A ring of segments around the mic, lit from the top down by band. While
 *  processing, a light chases round it instead of a spinner. */
function iris({ ctx, width: S, levels, dt, state, accent = ACCENT_RGB, idleMotion = false, mode }: BodyArgs) {
  ctx.clearRect(0, 0, S, S)
  const R = S / 2
  const SEG = 28
  const s = slot(state, 'iris', () => ({
    t: 0,
    rot: 0,
    v: new Array<number>(SEG).fill(0),
    seed: Array.from({ length: SEG }, () => Math.random() * TAU),
  }))
  s.t += dt
  s.rot += dt * 0.15
  const span = (TAU / SEG) * 0.62
  ctx.lineCap = 'round'

  for (let i = 0; i < SEG; i++) {
    const u = i / SEG
    const fromTop = Math.min(u, 1 - u) * 2
    const jitter = 0.75 + (Math.sin(s.t * 6 + s.seed[i]) * 0.5 + 0.5) * 0.4
    const target = mode === 'processing'
      ? Math.pow(Math.sin(u * Math.PI - s.t * 3) * 0.5 + 0.5, 6)
      : Math.max(bandAt(levels, fromTop) * jitter, awake(mode) ? idleWave(idleMotion, s.t, i * 0.4) : 0)
    s.v[i] = follow(s.v[i], target, dt, 0.5, 0.12)

    const a = u * TAU - Math.PI / 2 + s.rot
    const v = Math.min(1, s.v[i])
    ctx.lineWidth = 2.6 + v * 1.4
    ctx.strokeStyle = rgba(accent, 0.14 + v * 0.86)
    ctx.beginPath()
    ctx.arc(R, R, R * 0.74, a - span / 2, a + span / 2)
    ctx.stroke()
  }
}

/** Three nested circles, like a speaker cone: lows the rim, highs the dome. */
function core({ ctx, width: S, levels, dt, state, accent = ACCENT_RGB, idleMotion = false, mode }: BodyArgs) {
  ctx.clearRect(0, 0, S, S)
  const R = S / 2
  const s = slot(state, 'core', () => ({ t: 0, e: [0, 0, 0], k: 0 }))
  s.t += dt
  const groups = [avg(levels, 0, 2), avg(levels, 3, 5), avg(levels, 6, 7)]
  for (let k = 0; k < 3; k++) {
    s.e[k] = follow(s.e[k], Math.max(groups[k], awake(mode) ? idleWave(idleMotion, s.t, k) : 0), dt, 0.55, 0.14)
  }
  s.k = follow(s.k, awake(mode) ? 1 : 0, dt, 0.25, 0.15)
  if (s.k < 0.01) return
  const a = mode === 'paused' ? 0.5 : 1

  ctx.lineWidth = 1.5
  ctx.strokeStyle = rgba(accent, 0.55 * a)
  ctx.beginPath()
  ctx.arc(R, R, (R * 0.6 + s.e[0] * R * 0.28) * s.k, 0, TAU)
  ctx.stroke()

  ctx.fillStyle = rgba(accent, 0.26 * a)
  ctx.beginPath()
  ctx.arc(R, R, (R * 0.42 + s.e[1] * R * 0.2) * s.k, 0, TAU)
  ctx.fill()

  ctx.fillStyle = rgba(accent, 0.95 * a)
  ctx.beginPath()
  ctx.arc(R, R, (R * 0.2 + s.e[2] * R * 0.2 + Math.max(...s.e) * R * 0.06) * s.k, 0, TAU)
  ctx.fill()
}

/* --------------------------------------------------------------- Island */

/** The whole take so far as one row of bars, squeezed to fit as it grows. */
function timeline({ ctx, width: W, height: H, levels, dt, state, accent = ACCENT_RGB, mode }: BodyArgs) {
  ctx.clearRect(0, 0, W, H)
  const s = slot(state, 'timeline', () => ({ hist: [] as number[], acc: 0, peak: 0 }))
  if (!awake(mode)) {
    s.hist.length = 0
    s.acc = 0
    return
  }
  if (mode !== 'paused') {
    s.peak = Math.max(s.peak, loudOf(levels))
    s.acc += dt
    while (s.acc >= 0.06) {
      s.acc -= 0.06
      s.hist.push(s.peak)
      s.peak = 0
    }
  }

  const PITCH = 2.6
  const fit = Math.floor(W / PITCH)
  let bars = s.hist
  if (bars.length > fit) {
    const step = bars.length / fit
    bars = Array.from({ length: fit }, (_, i) => {
      let m = 0
      for (let j = Math.floor(i * step); j < Math.floor((i + 1) * step); j++) m = Math.max(m, s.hist[j])
      return m
    })
  }

  const mid = H / 2
  const base = mode === 'paused' ? 0.5 : 1
  ctx.lineCap = 'round'
  ctx.lineWidth = 1.6
  bars.forEach((v, i) => {
    const x = i * PITCH + 1
    const half = Math.max(0.8, v * (H / 2 - 1) * 0.9)
    ctx.strokeStyle = rgba(accent, (0.4 + 0.6 * (i / bars.length)) * base)
    ctx.beginPath()
    ctx.moveTo(x, mid - half)
    ctx.lineTo(x, mid + half)
    ctx.stroke()
  })
}

/** Fades a scrolling trace in from the left edge. */
function leftFade(ctx: CanvasRenderingContext2D, W: number, accent: string) {
  const fade = ctx.createLinearGradient(0, 0, W, 0)
  fade.addColorStop(0, rgba(accent, 0))
  fade.addColorStop(0.3, rgba(accent, 0.6))
  fade.addColorStop(1, rgba(accent, 1))
  return fade
}

/** A scrolling list of samples, one every `step` px, newest at the right. */
type Scroll = { pts: number[]; acc: number; t: number }

function scrollTo(s: Scroll, W: number, step: number) {
  const n = Math.ceil(W / step) + 2
  while (s.pts.length < n) s.pts.unshift(0)
  if (s.pts.length > n) s.pts.splice(0, s.pts.length - n)
  return n
}

/** A filled waveform scrolling in from the right, like an audio editor's. */
function stream({ ctx, width: W, height: H, levels, dt, state, accent = ACCENT_RGB, idleMotion = false, mode }: BodyArgs) {
  ctx.clearRect(0, 0, W, H)
  const STEP = 2
  const s = slot(state, 'stream', () => ({ pts: [] as number[], acc: 0, t: 0, peak: 0 }))
  const n = scrollTo(s, W, STEP)
  s.t += dt
  if (!awake(mode)) {
    s.pts.fill(0)
    return
  }
  if (mode !== 'paused') {
    s.peak = Math.max(s.peak, loudOf(levels), idleWave(idleMotion, s.t))
    s.acc += 40 * dt
    while (s.acc >= STEP) {
      s.acc -= STEP
      s.pts.push(s.peak)
      s.pts.shift()
      s.peak = 0
    }
  }

  const mid = H / 2
  const maxA = (H / 2 - 1) * 0.9
  const xAt = (i: number) => W - (n - 1 - i) * STEP - s.acc
  const half = (i: number) => Math.max(0.6, s.pts[i] * maxA)
  ctx.globalAlpha = mode === 'paused' ? 0.5 : 1
  ctx.beginPath()
  for (let i = 0; i < n; i++) ctx.lineTo(xAt(i), mid - half(i))
  for (let i = n - 1; i >= 0; i--) ctx.lineTo(xAt(i), mid + half(i))
  ctx.closePath()
  ctx.fillStyle = leftFade(ctx, W, accent)
  ctx.fill()
  ctx.globalAlpha = 1
}

/** One heartbeat-shaped blip, scaled by how loud the syllable was. */
const BLIP = [0.12, 0.2, 0, -0.12, 1, -0.6, 0.1, 0.28, 0.18, 0]

/** A heartbeat line: flat between words, a blip on every syllable. */
function beat({ ctx, width: W, height: H, levels, dt, state, accent = ACCENT_RGB, idleMotion = false, mode }: BodyArgs) {
  ctx.clearRect(0, 0, W, H)
  const STEP = 1.5
  const s = slot(state, 'beat', () => ({ pts: [] as number[], acc: 0, t: 0, prev: 0, cool: 0, queue: [] as number[] }))
  const n = scrollTo(s, W, STEP)
  s.t += dt
  if (!awake(mode)) {
    s.pts.fill(0)
    s.queue.length = 0
    return
  }
  if (mode !== 'paused') {
    const loud = Math.max(loudOf(levels), idleWave(idleMotion, s.t) * 1.6)
    s.cool -= dt
    if (s.cool <= 0 && loud > 0.2 && loud - s.prev > 0.05) {
      s.queue = BLIP.map((v) => v * Math.min(1, loud * 1.2))
      s.cool = 0.22
    }
    s.prev = follow(s.prev, loud, dt, 0.9, 0.2)
    s.acc += 60 * dt
    while (s.acc >= STEP) {
      s.acc -= STEP
      s.pts.push(s.queue.shift() ?? Math.sin(s.t * 40) * 0.015)
      s.pts.shift()
    }
  }

  const mid = H / 2
  const maxA = H / 2 - 1.5
  const xAt = (i: number) => W - (n - 1 - i) * STEP - s.acc
  ctx.globalAlpha = mode === 'paused' ? 0.5 : 1
  ctx.beginPath()
  for (let i = 0; i < n; i++) ctx.lineTo(xAt(i), mid - s.pts[i] * maxA)
  ctx.strokeStyle = leftFade(ctx, W, accent)
  ctx.lineWidth = 1.5
  ctx.lineJoin = 'round'
  ctx.stroke()
  ctx.beginPath()
  ctx.arc(xAt(n - 1), mid - s.pts[n - 1] * maxA, 1.6, 0, TAU)
  ctx.fillStyle = rgba(accent, 1)
  ctx.fill()
  ctx.globalAlpha = 1
}

/** Mirrored analyser columns across the bar, lows in the middle. */
function analyser({ ctx, width: W, height: H, levels, dt, state, accent = ACCENT_RGB, idleMotion = false, mode }: BodyArgs) {
  ctx.clearRect(0, 0, W, H)
  const PITCH = 6
  const N = Math.floor(W / PITCH)
  const s = slot(state, 'analyser', () => ({
    v: new Array<number>(N).fill(0),
    seed: Array.from({ length: N }, () => Math.random() * TAU),
    t: 0,
  }))
  if (s.v.length !== N) {
    s.v = new Array<number>(N).fill(0)
    s.seed = Array.from({ length: N }, () => Math.random() * TAU)
  }
  s.t += dt

  const mid = H / 2
  const maxA = (H / 2 - 1) * 0.9
  const x0 = (W - (N - 1) * PITCH) / 2
  ctx.lineCap = 'round'
  ctx.lineWidth = 2.6
  ctx.strokeStyle = rgba(accent, mode === 'paused' ? 0.45 : 0.92)
  ctx.beginPath()
  for (let i = 0; i < N; i++) {
    const u = N === 1 ? 0 : Math.abs((i / (N - 1)) * 2 - 1)
    const jitter = 0.7 + (Math.sin(s.t * 8 + s.seed[i]) * 0.5 + 0.5) * 0.5
    const idle = awake(mode) ? idleWave(idleMotion, s.t, i * 0.3) : 0
    s.v[i] = follow(s.v[i], Math.max(bandAt(levels, u) * jitter, idle), dt, 0.55, 0.14)
    const half = Math.max(0.3, Math.min(1, s.v[i]) * maxA)
    ctx.moveTo(x0 + i * PITCH, mid - half)
    ctx.lineTo(x0 + i * PITCH, mid + half)
  }
  ctx.stroke()
}

/* -------------------------------------------------------------- Display */

const PITCH = 3.4

/** 3×5 glyphs for the words the panel shows. */
const FONT: Record<string, string[]> = {
  A: ['010', '101', '111', '101', '101'],
  D: ['110', '101', '101', '101', '110'],
  E: ['111', '100', '110', '100', '111'],
  P: ['110', '101', '110', '100', '100'],
  R: ['110', '101', '110', '101', '101'],
  S: ['011', '100', '010', '001', '110'],
  U: ['101', '101', '101', '101', '111'],
  Y: ['101', '101', '010', '010', '010'],
}

type Grid = { cols: number; rows: number; ox: number; oy: number }

function gridOf(W: number, H: number): Grid {
  const cols = Math.floor((W - 8) / PITCH)
  const rows = Math.floor((H - 6) / PITCH)
  return { cols, rows, ox: (W - (cols - 1) * PITCH) / 2, oy: (H - (rows - 1) * PITCH) / 2 }
}

function write(cells: Float32Array, g: Grid, text: string) {
  const glyphs = [...text].map((ch) => FONT[ch])
  let c = Math.floor((g.cols - (glyphs.length * 4 - 1)) / 2)
  const r0 = Math.floor((g.rows - 5) / 2)
  for (const glyph of glyphs) {
    glyph.forEach((row, r) => [...row].forEach((bit, x) => {
      if (bit === '1') cells[(c + x) * g.rows + r0 + r] = 1
    }))
    c += 4
  }
}

/** A dot-matrix panel: level columns scroll by while you speak; it spells
 *  READY and PAUSE, and marches dashes while processing. */
function matrix({ ctx, width: W, height: H, levels, dt, state, accent = ACCENT_RGB, idleMotion = false, mode }: BodyArgs) {
  ctx.clearRect(0, 0, W, H)
  const g = gridOf(W, H)
  const s = slot(state, 'matrix', () => ({ cols: new Array<number>(g.cols).fill(0), acc: 0, peak: 0, t: 0 }))
  s.t += dt
  const cells = new Float32Array(g.cols * g.rows)

  if (mode === 'idle') write(cells, g, 'READY')
  else if (mode === 'paused') write(cells, g, 'PAUSE')
  else if (mode === 'processing') {
    const step = Math.floor(s.t * 12)
    for (let c = 0; c < g.cols; c++) {
      if ((c + step) % 6 >= 2) continue
      cells[c * g.rows + g.rows / 2 - 1] = 1
      cells[c * g.rows + g.rows / 2] = 1
    }
  } else {
    s.peak = Math.max(s.peak, loudOf(levels), idleWave(idleMotion, s.t))
    s.acc += dt
    while (s.acc >= 0.05) {
      s.acc -= 0.05
      s.cols.push(s.peak)
      s.cols.shift()
      s.peak = 0
    }
    const middle = (g.rows - 1) / 2
    for (let c = 0; c < g.cols; c++) {
      const half = s.cols[c] * (g.rows / 2) * 1.1
      const fade = 0.35 + 0.65 * (c / g.cols)
      for (let r = 0; r < g.rows; r++) {
        cells[c * g.rows + r] = Math.min(1, Math.max(0, half - Math.abs(r - middle) + 0.5)) * fade
      }
    }
  }

  for (let c = 0; c < g.cols; c++) {
    for (let r = 0; r < g.rows; r++) {
      ctx.fillStyle = rgba(accent, 0.1 + cells[c * g.rows + r] * 0.9)
      ctx.beginPath()
      ctx.arc(g.ox + c * PITCH, g.oy + r * PITCH, 1.05, 0, TAU)
      ctx.fill()
    }
  }
}

/** An analog VU meter: a sprung needle over a scale with a red zone, the
 *  take's time on one side and a REC light on the other. While processing,
 *  the needle drifts. */
function vu({ ctx, width: W, height: H, levels, dt, state, accent = ACCENT_RGB, idleMotion = false, mode }: BodyArgs) {
  ctx.clearRect(0, 0, W, H)
  const s = slot(state, 'vu', () => ({ a: 0, v: 0, t: 0, take: 0 }))
  s.t += dt
  // The take's length, like Island's timer: it runs through a pause, holds
  // while processing, and starts over from idle.
  if (awake(mode)) s.take += dt
  else if (mode === 'idle') s.take = 0
  const speaking = mode === 'recording' || mode === 'dictation'
  const loud = Math.max(loudOf(levels), speaking ? idleWave(idleMotion, s.t) : 0)
  const target = speaking ? Math.min(1.02, loud * 1.1) : mode === 'processing' ? (Math.sin(s.t * 1.8) * 0.5 + 0.5) * 0.55 : 0
  // A real needle has mass: a damped spring, not an ease.
  s.v += ((target - s.a) * 110 - s.v * 15) * dt
  s.a = Math.min(1.05, Math.max(-0.02, s.a + s.v * dt))

  const px = W / 2
  const py = H + 8
  const r = H - 3
  const angle = (f: number) => -Math.PI / 2 - 0.85 + 1.7 * f
  const RED = 0.78

  ctx.lineWidth = 1
  ctx.strokeStyle = rgba(accent, 0.45)
  ctx.beginPath()
  ctx.arc(px, py, r, angle(0), angle(RED))
  ctx.stroke()
  ctx.strokeStyle = rgba(ERROR_RGB, 0.85)
  ctx.beginPath()
  ctx.arc(px, py, r, angle(RED), angle(1))
  ctx.stroke()

  for (let i = 0; i <= 10; i++) {
    const f = i / 10
    const a = angle(f)
    const len = i % 2 ? 2.5 : 4.5
    ctx.strokeStyle = f > RED ? rgba(ERROR_RGB, 0.85) : rgba(accent, 0.55)
    ctx.beginPath()
    ctx.moveTo(px + Math.cos(a) * r, py + Math.sin(a) * r)
    ctx.lineTo(px + Math.cos(a) * (r + len), py + Math.sin(a) * (r + len))
    ctx.stroke()
  }

  ctx.font = '600 7px Inter, system-ui, sans-serif'
  ctx.textAlign = 'center'
  ctx.fillStyle = rgba(accent, 0.55)
  ctx.fillText('VU', px, H * 0.74)

  const a = angle(Math.max(0, Math.min(1, s.a)))
  ctx.lineWidth = 1.2
  ctx.lineCap = 'round'
  ctx.strokeStyle = rgba(accent, mode === 'idle' ? 0.6 : 1)
  ctx.beginPath()
  ctx.moveTo(px, py)
  ctx.lineTo(px + Math.cos(a) * (r + 3), py + Math.sin(a) * (r + 3))
  ctx.stroke()

  // Either side of the dial, each centred in its gap: the take's time, and a
  // REC light that is steady while recording, blinks while paused and is dark
  // otherwise.
  const side = (px - Math.sin(0.85) * (r + 4.5)) / 2
  const mid = H / 2 + 1
  ctx.font = '600 9px Inter, system-ui, sans-serif'
  ctx.textBaseline = 'middle'
  ctx.fillStyle = rgba(accent, mode === 'idle' ? 0.4 : 0.85)
  ctx.fillText(fmtClock(Math.floor(s.take)), side, mid)

  const lit = speaking ? 1 : mode === 'paused' ? (Math.sin(s.t * TAU) > 0 ? 1 : 0.2) : 0.2
  ctx.textAlign = 'left'
  ctx.fillStyle = rgba(accent, mode === 'idle' ? 0.4 : 0.85)
  ctx.fillText('REC', W - side - 5.5, mid)
  ctx.fillStyle = rgba(ERROR_RGB, lit)
  ctx.beginPath()
  ctx.arc(W - side - 10, mid - 0.5, 2, 0, TAU)
  ctx.fill()
  ctx.textBaseline = 'alphabetic'
}

export const BODIES: Record<BodyVoice, Body> = {
  liquid, ripple, iris, core,
  timeline, stream, beat, analyser,
  matrix, vu,
}
