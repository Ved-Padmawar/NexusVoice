import { useMemo } from 'react'
import { TranslateIcon } from '@phosphor-icons/react'
import { Select, type SelectOption } from '../../shared/ui/Select'

/** Matches `models::language::AUTO`. */
export const AUTO = 'auto'

const TRANSLATE = <TranslateIcon size={14} weight="fill" />

function toOption({ code, name }: { code: string; name: string }): SelectOption<string> {
  if (code === AUTO) return { value: code, label: name, icon: <span className="min-w-5.5">{TRANSLATE}</span>, dividerAfter: true }
  // Without the region: `de` for `de-DE`.
  const language = code.split(/[-_]/)[0]
  return { value: code, label: name, icon: <span className="min-w-5.5 text-xs uppercase">{language}</span> }
}

/** The dictation language dropdown: auto-detect, a divider, then the languages. */
export function LanguageSelect({ value, languages, onChange, disabled }: {
  value: string
  languages: { code: string; name: string }[]
  onChange: (code: string) => void
  disabled?: boolean
}) {
  const options = useMemo(() => languages.map(toOption), [languages])
  return (
    <Select
      value={value}
      options={options}
      onChange={(code) => { if (code !== value) onChange(code) }}
      aria-label="Language"
      placeholder="Language"
      icon={TRANSLATE}
      searchPlaceholder="Search languages"
      disabled={disabled}
      className="h-8"
    />
  )
}
