import { useEffect } from 'react'
import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { toast } from 'sonner'
import {
  commands, events, type Download_Serialize as Download, type DownloadedModel,
} from '../../shared/bindings'
import { mirrored, useSlice } from '../../shared/mirror'
import { queryClient } from '../../shared/queryClient'
import { queryKeys } from '../../shared/queryKeys'
import { useOnServer } from '../server/queries'
import type { CatalogModel, ModelId } from './models'

export const NO_MODELS: CatalogModel[] = []

/** Every model the app offers; it never changes while the app runs. */
const catalogOptions = {
  queryKey: queryKeys.catalog,
  queryFn: () => commands.getModelCatalog(),
  staleTime: Infinity,
}

export const useCatalog = () => useQuery(catalogOptions)

/** GPU, memory and backend. The backend can change when a model loads or the
 *  CUDA pack does, so each view that shows it asks again on both. */
export function useHardwareProfile() {
  const pack = useSlice('cuda', cuda => cuda?.pack)
  return useQuery({
    queryKey: queryKeys.hardwareProfile(pack),
    queryFn: () => commands.getHardwareProfile(),
    refetchOnMount: 'always',
    placeholderData: keepPreviousData,
  })
}

/** The downloaded models of whichever transcribes, this PC or the server. */
function useModels<R>(select: (models: DownloadedModel[]) => R): R {
  const onServer = useOnServer()
  const here = useSlice('models', select)
  const there = useSlice('server', server => select(server.models))
  return onServer ? there : here
}

/** Like {@link useModels}, for downloads. */
function useDownloads<R>(select: (downloads: Download[]) => R): R {
  const onServer = useOnServer()
  const here = useSlice('downloads', select)
  const there = useSlice('server', server => select(server.downloads))
  return onServer ? there : here
}

const all = <T>(list: T) => list

export function useDownloadedModels() {
  return useModels(all)
}

/** Dev and release share the model files and neither hears the other, so a
 *  list of them asks Rust to look again as it opens. */
export const rescanModels = () => { commands.rescanModels().catch(() => {}) }

/** The models on this PC's disk, looked at again as the view opens. */
export function useModelsOnDisk() {
  useEffect(rescanModels, [])
  return useSlice('models', all)
}

/** The models for the saved language on this machine, best first. */
export function useRanking() {
  return useSlice('settings', settings => settings.ranking)
}

/** The name of the language the ranking is for; auto-detect is ranked on English. */
export function useRankedLanguageName() {
  const language = useSlice('settings', settings => settings.ranking.language)
  const languages = useLanguages().data
  if (language === 'auto') return 'English'
  return languages?.find(l => l.code === language)?.name ?? language
}

/** Every language some model speaks; it never changes while the app runs. */
const languagesOptions = {
  queryKey: queryKeys.languages,
  queryFn: () => commands.getLanguages(),
  staleTime: Infinity,
}

export const useLanguages = () => useQuery(languagesOptions)

// Startup waits on these; a failed read shows in the screen that uses it.
export const prefetchCatalog = () => queryClient.query(catalogOptions).catch(() => {})

export const prefetchLanguages = () => queryClient.query(languagesOptions).catch(() => {})

/** Catalog id of the model recordings use; null while none is ready to. */
export function useModelInUse(): ModelId | null {
  // Set even with nothing downloaded, so it needs the file too.
  const active = useSlice('settings', settings => settings.activeModel)
  const onDisk = useSlice('models', models => models.some(model => model.variant === active))
  const onServer = useOnServer()
  const selected = useSlice('server', server => server.selected)
  if (onServer) return selected
  return onDisk ? active : null
}

export function useModelInUseName() {
  const id = useModelInUse()
  return useModels(models => models.find(model => model.variant === id)?.displayName)
}

export function useDownload(id: ModelId | null): Download | undefined {
  return useDownloads(downloads => downloads.find(download => download.id === id))
}

/** The furthest-behind pending download's progress, or null when none is.
 * A finished download never lowers it; a newly started one does. */
function summarizeDownloads(downloads: Download[]): number | null {
  const pending = downloads.filter(d => d.status !== 'error')
  if (pending.length === 0) return null
  return Math.min(...pending.map(d => d.progress))
}

/** One figure for every download in flight, so concurrent ones don't take turns. */
export function useDownloadSummary() {
  return useDownloads(summarizeDownloads)
}

/** Make `id`, a downloaded model, the one recordings use. Settles once the screen shows it. */
export async function switchModel(id: ModelId) {
  const { rev } = await commands.setModelOverride(id)
  await mirrored(rev)
}

/** Resolves false when the backend refused to start the download, else once
 * the screen shows it queued. With `activate`, Rust makes the model the
 * active one once it is on disk. */
export async function startDownload(id: ModelId, { activate = false } = {}): Promise<boolean> {
  try {
    const { rev } = await commands.startModelDownload(id, activate)
    await mirrored(rev)
    return true
  } catch {
    return false
  }
}

export async function cancelDownload(id: ModelId) {
  try {
    await commands.cancelModelDownload(id)
  } catch { /* the download list shows what Rust holds */ }
}

export function listenForLanguageReset() {
  return events.languageReset.listen(() => {
    toast.info('This model does not support your dictation language. Switched to English.')
  })
}
