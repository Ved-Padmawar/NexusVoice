import { BuildingsIcon, CloudIcon, DesktopIcon, HardDrivesIcon, HouseIcon, LaptopIcon, type Icon } from '@phosphor-icons/react'
import type { ServerIcon } from '../../shared/bindings'

export const SERVER_ICONS: Record<ServerIcon, { label: string; Icon: Icon }> = {
  server: { label: 'Server', Icon: HardDrivesIcon },
  desktop: { label: 'Desktop', Icon: DesktopIcon },
  laptop: { label: 'Laptop', Icon: LaptopIcon },
  home: { label: 'Home', Icon: HouseIcon },
  office: { label: 'Office', Icon: BuildingsIcon },
  cloud: { label: 'Cloud', Icon: CloudIcon },
}
