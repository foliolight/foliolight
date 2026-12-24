// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useMemo, useRef, useState } from 'react'
import { Dashboard } from './Dashboard'
import { DataTable, freshAsk, type TableAsk } from './DataTable'
import { ExportDialog, type Exported } from './ExportDialog'
import { FieldList, Values } from './FieldValues'
import { FailurePanel } from './parts'
import type { Settings } from './types'
import { useAnswer } from './useAnswer'
import { Terms, plainText } from './values'
import type { Filled, Filter, Json, Page, RecordAnswer, Section, ViewAnswer } from './view-types'

/** A record chosen in a table, for the panel beside it. */
export interface Chosen {
  view: string
  section: string
  row: number
}

/** The page of a view, and what its tables were asked for. */
export interface DocumentPlace {
  view: string | null
  page: string | undefined
  asks: Record<string, { asked: TableAsk; opened: number }>
  chosen: Chosen | null
}

function flat(sections: Section[]): Section[] {
  return sections.flatMap((s) => [s, ...flat(s.sections)])
}

function Content({ session, view, section }: { session: number; view: string; section: Section }) {
  const answer = useAnswer<{ items: { line: number; fields?: Filled[]; value?: Json }[]; more: boolean }>(
    'section',
    { session, view, section: section.id },
  )
  if (answer.problem) {
    return <FailurePanel title="Cannot show this part" code={answer.problem.code} detail={answer.problem.detail} />
  }
  if (!answer.value) return <p className="empty-note">Reading...</p>
  const { items, more } = answer.value
  if (items.length === 0) return <p className="quiet">{section.emptyText || 'Not stated in this file.'}</p>
  const value = (item: Json) => (
    <Values field={{ label: '', format: section.format ?? 'text', labels: [], badges: [], values: [item] }} />
  )
  let body
  if (section.layout === 'fields') body = items.map((item) => <FieldList key={item.line} fields={item.fields ?? []} />)
  else if (section.layout === 'cards') {
    body = (
      <ul className="record-cards">
        {items.map((item, i) => (
          // The order never changes, so the position is a stable key.
          // eslint-disable-next-line react/no-array-index-key
          <li key={i} className="card">
            <FieldList fields={item.fields ?? []} />
          </li>
        ))}
      </ul>
    )
  } else if (section.layout === 'list') {
    body = (
      <ul className="value-list">
        {items.map((item, i) => (
          // eslint-disable-next-line react/no-array-index-key
          <li key={i}>{value(item.value ?? null)}</li>
        ))}
      </ul>
    )
  } else {
    body = items.map((item, i) => (
      // eslint-disable-next-line react/no-array-index-key
      <div key={i}>{value(item.value ?? null)}</div>
    ))
  }
  return (
    <>
      {body}
      {more && <p className="quiet">There are more. Use Outline to see all of them.</p>}
    </>
  )
}

