import { DownloadSimpleIcon, HourglassMediumIcon, XIcon } from '@phosphor-icons/react'
import type { Download } from '../../shared/bindings'
import { cancelDownload } from './queries'
import type { ModelId } from './models'

/** A download under way: its bar and percentage, or "Up next" while it waits,
 *  and a button to cancel it. */
export function DownloadProgress({ id, download }: { id: ModelId; download: Download }) {
  return (
    <div className="flex h-8 flex-1 items-center gap-2.5">
      {download.status === 'queued' ? (
        <span className="flex flex-1 items-center gap-1.5 text-xs font-semibold text-fg-2">
          <HourglassMediumIcon size={14} className="queue-glass text-accent-ink" />Up next
        </span>
      ) : (
        <>
          <DownloadSimpleIcon size={14} weight="bold" className="shrink-0 text-accent-ink" />
          <span className="h-1.5 flex-1 overflow-hidden rounded-full bg-fg/10">
            <span className="block h-full rounded-full bg-accent transition-[width] duration-300" style={{ width: `${download.progress}%` }} />
          </span>
          <span className="w-8 text-right text-xs font-semibold text-fg-2 tabular-nums">{download.progress}%</span>
        </>
      )}
      <button
        type="button"
        aria-label="Cancel download"
        onClick={() => void cancelDownload(id)}
        className="grid size-6 shrink-0 cursor-pointer place-items-center rounded-md text-muted hover:bg-danger-soft hover:text-danger"
      >
        <XIcon size={12} weight="bold" />
      </button>
    </div>
  )
}
