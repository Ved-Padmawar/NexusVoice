import { useState, useEffect, memo } from 'react'
import { MicrophoneIcon, ArrowsClockwiseIcon, CheckIcon } from '@phosphor-icons/react'
import { commands } from '../../shared/bindings'
import { useFlash } from '../../shared/hooks'
import { toastError } from '../../shared/toastError'
import { useSlice } from '../../shared/mirror'
import { useChoice } from '../../shared/useChoice'
import { IconButton } from '../../shared/ui/IconButton'
import { Select } from '../../shared/ui/Select'
import { SettingRow } from './SettingRow'
import { InputHint } from './InputHint'
import { useInputDevices } from './queries'
import type { InputDevice } from '../../shared/types'

/** Sentinel for the "Default" option — maps to no saved preference. */
const DEFAULT_VALUE = '__default__'

const NO_DEVICES: InputDevice[] = []

const listFailed = (e: unknown) => toastError(e, 'Could not list microphones')
const saveDevice = (value: string) => commands.setInputDevice(value === DEFAULT_VALUE ? null : value)
const saveFailed = (e: unknown) => toastError(e, 'Could not set microphone')

const MIC = <MicrophoneIcon size={14} weight="fill" />

/** Numbers identical mics so each can be told apart. */
function labelled(devices: InputDevice[]) {
  const shared = new Set(devices.filter((d, i) => devices.findIndex(o => o.name === d.name) !== i).map(d => d.name))
  const count = new Map<string, number>()
  return devices.map(d => {
    const n = (count.get(d.name) ?? 0) + 1
    count.set(d.name, n)
    return { ...d, label: shared.has(d.name) ? `${d.name} (${n})` : d.name }
  })
}

/** Two icons in one place, fading into each other. */
const SWAP = '[grid-area:1/1] transition-[opacity,scale] duration-200 ease-out-quint'

export const MicrophoneSection = memo(function MicrophoneSection() {
  const devicesQuery = useInputDevices()
  const devices = devicesQuery.data ?? NO_DEVICES
  // Read in the render, or their changes would not render again.
  const { isFetching, isError } = devicesQuery
  const [spinning, setSpinning] = useState(false)
  const [refreshed, flashRefreshed] = useFlash(false, 1500)
  const savedId = useSlice('settings', settings => settings.inputDevice)
  const { pending, choose } = useChoice('settings', 'inputDevice', saveDevice, saveFailed)

  // A saved mic that is unplugged, or is the OS default, shows as Default.
  const saved = devices.find(d => d.id === savedId && !d.isDefault)?.id ?? DEFAULT_VALUE
  // Until the devices are listed, the saved one has no name to show.
  const selected = devicesQuery.isPending ? null : pending ? pending.value : saved

  useEffect(() => {
    if (devicesQuery.error) listFailed(devicesQuery.error)
  }, [devicesQuery.error])

  // Refresh keeps the controls interactive; only the icon spins. Listing takes
  // milliseconds, so the icon finishes the turn it is on: always at least one
  // full turn, and it stops upright, then a tick says it is done.
  const refresh = () => {
    if (spinning) return
    setSpinning(true)
    void devicesQuery.refetch()
  }
  const ticked = refreshed && !spinning
  const turned = () => {
    if (isFetching) return
    setSpinning(false)
    if (!isError) flashRefreshed(true)
  }

  const listed = labelled(devices)
  const defaultLabel = listed.find(d => d.isDefault)?.label

  // The default device is represented by the "Default - <name>" sentinel, so
  // it gets no row of its own.
  const options = [
    { value: DEFAULT_VALUE, label: defaultLabel ? `Default - ${defaultLabel}` : 'Default', icon: MIC, dividerAfter: true },
    ...listed
      .filter(d => !d.isDefault && !d.name.startsWith('Default'))
      .map(d => ({ value: d.id, label: d.label, icon: MIC })),
  ]

  return (
    <SettingRow
      icon={<MicrophoneIcon size={16} weight="bold" />}
      title="Microphone"
      description={<InputHint input="microphone">The device that records your voice.</InputHint>}
    >
      <div className="flex max-w-72 min-w-0 flex-1 items-center gap-1">
        <div className="min-w-0 flex-1">
          <Select
            value={selected}
            options={options}
            onChange={(v) => { if (v !== selected) choose(v) }}
            aria-label="Microphone"
            placeholder=""
            disabled={devicesQuery.isPending}
          />
        </div>
        <IconButton
          size="lg"
          onClick={refresh}
          disabled={devicesQuery.isPending}
          aria-label="Refresh the device list"
        >
          <span className={`${SWAP} ${ticked ? 'scale-50 opacity-0' : ''}`}>
            <ArrowsClockwiseIcon size={14} weight="bold" className={spinning ? 'animate-spin' : undefined} onAnimationIteration={turned} />
          </span>
          <CheckIcon size={14} weight="bold" className={`${SWAP} text-success ${ticked ? '' : 'scale-50 opacity-0'}`} />
        </IconButton>
      </div>
    </SettingRow>
  )
})
