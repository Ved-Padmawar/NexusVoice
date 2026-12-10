export type SummaryBlock =
  | { kind: 'heading'; text: string }
  | { kind: 'list'; items: string[] }
  | { kind: 'paragraph'; text: string }

const HEADING = /^##\s+(.*)$/
// A `- [ ]` task shows as a plain bullet.
const BULLET = /^[-*]\s+(?:\[[ xX]\]\s+)?(.*)$/

/** The markdown a summary uses: `##` headings, bullets and paragraphs. */
export function parseSummary(markdown: string): SummaryBlock[] {
  const blocks: SummaryBlock[] = []
  let paragraph: string[] = []
  const endParagraph = () => {
    if (paragraph.length > 0) blocks.push({ kind: 'paragraph', text: paragraph.join(' ') })
    paragraph = []
  }

  for (const raw of markdown.split(/\r?\n/)) {
    const line = raw.trim()
    const heading = HEADING.exec(line)
    const bullet = BULLET.exec(line)
    if (!line || heading || bullet) endParagraph()
    if (heading) {
      blocks.push({ kind: 'heading', text: heading[1] })
    } else if (bullet) {
      const last = blocks.at(-1)
      if (last?.kind === 'list') last.items.push(bullet[1])
      else blocks.push({ kind: 'list', items: [bullet[1]] })
    } else if (line) {
      paragraph.push(line)
    }
  }
  endParagraph()
  return blocks
}
