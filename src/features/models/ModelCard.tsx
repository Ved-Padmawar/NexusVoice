import { memo } from 'react'
import { isStreaming, formatModelSize, PICK_LABEL, type CatalogModel, type ModelId, type PickRole } from './models'
import { cn } from '../../shared/utils'
import { AccuracyMeter } from './Meter'
import { ModelCardFrame, ModelCardHeader, ModelDescription, ModelFact, ModelFacts, ModelFooter } from './CardParts'

export const ModelCard = memo(function ModelCard({
  model,
  loaded,
  waiting,
  installed,
  role,
  errorPercent,
  language,
  disabled,
  onUse,
}: {
  model: CatalogModel
  loaded: boolean
  /** Chosen, but the recording in progress finishes on the previous model. */
  waiting: boolean
  installed: boolean
  /** Its role among the recommended picks. */
  role: PickRole | null
  /** Words wrong in `language`: `null` unmeasured, `undefined` not spoken. */
  errorPercent: number | null | undefined
  language: string
  disabled: boolean
  onUse: (id: ModelId) => void
}) {
  return (
    <ModelCardFrame selected={loaded}>
      <ModelCardHeader
        family={model.family}
        name={model.displayName}
        badges={<>
          {isStreaming(model) && <span className="rounded-md bg-accent-2-soft px-1.5 font-semibold text-accent-2-ink">Streaming</span>}
          {role && (
            <span className={cn('rounded-md px-1.5 font-semibold', role === 'best' ? 'bg-accent-soft text-accent-ink' : 'bg-field text-fg-2')}>
              {PICK_LABEL[role]}
            </span>
          )}
        </>}
      />

      <ModelDescription family={model.family} name={model.displayName} text={model.detail} />

      <ModelFacts>
        <ModelFact label="Accuracy"><AccuracyMeter errorPercent={errorPercent} language={language} /></ModelFact>
        <ModelFact label="Size">{formatModelSize(model.sizeBytes)}</ModelFact>
        <ModelFact label="Languages">{model.multilingual ? 'Multilingual' : 'English'}</ModelFact>
      </ModelFacts>

      <ModelFooter
        id={model.id}
        sizeBytes={model.sizeBytes}
        installed={installed}
        loaded={loaded}
        waiting={waiting}
        disabled={disabled}
        onUse={() => onUse(model.id)}
      />
    </ModelCardFrame>
  )
})
