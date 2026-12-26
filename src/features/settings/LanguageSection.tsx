import { memo } from 'react'
import { toast } from 'sonner'
import { commands } from '../../shared/bindings'
import { extractErrorMessage } from '../../shared/errors'
import { useSlice } from '../../shared/mirror'
import { useChoice } from '../../shared/useChoice'
import { AUTO, LanguageSelect } from '../models/LanguageSelect'
import { useKeptByRecording } from './queries'

const ENGLISH = 'en'
const ENGLISH_ONLY = [{ code: ENGLISH, name: 'English' }]

const saveLanguage = (code: string) => commands.setLanguage(code)
const saveFailed = (e: unknown) => toast.error(extractErrorMessage(e, 'Could not set language'))

/** What you dictate in, as a compact picker for the Voice toolbar. */
export const LanguageSection = memo(function LanguageSection() {
  const language = useSlice('settings', settings => settings.language)
  const { pending, choose } = useChoice('settings', 'language', saveLanguage, saveFailed)
  const kept = useKeptByRecording('language')

  const { supported } = language
  // An English-only model shows English as its value, not as a faint placeholder.
  const languages = supported ? language.options : ENGLISH_ONLY
  const selected = supported ? (pending ? pending.value : language.options.find(o => o.isSelected)?.code ?? AUTO) : ENGLISH

  let tip = 'Language: what you dictate in'
  if (!supported) tip = 'This model only understands English'
  else if (kept) tip = 'Saved. This recording keeps the previous one.'

  return (
    <span data-tip={tip} data-tip-pos="bottom" data-tip-align="end" className="block w-40 shrink-0">
      <LanguageSelect value={selected} languages={languages} onChange={choose} disabled={!supported} />
    </span>
  )
})
