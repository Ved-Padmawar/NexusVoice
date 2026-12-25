import { useState, useCallback, useEffect, useMemo } from 'react'
import { CaretRightIcon, HardDrivesIcon } from '@phosphor-icons/react'
import { formatModelSize, isStreaming, pickRole, type CatalogModel, type ModelId } from '../models/models'
import { toast } from 'sonner'
import { extractErrorMessage } from '../../shared/errors'
import { cn } from '../../shared/utils'
import { Button } from '../../shared/ui/Button'
import { SectionState } from '../../shared/ui/SectionState'
import { SubTabs } from '../../shared/ui/SubTabs'
import { ModelCard } from '../models/ModelCard'
import { ModelManagerModal } from '../models/ModelManagerModal'
import {
  NO_MODELS, rescanModels, switchModel, useCatalog, useDownloadedModels, useModelInUse,
  useRankedLanguageName, useRanking,
} from '../models/queries'
import { useTranscribeOn } from '../server/queries'
import { ServerModal } from '../server/ServerModal'
import { ServerUnreachable, TranscribeOn } from '../server/TranscribeOn'
import { LanguageSection } from './LanguageSection'
import { useKeptByRecording } from './queries'

type Filter = 'all' | 'installed' | 'streaming' | 'multilingual'

const FILTERS: Record<Filter, string> = {
  all: 'All', installed: 'Downloaded', streaming: 'Streaming', multilingual: 'Multilingual',
}

/** The model catalog, filtered to what the chosen tab matches. */
export function VoiceTab() {
  const [modelSaving, setModelSaving] = useState(false)
  const [managerOpen, setManagerOpen] = useState(false)
  const [serverOpen, setServerOpen] = useState(false)
  const [filter, setFilter] = useState<Filter>('all')

  const catalogQuery = useCatalog()
  const catalog = catalogQuery.data ?? NO_MODELS
  const onDisk = useDownloadedModels()
  useEffect(rescanModels, [])
  const { server, link } = useTranscribeOn()
  // A server's models can only be seen and changed while it is connected.
  const reachable = server === null || link.kind === 'online'
  const loadedVariant = useModelInUse()
  const { picks, models: ranked } = useRanking()
  const errorById = useMemo(() => new Map(ranked.map(r => [r.id, r.errorPercent])), [ranked])
  const rankedIn = useRankedLanguageName()

  const onDiskVariants = useMemo(() => new Set(onDisk.map(m => m.variant)), [onDisk])
  const modelKept = useKeptByRecording('model')

  // On disk first, then the rest; smallest first. Choosing a model never reorders.
  const ordered = useMemo(() => {
    const rank = (m: CatalogModel) => (onDiskVariants.has(m.id) ? 0 : 1)
    return [...catalog].sort((a, b) => rank(a) - rank(b) || a.sizeBytes - b.sizeBytes)
  }, [catalog, onDiskVariants])

  const diskBytes = onDisk.reduce((a, m) => a + m.sizeBytes, 0)

  const matches = useCallback((m: CatalogModel, f: Filter) =>
    f === 'all' || (f === 'installed' ? onDiskVariants.has(m.id) : f === 'streaming' ? isStreaming(m) : m.multilingual),
  [onDiskVariants])

  const shown = ordered.filter(m => matches(m, filter))
  const filterOptions = (Object.keys(FILTERS) as Filter[]).map(f => ({
    value: f,
    label: <>{FILTERS[f]} <span className="tabular-nums">{ordered.filter(m => matches(m, f)).length}</span></>,
  }))

  // Only offered for a model on disk, so the override can't point at nothing.
  const handleUseModel = useCallback(async (v: ModelId) => {
    setModelSaving(true)
    try {
      await switchModel(v)
      toast.success('Model updated')
    } catch (e) {
      toast.error(extractErrorMessage(e, 'Could not switch model'))
    }
    finally { setModelSaving(false) }
  }, [])

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {/* Wraps as a whole group on a narrow window rather than pushing a control off the edge. */}
      <div className="mb-3 flex flex-wrap items-center gap-x-4 gap-y-3">
        <TranscribeOn onSettings={() => setServerOpen(true)} />
        <div inert={!reachable} className={cn('ml-auto flex items-center gap-3 transition-opacity', !reachable && 'opacity-45')}>
          <LanguageSection />
          <Button variant="chip" onClick={() => setManagerOpen(true)} className="group">
            <HardDrivesIcon size={14} weight="bold" className="text-accent-ink" />
            Manage downloads
            <span className="font-normal text-muted tabular-nums">{formatModelSize(diskBytes)}</span>
            <CaretRightIcon size={10} weight="bold" className="text-muted transition-transform group-hover:translate-x-0.5" />
          </Button>
        </div>
      </div>

      {reachable ? (
        <>
          <SubTabs value={filter} options={filterOptions} onChange={setFilter} aria-label="Filter models" />

          {/* Room for the in-use card's outline and the last row; the scrollbar sits
              in the page's right gutter instead of over the cards. */}
          <div className="tab-scroll @container mt-4 -mr-3.5 min-h-0 flex-1 overflow-y-auto overscroll-none pt-0.5 pr-1 pb-8 scrollbar-gutter-stable">
            <SectionState status={catalogQuery.status} error={catalogQuery.error?.message} onRetry={catalogQuery.refetch} skeleton={null}>
              {shown.length === 0 && (
                <p className="py-16 text-center text-sm text-muted">No models here yet.</p>
              )}
              <div className="grid grid-cols-2 gap-3 @3xl:grid-cols-3">
                {shown.map((model) => (
                  <ModelCard
                    key={model.id}
                    model={model}
                    loaded={loadedVariant === model.id}
                    waiting={loadedVariant === model.id && modelKept}
                    installed={onDiskVariants.has(model.id)}
                    role={pickRole(picks, model.id)}
                    errorPercent={errorById.get(model.id)}
                    language={rankedIn}
                    disabled={modelSaving}
                    onUse={handleUseModel}
                  />
                ))}
              </div>
            </SectionState>
          </div>
        </>
      ) : (
        <ServerUnreachable onSettings={() => setServerOpen(true)} />
      )}

      <ModelManagerModal open={managerOpen} onClose={() => setManagerOpen(false)} />
      <ServerModal open={serverOpen} onClose={() => setServerOpen(false)} />
    </div>
  )
}
