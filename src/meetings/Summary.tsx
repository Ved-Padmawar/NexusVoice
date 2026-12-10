import { parseSummary } from './parseSummary'

/** A meeting's summary: its headings, bullets and paragraphs. */
export function Summary({ markdown }: { markdown: string }) {
  return (
    <article aria-label="Summary" className="max-w-160 px-10 pt-7 pb-24 max-[959px]:px-7 max-[959px]:pt-5.5">
      {parseSummary(markdown).map((block, i) => {
        if (block.kind === 'heading') {
          return <h3 key={i} className="mt-6.5 mb-2 text-sm font-semibold text-fg-2">{block.text}</h3>
        }
        if (block.kind === 'list') {
          return (
            <ul key={i} className="flex flex-col gap-1.5">
              {block.items.map((item, j) => (
                <li key={j} className="relative pl-4.5 text-[14px]/relaxed text-fg before:absolute before:top-2.5 before:left-0.75 before:size-1.25 before:rounded-full before:bg-muted before:content-['']">{item}</li>
              ))}
            </ul>
          )
        }
        return <p key={i} className="text-[14px]/[1.7] text-pretty text-fg">{block.text}</p>
      })}
      <p className="mt-8 border-t border-line-soft pt-3.5 text-xs text-muted">Written by your smart formatting model. Check it before you share it.</p>
    </article>
  )
}
