import { TranslateIcon } from '@phosphor-icons/react'
import { Select } from '../../shared/ui/Select'

/** Matches `models::language::AUTO`. */
export const AUTO = 'auto'

/** The dictation language dropdown: auto-detect, a divider, then the languages. */
export function LanguageSelect({ value, languages, onChange, disabled }: {
  value: string
  languages: { code: string; name: string }[]
  onChange: (code: string) => void
  disabled?: boolean
}) {
  const options = languages.map(l => ({ value: l.code, label: l.name, dividerAfter: l.code === AUTO }))
  return (
    <Select
      value={value}
      options={options}
      onChange={(code) => { if (code !== value) onChange(code) }}
      aria-label="Language"
      placeholder="Language"
      icon={<TranslateIcon size={14} weight="bold" />}
      searchPlaceholder={`Search ${options.filter(o => o.value !== AUTO).length} languages`}
      disabled={disabled}
      className="h-8 rounded-lg text-xs font-semibold disabled:opacity-60"
    />
  )
}
