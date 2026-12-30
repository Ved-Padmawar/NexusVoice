import { useRef } from 'react'
import { switchTheme } from '../../app/switchTheme'
import { THEME_NAMES, useAppStore, type ThemeName } from '../../app/store/useAppStore'
import { PILL_THEMES } from '../../pill/pillThemes'
import { Tile } from '../../shared/ui/Tile'
import { capitalize, cn } from '../../shared/utils'
import { RowPreview } from './pillPreviews'
import { usePillSetting, usePillShown } from './queries'
import { Section } from './SettingRow'
import { usePreviewLevels } from './usePreviewLevels'

const MiniRow = ({ width, on = false }: { width: string; on?: boolean }) => (
  <span className={cn('flex h-6 items-center gap-2 rounded-sm px-2', on && 'bg-accent-soft')}>
    <span className={cn('size-2 rounded-xs', on ? 'bg-accent' : 'bg-line')} />
    <span className={cn('h-1 rounded-full', width, on ? 'bg-fg' : 'bg-muted opacity-60')} />
  </span>
)

/** The window in miniature: a voice and a title, the row in use, two others. */
const MiniWindow = ({ theme }: { theme: ThemeName }) => (
  <span data-theme={theme} className="block bg-bg p-2.5">
    <span className="mb-1 flex h-5 items-center gap-2 px-2">
      <span className="flex items-center gap-px *:w-0.5 *:rounded-full *:bg-accent">
        <span className="h-1" /><span className="h-2.5" /><span className="h-1.5" /><span className="h-1" />
      </span>
      <span className="h-1 w-1/3 rounded-full bg-fg" />
    </span>
    <MiniRow width="w-1/2" on />
    <MiniRow width="w-2/5" />
    <MiniRow width="w-1/3" />
  </span>
)

export function ThemesPage() {
  const theme = useAppStore(s => s.theme)
  const pill = usePillShown()
  const [, choosePillTheme] = usePillSetting('theme')
  const pillsRef = useRef<HTMLDivElement>(null)
  const levelsRef = usePreviewLevels(pillsRef)

  return (
    <>
      <Section title="Window theme">
        <div role="radiogroup" aria-label="Window theme" className="grid grid-cols-2 gap-x-3.5 gap-y-4 @3xl:grid-cols-4">
          {THEME_NAMES.map(name => (
            <Tile key={name} label={capitalize(name)} checked={theme === name} onPick={() => switchTheme(name)}>
              <MiniWindow theme={name} />
            </Tile>
          ))}
        </div>
      </Section>
      <Section title="Pill colours" note="It floats over your other apps, so it has its own">
        <div ref={pillsRef} role="radiogroup" aria-label="Pill colours" className="grid grid-cols-3 gap-x-3.5 gap-y-4 @3xl:grid-cols-6">
          {PILL_THEMES.map(t => (
            <Tile key={t.id} label={t.label} checked={pill.theme === t.id} onPick={() => { void choosePillTheme(t.id) }}>
              <span className="grid h-18 place-items-center" style={{ background: t.stage }}>
                {/* The island is as wide as its tile; the others have room to grow. */}
                <span style={{ zoom: pill.look === 'island' ? 0.8 : 1.1 }}><RowPreview pill={{ ...pill, theme: t.id }} levelsRef={levelsRef} /></span>
              </span>
            </Tile>
          ))}
        </div>
      </Section>
    </>
  )
}
