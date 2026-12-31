import {
  AppWindowIcon, ChatCircleDotsIcon, CodeIcon, DiscordLogoIcon, EnvelopeSimpleIcon, FolderIcon, GlobeIcon,
  GoogleChromeLogoIcon, MicrosoftExcelLogoIcon, MicrosoftPowerpointLogoIcon, MicrosoftTeamsLogoIcon,
  MicrosoftWordLogoIcon, NotepadIcon, NotionLogoIcon, SlackLogoIcon, TelegramLogoIcon, TerminalWindowIcon,
  WhatsappLogoIcon, type Icon,
} from '@phosphor-icons/react'

/** The first match wins, so a brand comes before what kind of app it is. */
const ICONS: [RegExp, Icon][] = [
  [/chrome/i, GoogleChromeLogoIcon],
  [/discord/i, DiscordLogoIcon],
  [/slack/i, SlackLogoIcon],
  [/whatsapp/i, WhatsappLogoIcon],
  [/telegram/i, TelegramLogoIcon],
  [/teams/i, MicrosoftTeamsLogoIcon],
  [/notion/i, NotionLogoIcon],
  [/excel/i, MicrosoftExcelLogoIcon],
  [/powerpoint/i, MicrosoftPowerpointLogoIcon],
  [/notepad|obsidian|onenote/i, NotepadIcon],
  [/\bword\b/i, MicrosoftWordLogoIcon],
  [/outlook|mail|thunderbird/i, EnvelopeSimpleIcon],
  [/terminal|powershell|command prompt|console/i, TerminalWindowIcon],
  [/code|cursor|studio|zed|intellij|pycharm|webstorm/i, CodeIcon],
  [/edge|firefox|brave|opera|browser|safari/i, GlobeIcon],
  [/chat|claude|signal|messenger/i, ChatCircleDotsIcon],
  [/explorer|finder/i, FolderIcon],
]

export function appIcon(name: string) {
  const AppIcon = ICONS.find(([pattern]) => pattern.test(name))?.[1] ?? AppWindowIcon
  return <AppIcon size={14} weight="fill" />
}
