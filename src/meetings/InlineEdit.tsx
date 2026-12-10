import { useLayoutEffect, useRef, useState, type KeyboardEvent } from 'react'
import { CheckIcon, XIcon } from '@phosphor-icons/react'
import { cn } from '../shared/utils'

type Props = {
  value: string
  /** Shown when the value is empty. */
  placeholder?: string
  /** Saves the new text; a refusal restores the old one. */
  onSave: (text: string) => Promise<unknown>
  /** Whether an empty text can be saved. */
  allowEmpty?: boolean
  /** Controlled: editing starts and stops with the parent (a menu's Rename).
   *  Left out, a click on the text starts it. */
  editing?: boolean
  onEditingChange?: (editing: boolean) => void
  /** Save and Cancel buttons beside the field. */
  withButtons?: boolean
  'aria-label': string
  className?: string
}

const ICON_BUTTON = 'grid size-7 shrink-0 cursor-pointer place-items-center rounded-lg text-muted hover:bg-surface-hover hover:text-fg'

function Field({ value, placeholder, onSave, allowEmpty, onDone, withButtons, label, className }: {
  value: string
  placeholder: string
  onSave: (text: string) => Promise<unknown>
  allowEmpty: boolean
  /** Editing is over; `text` is what to keep, or null to keep the old one. */
  onDone: (text: string | null) => void
  withButtons: boolean
  label: string
  className?: string
}) {
  const [draft, setDraft] = useState(value)
  const cancelled = useRef(false)
  const input = useRef<HTMLInputElement>(null)
  // Unmounting (the parent cancelling) must never save, whatever the browser does with focus.
  const closed = useRef(false)
  useLayoutEffect(() => () => { closed.current = true }, [])

  // Enter, Escape and the buttons all leave the field, so leaving is the one place that saves.
  const commit = () => {
    if (closed.current) return
    const text = draft.trim()
    const keep = cancelled.current || text === value || (!text && !allowEmpty) ? null : text
    if (keep !== null) void onSave(keep)
    onDone(keep)
  }
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === 'Escape') cancelled.current = true
    if (e.key === 'Enter' || e.key === 'Escape') (e.currentTarget as HTMLElement).blur()
  }
  const leave = (cancel: boolean) => {
    cancelled.current = cancel
    input.current?.blur()
  }
  // The buttons take no focus, so pressing one doesn't blur (and save) the field first.
  const keepFocus = (e: { preventDefault: () => void }) => e.preventDefault()

  return (
    <>
      <input
        ref={input}
        autoFocus
        aria-label={label}
        value={draft}
        placeholder={placeholder}
        onChange={e => setDraft(e.target.value)}
        onFocus={e => e.currentTarget.setSelectionRange(draft.length, draft.length)}
        onBlur={commit}
        onKeyDown={onKeyDown}
        className={cn('field-sizing-content min-w-12 rounded-sm bg-field text-fg caret-accent outline-none ring-1 ring-accent ring-inset', className)}
      />
      {withButtons && (
        <>
          <button type="button" aria-label="Save name" data-tip="Save" onMouseDown={keepFocus} onClick={() => leave(false)} className={ICON_BUTTON}>
            <CheckIcon size={15} weight="bold" />
          </button>
          <button type="button" aria-label="Cancel rename" data-tip="Cancel" onMouseDown={keepFocus} onClick={() => leave(true)} className={ICON_BUTTON}>
            <XIcon size={14} weight="bold" />
          </button>
        </>
      )}
    </>
  )
}

/** Text that becomes a field when clicked: Enter or leaving it saves, Escape
 *  cancels. The field is as wide as its text, so nothing around it moves. */
export function InlineEdit({
  value, placeholder = '', onSave, allowEmpty = false, editing, onEditingChange, withButtons = false, 'aria-label': label, className,
}: Props) {
  const [own, setOwn] = useState(false)
  const isEditing = editing ?? own
  const setEditing = onEditingChange ?? setOwn
  // What was saved, shown until the mirror brings it back.
  const [savedOver, setSavedOver] = useState<{ text: string; was: string } | null>(null)
  const saved = savedOver?.was === value ? savedOver.text : null

  if (!isEditing) {
    return (
      <button type="button" aria-label={label} onClick={() => setEditing(true)} className={cn('cursor-text rounded-sm text-left hover:bg-surface-hover', className)}>
        {(saved ?? value) || placeholder}
      </button>
    )
  }
  return (
    <Field
      value={saved ?? value}
      placeholder={placeholder}
      allowEmpty={allowEmpty}
      withButtons={withButtons}
      label={label}
      className={className}
      onSave={text => {
        setSavedOver({ text, was: value })
        return onSave(text).catch(() => setSavedOver(null))
      }}
      onDone={() => setEditing(false)}
    />
  )
}
