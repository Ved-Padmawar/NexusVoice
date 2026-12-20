import { useState, useRef } from 'react'
import { ArrowsClockwiseIcon, FileAudioIcon, XIcon } from '@phosphor-icons/react'
import type { JobSnapshot } from '../../shared/bindings'
import { cn, plural } from '../../shared/utils'
import { Popover } from '../../shared/ui/Popover'
import { cancelJob, useJob, useJobs } from './jobs'

/** Share done, 0 to 1. A NaN arrives as `null` and counts as not started. */
const progressOf = (job: JobSnapshot) => job.progress ?? 0

const jobStatus = (job: JobSnapshot) => {
  if (job.queued) return `Waiting · ${job.model}`
  if (job.paused) return 'Paused · dictation goes first'
  return `${job.model} · ${Math.floor(progressOf(job) * 100)}%`
}

/** A job's progress, status and Cancel, one line tall. */
function JobControls({ job, className }: { job: JobSnapshot; className?: string }) {
  return (
    <span className={cn('flex min-w-0 items-center gap-2.5 text-xs text-muted tabular-nums', className)}>
      <span className="relative h-1 min-w-12 max-w-48 flex-1 overflow-hidden rounded-full bg-line-soft">
        <span className="absolute inset-y-0 left-0 rounded-full bg-accent" style={{ width: `${progressOf(job) * 100}%` }} />
      </span>
      <span className="min-w-0 truncate">{jobStatus(job)}</span>
      <button type="button" onClick={() => void cancelJob(job.transcriptId)} className="inline-flex h-6 shrink-0 cursor-pointer items-center gap-1 rounded-md px-2 font-semibold text-fg-2 hover:bg-surface-hover hover:text-fg">
        <XIcon size={11} weight="bold" />Cancel
      </button>
    </span>
  )
}

/** A row's own job. Its own component, so only it wakes for progress. */
export function RowJob({ id }: { id: number }) {
  const job = useJob(id)
  if (!job) return null
  return (
    <>
      <span className="h-3.5 w-px shrink-0 bg-line-soft" />
      <JobControls job={job} className="flex-1" />
    </>
  )
}

/** Jobs whose rows a search, filter or feed error hides, so their Cancel is
 *  never out of reach. Shows nothing while every job's row is in the feed. */
export function HiddenJobs({ shown }: { shown: ReadonlySet<number> }) {
  const jobs = useJobs()
  const hidden = jobs.filter(job => !shown.has(job.transcriptId))
  return hidden.length > 0 ? <HiddenJobsChip jobs={hidden} /> : null
}

function HiddenJobsChip({ jobs }: { jobs: JobSnapshot[] }) {
  const anchorRef = useRef<HTMLButtonElement>(null)
  const [open, setOpen] = useState(false)
  return (
    <>
      <button
        ref={anchorRef}
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(o => !o)}
        className="flex h-6.5 cursor-pointer items-center gap-1.5 rounded-full bg-panel px-2.5 text-xs font-semibold text-fg-2 ring-1 ring-inset ring-line-soft transition-shadow hover:ring-line aria-expanded:ring-line"
      >
        <ArrowsClockwiseIcon size={12} weight="bold" />
        {plural(jobs.length, 'transcription')} running
      </button>
      <Popover open={open} onOpenChange={setOpen} anchorRef={anchorRef} placement="bottom-start" className="w-md">
        <ul className="py-1">
          {jobs.map(job => (
            <li key={job.transcriptId} className="flex h-10 items-center gap-3 pr-2 pl-3.5">
              {job.kind === 'import'
                ? <FileAudioIcon size={14} weight="duotone" className="shrink-0 text-fg-2" />
                : <ArrowsClockwiseIcon size={14} className="shrink-0 text-fg-2" />}
              <span className="min-w-0 flex-1 truncate text-xs font-semibold text-fg-2">{job.label}</span>
              <JobControls job={job} className="w-72 shrink-0" />
            </li>
          ))}
        </ul>
      </Popover>
    </>
  )
}
