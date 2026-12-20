import { useLayoutEffect, useRef, type RefObject } from 'react'
import { subscribeLive, subscribeWhileVisible } from '../shared/frameClock'
import type { RenderState } from '../shared/waveform'
import type { BodyVoice, Mode } from './looks'
import { BODIES } from './voices'

const SILENT: number[] = []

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
 *  handling, plus the pill's mode. Levels count only while speaking. */
export function BodyCanvas({ voice, width, height, mode, levelsRef, accent, preview = false, className = 'pill__body' }: Props) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null)
  const stateRef = useRef<RenderState>({})
  const modeRef = useRef(mode)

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
    ctx.scale(dpr, dpr)

    const draw = (dt: number) => {
      const m = modeRef.current
      const levels = m === 'recording' || m === 'dictation' ? levelsRef.current : SILENT
      render({ ctx, width, height, levels, dt, state: stateRef.current, accent, idleMotion: preview, mode: m })
    }
    // Resizing clears the backing store; repaint before it can show blank.
    draw(0)
    return preview ? subscribeWhileVisible(canvas, draw) : subscribeLive(draw)
  }, [voice, width, height, accent, preview, levelsRef])

  return <canvas ref={canvasRef} className={className} style={{ width, height }} />
}
