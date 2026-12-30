import { useRef, useState, type ReactNode } from 'react'
import { ArrowsClockwiseIcon, CaretDownIcon, CheckIcon, DownloadSimpleIcon, KeyboardIcon, MinusIcon, WarningIcon } from '@phosphor-icons/react'
import { isLinux } from '../../shared/platform'
import { Button } from '../../shared/ui/Button'
import { CopyButton } from '../../shared/ui/CopyButton'
import { MenuItem, Popover } from '../../shared/ui/Popover'
import { cn } from '../../shared/utils'
import { SettingRow } from './SettingRow'
import { useInjectionStatus } from './queries'
import type { InjectionTool } from '../../shared/types'

/** Linux types transcripts through an external tool (Wayland forbids synthesized
 *  keystrokes), and which one works depends on the compositor, so the choice is
 *  shown: a missing tool means nothing is ever pasted. */
export function TextInjectionSection() {
  return isLinux ? <TypingTool /> : null
}

/** The look itself is too quick to see. */
const CHECKING_MS = 600

function TypingTool() {
  const [open, setOpen] = useState(false)
  const [checking, setChecking] = useState(false)
  const anchorRef = useRef<HTMLButtonElement>(null)
  const { data: status, refetch } = useInjectionStatus({ look: true })
  const missing = status?.selected === null
  const easiest = status?.tools.find(tool => tool.install.length > 0)

  const checkAgain = async () => {
    setChecking(true)
    await new Promise(resolve => setTimeout(resolve, CHECKING_MS))
    await refetch()
    setChecking(false)
  }

  const [icon, title, detail] = ((): [ReactNode, string, string] => {
    if (!status || checking) return [<ArrowsClockwiseIcon key="c" size={16} weight="bold" className="animate-spin" />, 'Typing', 'Checking…']
    if (missing) return [<WarningIcon key="m" size={16} weight="bold" className="text-danger" />, 'Can’t type into apps yet', 'It needs a small helper tool.']
    return [<KeyboardIcon key="k" size={16} weight="bold" />, 'Typing works', `Using ${status.selected}`]
  })()

  return (
    <SettingRow
      icon={icon}
      name="Typing"
      title={title}
      tip="Linux may block pasting into other windows, so a helper types the words. NexusVoice picks the best one installed."
      description={<p className={cn('truncate text-xs', missing && !checking ? 'text-danger' : 'text-muted')}>{detail}</p>}
    >
      <Button ref={anchorRef} variant={missing ? 'primary' : 'chip'} size="sm" disabled={!status} aria-expanded={open} onClick={() => setOpen(o => !o)}>
        {missing ? <><DownloadSimpleIcon size={12} weight="bold" />Install a tool</> : 'Details'}
      </Button>
      <Popover open={open} onOpenChange={setOpen} anchorRef={anchorRef} placement="bottom-end" aria-label="Typing tools" className="w-76">
        <ul className="divide-y divide-line-soft">
          {status?.tools.map(tool => <Tool key={tool.name} tool={tool} expanded={missing && tool === easiest} />)}
        </ul>
        <MenuItem onClick={() => void checkAgain()} disabled={checking} className="border-t border-line-soft">
          <ArrowsClockwiseIcon size={13} weight="bold" className={cn(checking && 'animate-spin')} />
          {checking ? 'Checking…' : 'Check again'}
        </MenuItem>
      </Popover>
    </SettingRow>
  )
}

/** A missing tool opens to show how to get it. */
function Tool({ tool, expanded }: { tool: InjectionTool; expanded: boolean }) {
  const [open, setOpen] = useState(expanded)
  if (tool.available) {
    return (
      <li className={cn('flex h-10 items-center gap-2.5 px-3.5 text-sm font-semibold', tool.preferred ? 'bg-accent-soft text-accent-ink' : 'text-fg-2')}>
        <CheckIcon size={13} weight="bold" className={tool.preferred ? undefined : 'text-success'} />
        <span className="flex-1 truncate">{tool.name}</span>
        <span className="text-xs font-normal">{tool.preferred ? 'In use' : 'Installed'}</span>
      </li>
    )
  }
  return (
    <li>
      <MenuItem aria-expanded={open} onClick={() => setOpen(o => !o)} className="h-10">
        <MinusIcon size={13} weight="bold" className="text-muted" />
        <span className="flex-1 truncate font-semibold">{tool.name}</span>
        <span className="text-xs text-muted">Get it</span>
        <CaretDownIcon size={11} weight="bold" className={cn('text-muted transition-transform', open && 'rotate-180')} />
      </MenuItem>
      {open && (
        <div className="bg-field py-1">
          {tool.install.map(command => (
            <div key={command} className="flex items-center gap-2 pr-1.5 pl-3.5">
              <code className="min-w-0 flex-1 truncate text-xs text-fg-2 select-all">{command}</code>
              <CopyButton text={command} label={`Copy ${command}`} />
            </div>
          ))}
          {tool.note && <p className="px-3.5 py-1.5 text-xs text-muted">{tool.note}</p>}
        </div>
      )}
    </li>
  )
}