export function DocumentView(props: {
  session: number
  view: ViewAnswer
  textScale: number
  asTables: boolean
  onAsTables: (on: boolean) => void
  exports: Settings['export']
  chosen: Chosen | null
  onChoose: (chosen: Chosen) => void
  /** How it was left, when someone comes back to it. */
  left?: DocumentPlace | null
  onLeft?: (left: Partial<DocumentPlace>) => void
  onRestore?: (chosen: Chosen) => void
}) {
  const { session, view, left = null, onLeft, onRestore } = props
  const id = view.about.id
  const { pages } = view.layout
  const [at, setAt] = useState(left?.page ?? pages[0]?.id)
  const [asks, setAsks] = useState<DocumentPlace['asks']>(left?.asks ?? {})
  useEffect(() => onLeft?.({ view: id, page: at, asks }), [asks, at, id, onLeft])
  const back = useRef(left?.chosen ?? null)
  const [returned] = useState(left !== null)
  useEffect(() => {
    if (back.current) onRestore?.(back.current)
    back.current = null
  }, [onRestore])
  const [exported, setExported] = useState<Exported | null>(null)
  const area = useRef<HTMLDivElement>(null)
  const tabs = useRef<HTMLDivElement>(null)
  const page = pages.find((p) => p.id === at) ?? pages[0]
  const all = useMemo(() => pages.flatMap((p) => flat(p.sections)), [pages])
  const terms = useMemo(() => new Map(view.datasets.map((d) => [d.id, new Terms(d, all)])), [all, view.datasets])

  // Ctrl+Shift+E exports the table or chart that has the focus.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const keys = (event.ctrlKey || event.metaKey) && event.shiftKey && event.key.toLowerCase() === 'e'
      if (!keys || document.querySelector('dialog[open]')) return
      const near = document.activeElement?.closest('.data-table, .card') ?? area.current?.querySelector('.data-table')
      const button = near && area.current?.contains(near) ? near.querySelector<HTMLElement>('.export') : null
      // Hidden while Outline or Source shows.
      if (!button?.offsetParent) return
      event.preventDefault()
      button.click()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
  const onExport = props.exports.enabled ? setExported : undefined

  const goTo = (to: Page) => {
    setAt(to.id)
    tabs.current?.querySelector<HTMLElement>(`[data-page="${CSS.escape(to.id)}"]`)?.focus()
  }

  /** Where the records of a dataset are listed. */
  const tableOf = (dataset: string | null) => {
    const tables = pages.flatMap((p) =>
      flat(p.sections)
        .filter((s) => s.layout === 'table' && s.dataset === dataset)
        .map((table) => ({ page: p, table })),
    )
    // A table of every record is the better place to land.
    return tables.find((t) => !t.table.filter) ?? tables[0] ?? null
  }

  const open = (section: Section, filters: Filter[]) => {
    const to = tableOf(section.dataset)
    if (!to) return
    setAsks((a) => ({
      ...a,
      [to.table.id]: { asked: freshAsk(to.table, filters), opened: (a[to.table.id]?.opened ?? 0) + 1 },
    }))
    goTo(to.page)
  }

  const draw = (section: Section, alone: boolean, depth: number) => {
    const own = section.dataset ? terms.get(section.dataset) : undefined
    // The heading would only repeat the page name.
    const named = section.label && !(alone && section.label === page?.label)
    const Heading = depth === 0 ? 'h2' : 'h3'
    let body
    if (section.layout === 'dashboard' && own) {
      body = (
        <Dashboard
          session={session}
          view={id}
          section={section}
          terms={own}
          under={!!named || depth > 0}
          textScale={props.textScale}
          asTables={props.asTables}
          onAsTables={props.onAsTables}
          onExport={onExport}
          opens={tableOf(section.dataset) !== null}
          onOpen={(filters) => open(section, filters)}
          onRow={(row) => {
            const to = tableOf(section.dataset)
            if (to) props.onChoose({ view: id, section: to.table.id, row })
          }}
        />
      )
    } else if (section.layout === 'table' && own) {
      const ask = asks[section.id]
      const { chosen } = props
      body = (
        <DataTable
          key={ask?.opened ?? 0}
          session={session}
          view={id}
          section={section}
          terms={own}
          alone={alone}
          under={!!named || depth > 0}
          asTables={props.asTables}
          onExport={onExport}
          asked={ask?.asked ?? freshAsk(section)}
          onAsk={(asked) =>
            setAsks((a) => ({ ...a, [section.id]: { asked, opened: a[section.id]?.opened ?? 0 } }))
          }
          selected={chosen?.view === id && chosen.section === section.id ? chosen.row : null}
          onSelect={(row) => props.onChoose({ view: id, section: section.id, row })}
          returned={returned}
        />
      )
    } else if (section.layout !== 'group') {
      body = <Content session={session} view={id} section={section} />
    }
    const inside = section.sections.map((s) => draw(s, false, depth + 1))
    return section.collapsed ? (
      <details key={section.id} className="view-section">
        <summary>
          <Heading>{section.label}</Heading>
        </summary>
        {body}
        {inside}
      </details>
    ) : (
      <section key={section.id} className={alone && section.layout === 'table' ? 'view-section fill' : 'view-section'}>
        {named && <Heading>{section.label}</Heading>}
        {body}
        {inside}
      </section>
    )
  }

  const title = view.title === null ? null : plainText(view.title)
  return (
    <div className="document" ref={area}>
      {exported && (
        <ExportDialog
          session={session}
          view={id}
          what={exported}
          settings={props.exports}
          onClose={() => setExported(null)}
        />
      )}
      {(title || view.layout.summary.length > 0) && (
        <div className="summary">
          {title && <p className="document-title">{title}</p>}
          <FieldList fields={view.layout.summary} />
        </div>
      )}
      {pages.length > 1 && (
        <div ref={tabs} className="tabs pages" role="tablist" aria-label="Pages of this view">
          {pages.map((p, i) => (
            <button
              key={p.id}
              type="button"
              role="tab"
              data-page={p.id}
              id={`page-${i}`}
              aria-selected={p === page}
              aria-controls="page"
              tabIndex={p === page ? 0 : -1}
              onClick={() => setAt(p.id)}
              onKeyDown={(event) => {
                const to = {
                  ArrowRight: (i + 1) % pages.length,
                  ArrowLeft: (i - 1 + pages.length) % pages.length,
                  Home: 0,
                  End: pages.length - 1,
                }[event.key]
                const next = to === undefined ? undefined : pages[to]
                if (!next) return
                event.preventDefault()
                goTo(next)
              }}
            >
              {p.label}
            </button>
          ))}
        </div>
      )}
      {page && (
        <div
          className="page"
          id="page"
          key={page.id}
          {...(pages.length > 1
            ? { role: 'tabpanel', 'aria-labelledby': `page-${pages.indexOf(page)}` }
            : {})}
        >
          {page.sections.map((s) => draw(s, page.sections.length === 1, 0))}
        </div>
      )}
    </div>
  )
}

function recordTitle(record: RecordAnswer): string {
  return typeof record.title === 'string' ? record.title : `Record ${(record.row + 1).toLocaleString()}`
}

/** One record in full, beside the table. */
export function RecordPanel(props: {
  session: number
  chosen: Chosen
  /** Null while a view is being built, when only the document shows. */
  onShowSource: ((line: number) => void) | null
  onShowOutline: ((address: string) => void) | null
  /** Where the record is and what it is called, once that is known. */
  onPlace: (place: { address: string; title: string } | null) => void
}) {
  const { session, chosen, onShowSource, onShowOutline, onPlace } = props
  const answer = useAnswer<RecordAnswer>('record', { session, ...chosen })
  const record = answer.value
  const current = answer.old ? null : record
  useEffect(() => {
    onPlace(current && { address: current.address, title: recordTitle(current) })
  }, [current, onPlace])
  if (answer.problem) {
    return (
      <div className="details">
        <FailurePanel title="Cannot show this record" code={answer.problem.code} detail={answer.problem.detail} />
      </div>
    )
  }
  if (!record) return <p className="empty-note">Reading...</p>
  return (
    <div className="details" aria-busy={answer.old}>
      <h3>{recordTitle(record)}</h3>
      <div className="actions">
        {onShowOutline && (
          <button type="button" className="button small" onClick={() => onShowOutline(record.address)}>
            Show in outline
          </button>
        )}
        {onShowSource && (
          <button type="button" className="button small" onClick={() => onShowSource(record.line)}>
            Show in source
          </button>
        )}
      </div>
      <FieldList fields={record.fields} />
    </div>
  )
}
