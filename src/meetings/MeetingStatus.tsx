import { useState } from 'react'
import { ArrowClockwiseIcon, MicrophoneIcon, WarningCircleIcon, XIcon } from '@phosphor-icons/react'
import { commands, type MeetingDetail, type Phase } from '../shared/bindings'
import { Button } from '../shared/ui/Button'
import { useSlice } from '../app/mirror'
import { attempt, retryMeeting } from './actions'
import { Center, State } from './Center'
import { useAskDelete } from './askDelete'
import { PHASE_LABEL } from './format'
import { useMeetings, usePaused, usePhase, useProcessingId, useProgress } from './queries'

const PHASES: Phase[] = ['transcribing', 'labelling', 'summarizing']

/** A meeting that is waiting or being worked on: which step, a bar, a way out.
 *  `progress` null is waiting, shown as light sliding along an empty bar. */
function Working({ id, eyebrow, title, progress, hint }: {
  id: number
  eyebrow: string
  title: string
  progress: number | null
  hint: string
}) {
  const [canceling, setCanceling] = useState(false)
  const cancel = async () => {
    setCanceling(true)
    await attempt(() => commands.cancelMeetingProcessing(id), 'Could not cancel')
    setCanceling(false)
  }
  return (
    <Center>
      <div className="flex w-80 flex-col items-center text-center">
        <p className="mb-1.5 h-4.5 text-xs font-semibold text-muted tabular-nums">{eyebrow}</p>
        <h2 className="text-md font-semibold tracking-tight text-fg">{title}</h2>
        <span
          role="progressbar"
          aria-label={title}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={progress === null ? undefined : Math.round(progress * 100)}
          className="relative mt-4.5 block h-1 w-65 overflow-hidden rounded-sm bg-line-soft"
        >
          {progress === null ? (
            <span className="absolute inset-y-0 left-0 w-[30%] animate-[bar-slide_1.6s_var(--ease-out-quint)_infinite] rounded-sm bg-accent/45" />
          ) : (
            // Scaled, not sized, so its updates never lay out the page.
            <span className="absolute inset-0 origin-left rounded-sm bg-accent transition-transform duration-200 ease-linear" style={{ transform: `scaleX(${progress})` }} />
          )}
        </span>
        <p className="mt-2.5 min-h-5 text-sm text-muted tabular-nums">{hint}</p>
        <div className="mt-5.5 flex gap-2">
          <Button variant="ghost" disabled={canceling} onClick={() => void cancel()}>
            <XIcon size={12} weight="bold" />Cancel
          </Button>
        </div>
      </div>
    </Center>
  )
}

function Queued({ id }: { id: number }) {
  const processingId = useProcessingId()
  const ahead = useMeetings().data?.find(meeting => meeting.id === processingId)?.title
  return <Working id={id} eyebrow="Queued" title="Waiting in line" progress={null} hint={ahead ? `Starts after “${ahead}”` : 'Starting…'} />
}

function Processing({ id }: { id: number }) {
  const phase = usePhase(id)
  const paused = usePaused(id)
  const progress = useProgress(id) ?? 0
  const summary = useSlice('settings', settings => settings.meetings.summary)
  const step = phase ? PHASES.indexOf(phase) + 1 : 1
  const hint = paused ? 'Waiting for dictation to finish' : progress > 0 ? `${Math.floor(progress * 100)}%` : ''
  return (
    <Working
      id={id}
      eyebrow={`Step ${step} of ${Math.max(summary ? 3 : 2, step)}`}
      title={phase ? PHASE_LABEL[phase] : 'Processing'}
      progress={progress}
      hint={hint}
    />
  )
}

function Failed({ id, title, error }: { id: number; title: string; error: string | null }) {
  const askDelete = useAskDelete()
  const [retrying, setRetrying] = useState(false)
  const retry = async () => {
    setRetrying(true)
    await retryMeeting(id)
    setRetrying(false)
  }
  return (
    <State icon={<WarningCircleIcon size={20} />} tone="danger" title="Couldn't finish this meeting" hint={error ?? 'Something went wrong.'}>
      <Button variant="tinted" disabled={retrying} onClick={() => void retry()}>
        <ArrowClockwiseIcon size={12} weight="bold" />Retry
      </Button>
      <Button variant="ghost" onClick={() => askDelete({ id, title })}>Delete</Button>
    </State>
  )
}

/** What a meeting that isn't done is doing, or why it stopped. */
export function MeetingStatus({ meeting }: { meeting: MeetingDetail }) {
  switch (meeting.status) {
    case 'queued':
      return <Queued id={meeting.id} />
    case 'processing':
      return <Processing id={meeting.id} />
    case 'failed':
      return <Failed id={meeting.id} title={meeting.title} error={meeting.error} />
    // Only a recording that a quit interrupted gets here; the live one has its own panel.
    case 'recording':
      return <InterruptedRecording id={meeting.id} title={meeting.title} />
    case 'done':
      return null
  }
}

function InterruptedRecording({ id, title }: { id: number; title: string }) {
  const askDelete = useAskDelete()
  return (
    <State icon={<MicrophoneIcon size={18} />} title="This recording was interrupted" hint="">
      <Button variant="danger" onClick={() => askDelete({ id, title })}>Delete</Button>
    </State>
  )
}
