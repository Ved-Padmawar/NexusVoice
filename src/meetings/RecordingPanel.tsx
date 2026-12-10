import { useState } from 'react'
import { StopIcon, TrashIcon } from '@phosphor-icons/react'
import { commands } from '../shared/bindings'
import { Button } from '../shared/ui/Button'
import { fmtClock } from '../shared/utils'
import { attempt } from './actions'
import { Center } from './Center'
import { useAskDelete } from './askDelete'
import { LevelWave } from './LevelWave'
import { useMeetings, useRecordingSeconds } from './queries'

function Timer() {
  return <p role="timer" className="mt-2.5 text-[60px] leading-none font-bold tracking-[-0.03em] text-fg tabular-nums">{fmtClock(useRecordingSeconds())}</p>
}

/** The meeting being recorded: how long, how loud, and how to end it. It has
 *  its own Stop and Discard, so it shows no header. */
export function RecordingPanel({ id, onStopped }: { id: number; onStopped: (id: number) => void }) {
  const [stopping, setStopping] = useState(false)
  const askDelete = useAskDelete()
  const title = useMeetings().data?.find(meeting => meeting.id === id)?.title ?? 'this meeting'

  const stop = async () => {
    setStopping(true)
    await attempt(async () => {
      await commands.stopMeeting()
      onStopped(id)
    }, 'Could not stop the meeting')
    setStopping(false)
  }

  return (
    <Center>
      <div className="flex flex-col items-center">
        <p className="inline-flex h-4.5 items-center gap-2 text-sm font-semibold text-danger">
          <span aria-hidden="true" className="size-2 animate-pulse rounded-full bg-current" />Recording
        </p>
        <Timer />
        <LevelWave />
        <div className="mt-8.5 flex gap-2">
          <Button variant="primary" size="lg" disabled={stopping} onClick={() => void stop()}>
            <StopIcon size={13} weight="fill" />Stop
          </Button>
          <Button variant="danger" size="lg" disabled={stopping} onClick={() => askDelete({ id, title })}>
            <TrashIcon size={13} weight="bold" />Discard
          </Button>
        </div>
      </div>
    </Center>
  )
}
