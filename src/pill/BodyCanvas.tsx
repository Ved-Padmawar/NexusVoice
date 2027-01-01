import { useLayoutEffect, useRef, type RefObject } from 'react'
import { subscribeLive, subscribeWhileVisible } from '../shared/frameClock'
import type { RenderState } from '../shared/waveform'
import type { BodyVoice, Mode } from './looks'
import { BODIES } from './voices'

const SILENT: number[] = []
/** An idle body still easing to rest takes about a second. */
const SETTLE_SECONDS = 2

type Props = {
  voice: BodyVoice
  width: number
  height: number
  mode: Mode
  levelsRef: RefObject<number[]>
  accent: string
  /** Settings previews: the ~30 fps clock, and faint motion in silence. */
  preview?: boolean
  className?: string
}

/** WaveformCanvas for a shape's body: the same clocks and backing-store
 *  handling, plus the pill's mode. Levels count only while speaking. An idle
 *  pill draws until it has settled, then not at all. */
export function BodyCanvas({ voice, width, height, mode, levelsRef, accent, preview = false, className = 'pill__body' }: Props) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null)
  const stateRef = useRef<RenderState>({})
  const modeRef = useRef(mode)
  const resting = !preview && mode === 'idle'

  useLayoutEffect(() => { modeRef.current = mode }, [mode])
  useLayoutEffect(() => { stateRef.current = {} }, [voice])

  useLayoutEffect(() => {
    const canvas = canvasRef.current
    if (!canvas) return
    const render = BODIES[voice]

    const dpr = window.devicePixelRatio || 1
    canvas.width = Math.round(width * dpr)
    canvas.height = Math.round(height * dpr)
    const ctx = canvas.getContext('2d')
    if (!ctx) return
    ctx.scale(canvas.width / width, canvas.height / height)

    const draw = (dt: number) => {
      const m = modeRef.current
      const levels = m === 'recording' || m === 'dictation' ? levelsRef.current : SILENT
      render({ ctx, width, height, levels, dt, state: stateRef.current, accent, idleMotion: preview, mode: m })
    }
    // Resizing clears the backing store; repaint before it can show blank.
    draw(0)
    if (preview) return subscribeWhileVisible(canvas, draw)
    let settling = SETTLE_SECONDS
    const stop = subscribeLive((dt) => {
      draw(dt)
      if (resting && (settling -= dt) <= 0) stop()
    })
    return stop
  }, [voice, width, height, accent, preview, resting, levelsRef])

  return <canvas ref={canvasRef} className={className} style={{ width, height }} />
}
