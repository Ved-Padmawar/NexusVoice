import { useEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from 'react'
import { toast } from 'sonner'
import {
  BookOpenTextIcon, ChartBarIcon, ClockIcon, GraduationCapIcon, PencilSimpleIcon, PlusIcon, SortAscendingIcon, TrashIcon,
} from '@phosphor-icons/react'
import { PageTitle } from '../../app/PageTitle'
import { useSlice } from '../../shared/mirror'
import { useDictionary, useUpdateDictionary, useDeleteDictionaryEntry } from './queries'
import { cn } from '../../shared/utils'
import { Button } from '../../shared/ui/Button'
import { IconButton } from '../../shared/ui/IconButton'
import { Kbd } from '../../shared/ui/Kbd'
import { SearchInput } from '../../shared/ui/SearchInput'
import { Select, type SelectOption } from '../../shared/ui/Select'
import { TextInput } from '../../shared/ui/TextInput'

type SortKey = 'hits' | 'az' | 'recent'
const SORTS: SelectOption<SortKey>[] = [
  { value: 'hits', label: 'Most used', icon: <ChartBarIcon size={14} weight="fill" /> },
  { value: 'az', label: 'A to Z', icon: <SortAscendingIcon size={14} weight="bold" /> },
  { value: 'recent', label: 'Newest first', icon: <ClockIcon size={14} weight="fill" /> },
]

const NEW = 'new'
type EditId = number | typeof NEW | null

const cell = 'h-10.5 px-2.5 border-b border-line-soft first:pl-7 last:pr-4.5'
const headCell = 'sticky top-0 z-2 h-8.5 bg-bg px-2.5 text-left text-xs font-semibold tracking-widest text-muted uppercase shadow-[inset_0_-1px_0_var(--border)] first:pl-7 last:pr-4.5'

/** Sits in its own column, so it stays centred between the two entries in every row. */
function ArrowCell() {
  return (
    <td className={cn(cell, 'px-0')} aria-hidden="true">
      <svg className="mx-auto block h-4 w-10 text-muted" viewBox="0 0 48 16">
        <path d="M2 8h44M41.5 3.5 46 8l-4.5 4.5" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    </td>
  )
}

/** One line of text, with a tooltip only while it is cut off. */
function Word({ className, children }: { className: string; children: string }) {
  return (
    <span
      onPointerEnter={({ currentTarget: el }) => { el.title = el.scrollWidth > el.clientWidth ? children : '' }}
      className={cn('block truncate', className)}
    >
      {children}
    </span>
  )
}

export function Dictionary() {
  const learns = useSlice('settings', settings => settings.learnWords)
  const dictionary = useDictionary()
  const updateDictionary = useUpdateDictionary()
  const deleteEntry = useDeleteDictionaryEntry()

  const [query, setQuery] = useState('')
  const [sort, setSort] = useState<SortKey>('hits')
  const searchRef = useRef<HTMLInputElement>(null)

  const [editId, setEditId] = useState<EditId>(null)
  const [editTerm, setEditTerm] = useState('')
  const [editReplacement, setEditReplacement] = useState('')
  const [saving, setSaving] = useState(false)

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== '/' || e.ctrlKey || e.metaKey || e.altKey) return
      if ((e.target as HTMLElement).matches('input, textarea, select')) return
      e.preventDefault()
      searchRef.current?.focus()
    }
    document.addEventListener('keydown', onKey)
    return () => document.removeEventListener('keydown', onKey)
  }, [])

  const shown = useMemo(() => {
    const q = query.trim().toLowerCase()
    return dictionary
      .filter(d => d.id === editId || `${d.term} ${d.replacement}`.toLowerCase().includes(q))
      .sort((a, b) => sort === 'az' ? a.term.localeCompare(b.term) : sort === 'recent' ? b.id - a.id : b.hits - a.hits)
  }, [dictionary, query, sort, editId])

  const startEdit = (id: EditId, term = '', replacement = '') => {
    setEditId(id); setEditTerm(term); setEditReplacement(replacement)
  }
  const cancelEdit = () => startEdit(null)

  const canSave = !saving && !!editTerm.trim() && !!editReplacement.trim()
  const commitEdit = async () => {
    const t = editTerm.trim(), r = editReplacement.trim()
    if (!t || !r) return
    setSaving(true)
    try {
      await updateDictionary.mutateAsync({
        term: t,
        replacement: r,
        id: typeof editId === 'number' ? editId : undefined,
      })
      if (editId === NEW) { toast.success('Entry saved'); setQuery('') }
      cancelEdit()
    } catch {
      // The mutation reports the error; preserve the edit for retry.
    } finally { setSaving(false) }
  }

  const onEditKey = (e: ReactKeyboardEvent) => {
    if (e.key === 'Enter') { e.preventDefault(); void commitEdit() }
    if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); cancelEdit() }
  }

  const editing = (id: EditId, hits: string, key: string) => (
    <tr key={key} className="transition-opacity duration-150 starting:opacity-0 [&>td]:h-12 [&>td]:bg-accent-soft">
      <td className={cell}>
        <TextInput
          autoFocus
          aria-label="When it hears"
          placeholder="Heard word"
          autoComplete="off"
          value={editTerm}
          disabled={saving}
          onChange={e => setEditTerm(e.target.value)}
          onKeyDown={onEditKey}
          className="h-8 bg-panel"
        />
      </td>
      <ArrowCell />
      <td className={cell}>
        <TextInput
          aria-label="Write instead"
          placeholder="Replacement"
          autoComplete="off"
          value={editReplacement}
          disabled={saving}
          onChange={e => setEditReplacement(e.target.value)}
          onKeyDown={onEditKey}
          className="h-8 bg-panel font-semibold text-accent-ink"
        />
      </td>
      <td className={cn(cell, 'text-right text-xs text-fg-2 tabular-nums')}>{hits}</td>
      <td className={cell}>
        <div className="flex justify-end gap-2">
          <Button size="sm" variant="chip" onClick={cancelEdit}>Cancel</Button>
          <Button size="sm" variant="tinted" disabled={!canSave} onClick={() => void commitEdit()}>{id === NEW ? 'Add' : 'Save'}</Button>
        </div>
      </td>
    </tr>
  )

  const showEmpty = dictionary.length === 0 && editId !== NEW

  return (
    <div className="relative flex min-h-0 flex-col overflow-hidden pt-1.5">
      <div className="shrink-0 px-7">
        <PageTitle
          id="dictionary"
          note={dictionary.length > 0 && <span className="rounded-md px-1.5 text-xs leading-5 font-semibold text-muted tabular-nums ring-1 ring-line-soft ring-inset">{dictionary.length}</span>}
        />
      </div>

      <div className="flex shrink-0 items-center gap-2.5 px-7 pt-5 pb-3.5">
        <SearchInput
          ref={searchRef}
          value={query}
          onChange={setQuery}
          onKeyDown={e => { if (e.key === 'Escape') { setQuery(''); e.currentTarget.blur() } }}
          placeholder="Find a word…"
          aria-label="Search the dictionary"
          hint={<Kbd>/</Kbd>}
          wrapperClassName="w-80"
          className="h-8.5"
        />
        {/* Fixed width, so a pick doesn't move the button beside it. */}
        <div className="w-44 shrink-0">
          <Select aria-label="Sort words" prefix="Sort:" value={sort} options={SORTS} onChange={setSort} className="h-8.5" />
        </div>
        <Button variant="tinted" size="lg" className="h-8.5 px-3.5 text-sm" onClick={() => startEdit(NEW)}>
          <PlusIcon size={14} weight="bold" />Add word
        </Button>
      </div>

      <div className="page-scroll min-h-0 flex-1 overflow-y-auto overscroll-none">
        {showEmpty ? (
          // Centred on the page, not the list area under the toolbar.
          <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center gap-3 px-6 text-center">
            <span className="grid size-14 place-items-center rounded-2xl bg-accent-soft text-accent-ink">
              <BookOpenTextIcon size={28} weight="duotone" />
            </span>
            <p className="text-md font-semibold text-fg">No corrections yet</p>
            <p className="max-w-72 text-sm text-muted text-balance">Add the names and acronyms NexusVoice gets wrong{learns ? ', or fix one after a paste and it is learned' : ''}.</p>
          </div>
        ) : (
          <table className="w-full table-fixed border-separate border-spacing-0 text-sm">
            <colgroup><col className="w-[36%]" /><col className="w-16" /><col className="w-[36%]" /><col className="w-20" /><col /></colgroup>
            <thead>
              <tr>
                <th scope="col" className={headCell}>When it hears</th>
                <th aria-hidden="true" className={headCell} />
                <th scope="col" className={headCell}>Write instead</th>
                <th scope="col" className={cn(headCell, 'text-right')}>Uses</th>
                <th scope="col" aria-label="Actions" className={headCell} />
              </tr>
            </thead>
            <tbody>
              {editId === NEW && editing(NEW, '', NEW)}
              {shown.map(entry => entry.id === editId ? editing(entry.id, String(entry.hits), String(entry.id)) : (
                <tr
                  key={entry.id}
                  className="group cursor-pointer [&>td]:transition-colors [&:hover>td]:bg-[color-mix(in_oklab,var(--fg)_4%,var(--bg))]"
                  onClick={() => startEdit(entry.id, entry.term, entry.replacement)}
                >
                  <td className={cell}>
                    <Word className="text-fg-2">{entry.term}</Word>
                  </td>
                  <ArrowCell />
                  <td className={cell}>
                    <div className="flex items-center gap-1.5">
                      <Word className="font-semibold text-fg">{entry.replacement}</Word>
                      {entry.learned && (
                        <span className="shrink-0 text-muted" title="Learned from your correction">
                          <GraduationCapIcon size={14} weight="bold" aria-label="Learned from your correction" />
                        </span>
                      )}
                    </div>
                  </td>
                  <td className={cn(cell, 'text-right text-xs text-muted tabular-nums')}>{entry.hits}</td>
                  <td className={cell}>
                    <div className="flex justify-end gap-0.5 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100">
                      <IconButton
                        aria-label={`Edit ${entry.term}`}
                        onClick={e => { e.stopPropagation(); startEdit(entry.id, entry.term, entry.replacement) }}
                      >
                        <PencilSimpleIcon size={15} weight="bold" />
                      </IconButton>
                      <IconButton
                        tone="danger"
                        aria-label={`Delete ${entry.term}`}
                        onClick={e => { e.stopPropagation(); deleteEntry(entry) }}
                      >
                        <TrashIcon size={15} weight="bold" />
                      </IconButton>
                    </div>
                  </td>
                </tr>
              ))}
              {shown.length === 0 && editId !== NEW && (
                <tr><td colSpan={5} className="h-30 text-center text-muted">No word matches “{query.trim()}”</td></tr>
              )}
            </tbody>
          </table>
        )}
      </div>
    </div>
  )
}
