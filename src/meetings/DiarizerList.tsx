import { useState } from 'react'
import { toast } from 'sonner'
import { commands, type CatalogDiarizer } from '../shared/bindings'
import { extractErrorMessage } from '../shared/errors'
import { mirrored, useSlice } from '../app/mirror'
import { useChoice } from '../app/useChoice'
import { ModelCardFrame, ModelCardHeader, ModelDescription, ModelFact, ModelFacts, ModelFooter } from '../features/models/CardParts'
import { formatModelSize } from '../features/models/models'
import { useModelsOnDisk } from '../features/models/queries'
import { ConfirmModal } from '../shared/ui/ConfirmModal'
import { useDiarizers } from './queries'

function DiarizerCard({ diarizer, selected, installed, onUse, onDelete }: {
  diarizer: CatalogDiarizer
  selected: boolean
  installed: boolean
  onUse: () => void
  onDelete: () => void
}) {
  return (
    <li className="flex *:flex-1">
      <ModelCardFrame selected={selected}>
        <ModelCardHeader
          family={diarizer.family}
          name={diarizer.displayName}
          badges={diarizer.recommended && <span className="rounded-md bg-accent-soft px-1.5 font-semibold text-accent-ink">Recommended</span>}
        />
        <ModelDescription family={diarizer.family} name={diarizer.displayName} text={diarizer.description} />
        <ModelFacts>
          <ModelFact label="Speakers">Up to {diarizer.maxSpeakers}</ModelFact>
          <ModelFact label="Size">{formatModelSize(diarizer.sizeBytes)}</ModelFact>
        </ModelFacts>
        <ModelFooter
          id={diarizer.id}
          sizeBytes={diarizer.sizeBytes}
          installed={installed}
          loaded={selected}
          onUse={onUse}
          onDelete={onDelete}
        />
      </ModelCardFrame>
    </li>
  )
}

const saveDiarizer = (id: string) => commands.setMeetingSetting({ kind: 'diarizer', value: id })
const saveFailed = (e: unknown) => toast.error(extractErrorMessage(e, 'Could not choose the speaker model'))

/** The speaker models: which one labels new meetings, and the files of each. */
export function DiarizerList() {
  const catalog = useDiarizers().data ?? []
  const onDisk = useModelsOnDisk()
  const saved = useSlice('settings', settings => settings.meetings.diarizer)
  const { pending, choose } = useChoice('settings', 'meetings.diarizer', saveDiarizer, saveFailed)
  const [target, setTarget] = useState<CatalogDiarizer | null>(null)
  const [open, setOpen] = useState(false)
  const chosen = pending?.value ?? saved

  const remove = async (diarizer: CatalogDiarizer) => {
    setOpen(false)
    try {
      const { rev } = await commands.deleteModel(diarizer.id)
      await mirrored(rev)
      toast.success(`${diarizer.displayName} deleted`)
    } catch (e) {
      toast.error(extractErrorMessage(e, 'Failed to delete model'))
    }
  }

  return (
    <>
      <ul className="grid grid-cols-2 gap-3" aria-label="Speaker models">
        {catalog.map(diarizer => (
          <DiarizerCard
            key={diarizer.id}
            diarizer={diarizer}
            selected={diarizer.id === chosen}
            installed={onDisk.some(model => model.variant === diarizer.id)}
            onUse={() => choose(diarizer.id)}
            onDelete={() => { setTarget(diarizer); setOpen(true) }}
          />
        ))}
      </ul>
      <ConfirmModal
        open={open}
        title="Delete this speaker model?"
        confirmLabel="Delete"
        onClose={() => setOpen(false)}
        onConfirm={() => target && void remove(target)}
      >
        {target?.displayName} is removed from this PC. Meetings can't label speakers until a speaker model is downloaded again.
      </ConfirmModal>
    </>
  )
}
