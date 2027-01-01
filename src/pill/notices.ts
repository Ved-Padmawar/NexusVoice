import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { useDelayedFlag, useFlash } from '../shared/hooks'
import { useSlice } from '../shared/mirror'

/** `wait` turns a spinner until the thing it names is over. */
export type Notice = { tone: 'good' | 'warn' | 'error' | 'wait'; text: string }

const wait = (text: string): Notice => ({ tone: 'wait', text })
const good = (text: string): Notice => ({ tone: 'good', text })

const WAITS = {
  restarting: wait('The engine stopped. Restarting it…'),
  listening: wait('Loading the model. Keep talking.'),
  loading: wait('Loading the model…'),
  transcribing: wait('Still transcribing…'),
  formatting: wait('Waiting for smart formatting…'),
  reconnecting: wait('Reconnecting to your server…'),
  permission: wait('Your desktop asks if NexusVoice may type. Find its window and allow it.'),
  pasting: wait('Waiting to paste…'),
}
type Wait = keyof typeof WAITS

/** What a wait turns into once it worked. The others end in the text itself. */
const DONE: Partial<Record<Wait, Notice>> = {
  restarting: good('Engine restarted'),
  listening: good('Model ready'),
  loading: good('Model ready'),
  reconnecting: good('Server reconnected'),
}
const DONE_MS = 1500

/** A wait shorter than this says nothing. */
const PATIENCE_MS = { loading: 1000, blocked: 1000, finishing: 4000 }

/** What keeps the user waiting, then briefly that it is over. Only while they
 *  use the pill: an engine loading on its own interrupts nobody. */
export function useWaitNotice(): Notice | null {
  const { status, step } = useSlice('recording', recording => recording)
  const engine = useSlice('engine', engine => engine.state)
  const inUse = status !== 'idle'
  const finishing = status === 'processing'
  const loading = useDelayedFlag(engine === 'loading' && inUse, PATIENCE_MS.loading)
  const blocked = step === 'reconnecting' || step === 'permission'
  const longBlocked = useDelayedFlag(blocked, PATIENCE_MS.blocked)
  const long = useDelayedFlag(finishing, PATIENCE_MS.finishing)

  let waiting: Wait | null = null
  if (engine === 'restarting' && inUse) waiting = 'restarting'
  else if (loading && engine === 'loading') waiting = finishing ? 'loading' : 'listening'
  else if (blocked) waiting = longBlocked ? step : null
  else if (long && finishing) waiting = step ?? 'transcribing'

  const [done, flashDone] = useFlash<Notice | null>(null, DONE_MS)
  const before = useRef<Wait | null>(null)
  // Before paint, so the spinner becomes the tick without a gap.
  useLayoutEffect(() => {
    const was = before.current
    before.current = waiting
    if (!was || was === waiting) return
    const done = DONE[was]
    const worked = was === 'reconnecting' ? finishing : engine === 'ready'
    if (done && worked) flashDone(done)
  }, [waiting, finishing, engine, flashDone])

  return done ?? (waiting && WAITS[waiting])
}

const FADE_MS = 200

/** `notice`, kept on screen while it fades out. */
export function useFadingNotice(notice: Notice | null): { shown: Notice | null; leaving: boolean } {
  const [kept, setKept] = useState(notice)
  if (notice && (notice.text !== kept?.text || notice.tone !== kept.tone)) setKept(notice)
  const leaving = notice === null
  useEffect(() => {
    if (!leaving) return
    const timer = setTimeout(() => setKept(null), FADE_MS)
    return () => clearTimeout(timer)
  }, [leaving])
  return { shown: notice ?? kept, leaving }
}
