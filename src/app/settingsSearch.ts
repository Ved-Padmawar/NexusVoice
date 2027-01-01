import { isLinux, isWindows } from '../shared/platform'
import { PAGES, type PageId, type SettingsPageId } from './pages'

type Entry = {
  /** As the page shows it, which is how the page finds the row to point out. */
  title: string
  page: SettingsPageId
  /** Other words people use for it. */
  also: string
}

export const SETTINGS_INDEX: Entry[] = [
  { title: 'Recording', page: 'recording', also: 'shortcut hotkey hold push to talk key' },
  { title: 'Dictation', page: 'recording', also: 'shortcut hotkey hands-free toggle key' },
  { title: 'Finish dictation', page: 'recording', also: 'shortcut hotkey commit save key' },
  { title: 'Microphone', page: 'recording', also: 'input device audio' },
  { title: 'Microphone when not recording', page: 'recording', also: 'keep ready open pause close clipped first word fast icon' },
  { title: 'Sound when recording starts', page: 'recording', also: 'chime beep' },
  { title: 'Saved audio', page: 'recording', also: 'history recordings wav delete keep' },
  { title: 'Runs on', page: 'models', also: 'server this pc share remote' },
  { title: 'Language', page: 'models', also: 'speak english' },
  { title: 'Unload when idle', page: 'models', also: 'memory free vram' },
  { title: 'All models', page: 'models', also: 'download whisper parakeet streaming' },
  { title: 'Clean up speech', page: 'recording', also: 'false starts um repeat' },
  { title: 'Smart formatting', page: 'recording', also: 'llm ai ollama openai punctuation lists' },
  { title: 'Learn from your corrections', page: 'recording', also: 'dictionary words names automatic spelling' },
  ...(isWindows ? [{ title: 'Paste with', page: 'recording', also: 'ctrl v shift insert copy clipboard' } as const] : []),
  ...(isLinux ? [{ title: 'Typing', page: 'recording', also: 'paste inject wayland tool wtype ydotool xdotool' } as const] : []),
  { title: 'Shape', page: 'pill', also: 'capsule orb island display' },
  { title: 'Waveform', page: 'pill', also: 'bars memo eq style voice' },
  { title: 'Live transcript', page: 'pill', also: 'words live text' },
  { title: 'Where the words show', page: 'pill', also: 'bubble card grow' },
  { title: 'Pill when not recording', page: 'pill', also: 'hide idle' },
  { title: 'Text size', page: 'pill', also: 'transcript small large' },
  { title: 'Window theme', page: 'themes', also: 'dark light colour appearance' },
  { title: 'Pill colours', page: 'themes', also: 'theme steel midnight aurora canvas dawn glass' },
  { title: 'Updates', page: 'about', also: 'version new check' },
  { title: 'Storage', page: 'about', also: 'on your disk space size' },
  { title: 'Logs', page: 'about', also: 'folder problem report' },
]

const wordsOf = (text: string) => text.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean)

/** Said around a setting's name, never what tells it apart. */
const FILLER = new Set(wordsOf('a the my to for of turn set change make with at in when setting settings'))

/** One letter missing, added, changed, or swapped with the next. */
function oneOff(a: string, b: string) {
  let i = 0
  while (i < a.length && a[i] === b[i]) i++
  const [restA, restB] = [a.slice(i), b.slice(i)]
  return restA.slice(1) === restB
    || restA === restB.slice(1)
    || restA.slice(1) === restB.slice(1)
    || (restA[0] === restB[1] && restA[1] === restB[0] && restA.slice(2) === restB.slice(2))
}

/** Every typed word starts one of `own`. `loose` lets a word of four letters or more be one typo off. */
const matches = (own: string[], typed: string[], loose = false) => typed.every(word => own.some(o => (
  o.startsWith(word)
  || (loose && word.length >= 4 && o[0] === word[0] && [-1, 0, 1].some(by => oneOff(word, o.slice(0, word.length + by))))
)))

export type Found = {
  title: string
  page: PageId
  /** What it is, or the page it is on. */
  where: string
  /** The row to point out on the page; a page found by its own name has none. */
  setting?: string
}

type Known = Found & { name: string[]; words: string[] }

const KNOWN: Known[] = [
  ...(Object.keys(PAGES) as PageId[]).map(page => {
    const title = PAGES[page].label
    return { title, page, where: 'Page', name: wordsOf(title), words: wordsOf(title) }
  }),
  ...SETTINGS_INDEX.map(({ title, page, also }) => {
    const where = PAGES[page].label
    return { title, page, where, setting: title, name: wordsOf(title), words: wordsOf(`${title} ${also} ${where}`) }
  }),
]

/** The pages and settings that match, those matched by name first. A typo counts only when nothing else does. */
export function findSettings(query: string): Found[] {
  const said = wordsOf(query)
  const telling = said.filter(word => !FILLER.has(word))
  const typed = telling.length > 0 ? telling : said
  if (typed.length === 0) return []
  const rank = ({ name }: Known) => (!matches(name, typed) ? 2 : name[0].startsWith(typed[0]) ? 0 : 1)
  const exact = KNOWN.filter(known => matches(known.words, typed))
  const found = exact.length > 0 ? exact : KNOWN.filter(known => matches(known.words, typed, true))
  return found.sort((a, b) => rank(a) - rank(b))
}
