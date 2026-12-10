import { useEffect, useRef } from 'react'
import { subscribeEveryFrame } from '../shared/frameClock'
import { latest, listen } from '../app/mirror'

/** A bar is sampled this often, so the scroll is steady however seldom the level arrives. */
const SAMPLE_MS = 70
const STEP = 5
const BAR = 3
const MAX_BARS = 200

/** The recording as a voice memo draws it: the newest level enters at the right
 *  edge and the history scrolls left across the full width, fading out at both ends. */
export function LevelWave() {
  const canvas = useRef<HTMLCanvasElement>(null)

  useEffect(() => {
    const levels: number[] = []
    let smoothed = 0
    let sinceSample = 0
    const el = canvas.current
    const ctx = el?.getContext('2d')
    if (!el || !ctx) return

    // The level ticks several times a second; it is read here, not through React, so nothing redraws.
    let target = 0
    const readLevel = () => { target = latest('meetingSession').recording?.level ?? 0 }
    readLevel()
    const unlisten = listen(readLevel)

    // Size and colours are read when they change, not every frame: each read
    // would make the browser settle layout and styles first.
    let width = 0
    let height = 0
    let bar = ''
    let dot = ''
    let dpr = 1
    const measure = () => {
      dpr = window.devicePixelRatio || 1
      width = el.clientWidth
      height = el.clientHeight
      el.width = Math.round(width * dpr)
      el.height = Math.round(height * dpr)
      const style = getComputedStyle(el)
      bar = style.getPropertyValue('--fg-2')
      dot = style.getPropertyValue('--border')
    }
    measure()
    const resized = new ResizeObserver(measure)
    resized.observe(el)
    const themed = new MutationObserver(measure)
    themed.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] })

    const stop = subscribeEveryFrame(dt => {
      sinceSample += dt * 1000
      while (sinceSample >= SAMPLE_MS) {
        smoothed += (target - smoothed) * 0.6
        levels.push(smoothed)
        sinceSample -= SAMPLE_MS
      }
      if (levels.length > MAX_BARS) levels.splice(0, levels.length - MAX_BARS)

      const mid = height / 2
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
      ctx.clearRect(0, 0, width, height)
      const alpha = (x: number) => Math.max(0, Math.min(1, x / (width * 0.3), (width - x) / 28))
      const xOf = (k: number) => width - BAR - (k - 1 + sinceSample / SAMPLE_MS) * STEP

      ctx.fillStyle = bar
      for (let i = levels.length - 1, k = 0; i >= 0; i -= 1, k += 1) {
        const x = xOf(k)
        if (x < -BAR) break
        const h = Math.max(2, Math.sqrt(levels[i]) * (height - 8))
        ctx.globalAlpha = alpha(x)
        ctx.beginPath()
        ctx.roundRect(x, mid - h / 2, BAR, h, 1.5)
        ctx.fill()
      }
      // Until the recording fills the width, a dotted centre line holds its place.
      ctx.fillStyle = dot
      for (let x = xOf(levels.length); x > -BAR; x -= STEP) {
        ctx.globalAlpha = alpha(x)
        ctx.fillRect(x, mid - 0.75, BAR - 1, 1.5)
      }
      ctx.globalAlpha = 1
    })
    return () => {
      stop()
      unlisten()
      resized.disconnect()
      themed.disconnect()
    }
  }, [])

  return (
    <canvas
      ref={canvas}
      aria-hidden="true"
      className="mt-7.5 block h-22 w-100 min-[960px]:w-110"
    />
  )
}
