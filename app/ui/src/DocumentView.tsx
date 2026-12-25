// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Dashboard } from './Dashboard'
import { DataTable, freshAsk, type TableAsk } from './DataTable'
import { ExportDialog, type Exported } from './ExportDialog'
import { FieldList, Values, marked, type Mark } from './FieldValues'
import { ArrowsOutIcon } from './icons'
import { FailurePanel, Notice } from './parts'
import type { Settings } from './types'
import { useAnswer } from './useAnswer'
import { type Found, type Seek, useSeek } from './useSeek'
import { Terms, plainText } from './values'
import type { Filled, Filter, Json, Page, Place, RecordAnswer, Section, ViewAnswer } from './view-types'

/** A record chosen in a table, for the panel beside it. */
export interface Chosen {
  view: string
  section: string
  row: number
  /** Which of its details a search found. */
  field?: number | null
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

/** Each result is brought into sight once: what is drawn again later stays where it is. */
const revealed = new WeakSet<Found>()

/** Bring something into sight, also from inside a closed part. */
function bringIntoSight(element: HTMLElement) {
  for (let at = element.closest('details'); at; at = at.parentElement?.closest('details') ?? null) at.open = true
  // To the middle of its own table, and the rest no further than needed: in a
  // small window the search box would go out of sight.
  const table = element.closest('.table-scroll')
  if (table) {
    const [inner, outer] = [element.getBoundingClientRect(), table.getBoundingClientRect()]
    table.scrollTop += inner.top - outer.top - (outer.height - inner.height) / 2
  }
  element.scrollIntoView({ block: element.offsetHeight > window.innerHeight / 2 ? 'start' : 'nearest' })
  showNotice(element.closest('.document'))
}

/** What is said about a match matters more than where it is. */
const showNotice = (area: Element | null | undefined) =>
  area?.querySelector('.seek-notice .notice')?.scrollIntoView({ block: 'nearest' })

/** Said when the match is not simply on screen now. */
const NOTICES: Record<Exclude<Found['outcome'], 'shown'>, [string, string]> = {
  hidden: [
    'The match is in a record this table leaves out',
    'The filters or the search of the table do not include it.',
  ],
  absent: ['This view does not show this match', 'It is in a part of the file that the view leaves out.'],
  failed: ['Could not find this match in the view', 'Outline shows everything in the file.'],
}

function Content(props: {
  session: number
  view: string
  section: Section
  /** What a search found here. */
  found: (Mark & { item: number }) | null
}) {
  const { session, view, section, found } = props
  const mark = (i: number) => (found?.item === i ? found : null)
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
  if (section.layout === 'fields') body = items.map((item, i) => <FieldList key={item.line} fields={item.fields ?? []} mark={mark(i)} />)
  else if (section.layout === 'cards') {
    body = (
      <ul className="record-cards">
        {items.map((item, i) => (
          // The order never changes, so the position is a stable key.
          // eslint-disable-next-line react/no-array-index-key
          <li key={i} className="card">
            <FieldList fields={item.fields ?? []} mark={mark(i)} />
          </li>
        ))}
      </ul>
    )
  } else if (section.layout === 'list') {
    body = (
      <ul className="value-list">
        {items.map((item, i) => (
          // eslint-disable-next-line react/no-array-index-key
          <li key={i} {...marked(mark(i))}>
            {value(item.value ?? null)}
          </li>
        ))}
      </ul>
    )
  } else {
    body = items.map((item, i) => (
      // eslint-disable-next-line react/no-array-index-key
      <div key={i} {...marked(mark(i))}>
        {value(item.value ?? null)}
      </div>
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
  /** Mark a record without opening its details. */
  onRestore?: (chosen: Chosen) => void
  /** A search result to show. */
  seek?: Seek | null
  onShowOutline?: () => void
  /** The details of a record show beside the view, and not over it. */
  detailsFit?: boolean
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

  const go = (place: Place, asked: TableAsk | null) => {
    if (place.page) setAt(place.page)
    const { section, row } = place
    if (!section || row === undefined || !asked) return
    setAsks((a) => {
      const before = a[section]
      // The same table goes on, unless its search box has to empty.
      const again = (before?.asked.search ?? '') !== asked.search
      return { ...a, [section]: { asked, opened: (before?.opened ?? 0) + (again ? 1 : 0) } }
    })
    const record = { view: id, section, row, field: place.field ?? null }
    if (place.shown && !place.column && props.detailsFit) props.onChoose(record)
    else onRestore?.(record)
  }
  const seeking = useSeek(props.seek ?? null, {
    session,
    view,
    sections: all,
    page: page?.id,
    asked: (section) => asks[section.id]?.asked ?? freshAsk(section),
    go,
  })
  const { found, clear } = seeking
  const place = found && found.outcome !== 'hidden' ? found.place : null
  const reveal = useCallback(
    (element: HTMLElement | null) => {
      if (!element || !found || revealed.has(found)) return
      revealed.add(found)
      bringIntoSight(element)
      if (found.focus) element.querySelector<HTMLElement>('.row-button')?.focus({ preventScroll: true })
    },
    [found],
  )
  useEffect(() => {
    if (found) showNotice(area.current)
  }, [found])
  // A field stays marked in the details only while it is the match.
  const { chosen } = props
  useEffect(() => {
    if (chosen?.field == null) return
    const at = found?.outcome === 'shown' && found.place?.kind === 'row' ? found.place : null
    if (at?.section !== chosen.section || at.row !== chosen.row || at.field !== chosen.field) {
      onRestore?.({ ...chosen, field: null })
    }
  }, [chosen, found, onRestore])
  // The button goes away with the notice, so the keyboard returns to the search.
  const dismiss = () => {
    clear()
    document.querySelector<HTMLInputElement>('.find input')?.focus()
  }
  const mark = (kind: Place['kind'], section?: string) =>
    place?.kind === kind && place.section === section ? { field: place.field ?? null, reveal } : null
  const inDetails = found?.outcome === 'shown' && place?.kind === 'row' && !place.column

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
    clear()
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
    // A dashboard draws its own heading. A closed section has it in the summary.
    const headed = section.layout === 'dashboard' && !!own && !!named && !section.collapsed
    let body
    if (section.layout === 'dashboard' && own) {
      body = (
        <Dashboard
          session={session}
          view={id}
          section={section}
          terms={own}
          heading={headed && <Heading>{section.label}</Heading>}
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
          found={
            place?.section === section.id && (place.kind === 'row' || place.kind === 'heading')
              ? { row: place.row ?? null, reveal }
              : null
          }
        />
      )
    } else if (section.layout !== 'group') {
      const own = mark('item', section.id)
      body = (
        <Content session={session} view={id} section={section} found={own && { ...own, item: place?.item ?? 0 }} />
      )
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
        {named && !headed && <Heading>{section.label}</Heading>}
        {body}
        {inside}
      </section>
    )
  }

  const title = view.title === null ? null : plainText(view.title)
  const where =
    place &&
    (place.kind === 'title'
      ? 'the title'
      : place.kind === 'summary'
        ? 'the summary'
        : all.find((s) => s.id === place.section)?.label || page?.label || view.about.name)
  const [heading, words] = found && found.outcome !== 'shown' ? NOTICES[found.outcome] : ['', '']
  // In a narrow window a notice says where the match is, so the status does not.
  const unopened = inDetails && !props.detailsFit
  return (
    <div className="document" ref={area}>
      <p className="sr-only" role="status">
        {found?.outcome === 'shown' &&
          !unopened &&
          `Match shown in ${where}${inDetails ? ', in the details of a record' : ''}`}
      </p>
      <div className="seek-notice" aria-live="polite">
        {heading && (
          <Notice
            tone="info"
            title={heading}
            onDismiss={dismiss}
            actions={
              <>
                {found?.outcome === 'hidden' && (
                  <button type="button" className="button" onClick={() => void seeking.showRecord()}>
                    Show this record
                  </button>
                )}
                {props.onShowOutline && (
                  <button type="button" className="button" onClick={props.onShowOutline}>
                    Show in outline
                  </button>
                )}
              </>
            }
          >
            <p>{found?.outcome === 'absent' && place ? 'It belongs to what is marked below, but the view leaves it out.' : words}</p>
          </Notice>
        )}
        {inDetails && place?.section && place.row !== undefined && !props.detailsFit && (
          <Notice
            tone="info"
            title="The match is in the details of the marked record"
            onDismiss={dismiss}
            actions={
              <button
                type="button"
                className="button"
                onClick={() =>
                  props.onChoose({
                    view: id,
                    section: place.section ?? '',
                    row: place.row ?? 0,
                    field: place.field ?? null,
                  })
                }
              >
                Show details
              </button>
            }
          />
        )}
      </div>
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
          {title && (
            <p className="document-title" {...marked(mark('title'))}>
              {title}
            </p>
          )}
          <FieldList fields={view.layout.summary} mark={mark('summary')} />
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
              onClick={() => {
                clear()
                setAt(p.id)
              }}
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

const showField = (element: HTMLElement | null) => element?.scrollIntoView({ block: 'nearest' })

/** One record in full, beside the table. */
export function RecordPanel(props: {
  session: number
  chosen: Chosen
  /** Null while a view is being built, when only the document shows. */
  onShowSource: ((line: number) => void) | null
  onShowOutline: ((address: string) => void) | null
  /** Where the record is and what it is called. Undefined while it is read, null when it cannot be. */
  onPlace?: (place: { address: string; title: string } | null | undefined) => void
  /** Open the record in a large window. */
  onEnlarge?: (() => void) | null
  /** It is in the large window: fields side by side, and the name is in its title. */
  large?: boolean
}) {
  const { session, chosen, onShowSource, onShowOutline, onPlace, onEnlarge, large = false } = props
  const { view, section, row, field = null } = chosen
  const answer = useAnswer<RecordAnswer>('record', { session, view, section, row })
  const record = answer.value
  const current = answer.old ? null : record
  const failed = !!answer.problem
  useEffect(() => {
    if (current) onPlace?.({ address: current.address, title: recordTitle(current) })
    else onPlace?.(failed ? null : undefined)
  }, [current, failed, onPlace])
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
      {!large && <h3>{recordTitle(record)}</h3>}
      <div className="actions">
        {onEnlarge && (
          <button type="button" className="button small" onClick={onEnlarge}>
            <ArrowsOutIcon aria-hidden />
            Open larger
          </button>
        )}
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
      <FieldList spread={large} fields={record.fields} mark={field === null || answer.old ? null : { field, reveal: showField }} />
    </div>
  )
}
