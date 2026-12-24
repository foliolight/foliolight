// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useId, useRef, useState } from 'react'
import { asProblem, type Problem } from './api'
import { ColumnChart } from './Dashboard'
import type { Exported } from './ExportDialog'
import { CellValue, marked } from './FieldValues'
import { CaretDownIcon, CaretUpIcon, ChartBarIcon, DownloadSimpleIcon, FunnelIcon, XIcon } from './icons'
import { FailurePanel, IconButton } from './parts'
import { ask, useAnswer } from './useAnswer'
import type { Terms } from './values'
import type { Column, Filter, Group, Row, Rows, Section } from './view-types'

const PAGE = 100
/** Most rows the window asks for at once. */
const CHUNK = 500
/** Longer tables are read a page at a time. */
const SHOW_ALL = 5000

/** What a person has asked a table for. Kept while they look elsewhere. */
export interface TableAsk {
  /** Filters that came with a number from a dashboard, instead of the table's own. */
  given: Filter[] | null
  picked: Record<string, Filter>
  search: string
  sort: [string, boolean] | null
  /** The column shown as a chart above the table. */
  chart: string | null
  /** Which rows to show, for one question. */
  more?: { key: string; from: number; wanted: number }
}

export function freshAsk(section: Section, given: Filter[] | null = null): TableAsk {
  return { given, picked: {}, search: '', sort: section.sort ?? null, chart: null }
}

/** What a table asks for, apart from which of the rows. */
function tableQuestion(session: number, view: string, section: Section, dataset: string, asked: TableAsk) {
  const columns = Array.isArray(section.columns) ? section.columns : []
  const group = section.groupBy ?? null
  const filters = [
    ...(asked.given ?? (section.filter ? [section.filter] : [])),
    ...Object.values(asked.picked),
  ]
  const fields = [...columns.map((c) => c.field), ...(group ? [group] : [])]
  return { session, view, dataset, filters, search: asked.search, sort: asked.sort, group, fields }
}

/** The same table at the rows that hold a record. Null when the table leaves it out. */
export async function tableAt(
  session: number,
  view: string,
  section: Section,
  dataset: string,
  asked: TableAsk,
  row: number,
  stopped: () => boolean,
): Promise<TableAsk | null> {
  const question = tableQuestion(session, view, section, dataset, asked)
  const { at } = await ask<Rows>('rows', { ...question, row, count: 0 }, undefined, stopped)
  if (typeof at !== 'number') return null
  const key = JSON.stringify(question)
  const now = asked.more?.key === key ? asked.more : { from: 0, wanted: PAGE }
  if (at >= now.from && at < now.from + now.wanted) return asked
  return { ...asked, more: { key, from: Math.floor(at / PAGE) * PAGE, wanted: PAGE } }
}

interface Loaded {
  question: string
  /** The place of the first row that was read. */
  from: number
  total: number
  all: number
  rows: Row[]
}

function useRows(command: object, first: number, wanted: number) {
  const question = JSON.stringify(command)
  const [loaded, setLoaded] = useState<Loaded | null>(null)
  const [read, setRead] = useState<number | null>(null)
  const [problem, setProblem] = useState<Problem | null>(null)
  const now = useRef<Loaded | null>(null)
  useEffect(() => {
    let stop = false
    const load = async () => {
      setProblem(null)
      let have = now.current?.question === question && now.current.from === first ? now.current : null
      while (!have || have.rows.length < Math.min(wanted, have.total - first)) {
        const got: number = have?.rows.length ?? 0
        const count = Math.min(CHUNK, wanted - got)
        const args = { ...(JSON.parse(question) as object), from: first + got, count }
        const page: Rows = await ask<Rows>('rows', args, (n) => !stop && setRead(n), () => stop)
        if (stop) return
        have = { question, from: first, total: page.total, all: page.all, rows: [...(have?.rows ?? []), ...page.rows] }
        if (page.rows.length === 0) break
      }
      now.current = have
      setRead(null)
      setLoaded(have)
    }
    load().catch((error) => !stop && setProblem(asProblem(error)))
    return () => {
      stop = true
    }
  }, [first, question, wanted])
  return { loaded, read, problem, old: loaded?.question !== question || loaded.from !== first }
}

/** One filter: the values a field has, with how many records have each. */
function Picker(props: {
  session: number
  view: string
  terms: Terms
  field: string
  value: Filter | undefined
  /** What already narrows the table, so that the counts are of its records. */
  filters: Filter[]
  onPick: (filter: Filter | null) => void
}) {
  const { terms, field, value } = props
  const id = useId()
  const dataset = terms.dataset.id
  const answer = useAnswer<{ groups: Group[]; more: number }>('values', {
    session: props.session,
    view: props.view,
    dataset,
    field,
    filters: props.filters,
  })
  const groups = answer.value?.groups ?? []
  const chosen = value ? groups.findIndex((g) => JSON.stringify(g.filter) === JSON.stringify(value)) : -1
  return (
    <div className="picker">
      <label htmlFor={id}>{terms.name(field)}</label>
      <select
        id={id}
        value={chosen}
        onChange={(event) => props.onPick(groups[Number(event.target.value)]?.filter ?? null)}
      >
        <option value={-1}>Any</option>
        {groups.map((group, i) => (
          <option key={JSON.stringify(group.filter)} value={i}>
            {`${terms.group(field, group)} (${group.rows.toLocaleString()})`}
          </option>
        ))}
      </select>
      {!!answer.value?.more && (
        <span className="quiet">{answer.value.more.toLocaleString()} more values. Use Search for those.</span>
      )}
    </div>
  )
}

function Heading(props: { column: Column; sort: TableAsk['sort']; onSort: (sort: TableAsk['sort']) => void }) {
  const { column, sort } = props
  const down = sort?.[0] === column.field ? sort[1] : null
  const next: TableAsk['sort'] = down === null ? [column.field, false] : down ? null : [column.field, true]
  return (
    <th
      scope="col"
      className={`col-${column.width}`}
      aria-sort={down === null ? undefined : down ? 'descending' : 'ascending'}
    >
      <button type="button" onClick={() => props.onSort(next)}>
        {column.label}
        {down === true && <CaretDownIcon weight="bold" aria-hidden />}
        {down === false && <CaretUpIcon weight="bold" aria-hidden />}
      </button>
    </th>
  )
}

/** The column most likely to say something as a chart: not one that names each record. */
function chartable(columns: Column[], terms: Terms): string {
  const other = columns.find((c) => c.field !== terms.dataset.key && c.width !== 'wide')
  return (other ?? columns[0])?.field ?? ''
}

export function DataTable(props: {
  session: number
  view: string
  section: Section
  terms: Terms
  /** The table has the page to itself and scrolls inside it. */
  alone: boolean
  asTables: boolean
  /** Whether a heading of the section stands above the table. */
  under: boolean
  onExport: ((what: Exported) => void) | undefined
  asked: TableAsk
  onAsk: (asked: TableAsk) => void
  selected: number | null
  onSelect: (row: number) => void
  /** Someone came back to this file, so the keyboard goes to the row they left. */
  returned: boolean
  /** The row a search found, or null for the headings. */
  found?: { row: number | null; reveal: (element: HTMLElement | null) => void } | null
}) {
  const { session, view, section, terms, asked, onAsk } = props
  const columns = Array.isArray(section.columns) ? section.columns : []
  const dataset = terms.dataset.id
  const [open, setOpen] = useState(false)
  const chartId = useId()
  const [text, setText] = useState(asked.search)
  const group = section.groupBy ?? null
  const { search, sort } = asked
  const question = tableQuestion(session, view, section, dataset, asked)
  const { filters } = question
  const key = JSON.stringify(question)
  const { from, wanted } = asked.more?.key === key ? asked.more : { from: 0, wanted: PAGE }
  const show = (first: number, count: number) => onAsk({ ...asked, more: { key, from: first, wanted: count } })
  const { loaded, read, problem, old } = useRows(question, from, wanted)
  const groups = useAnswer<{ groups: Group[] }>(
    'values',
    group && !search ? { session, view, dataset, field: group, filters } : null,
  )
  const body = useRef<HTMLTableSectionElement>(null)

  const toFocus = useRef(props.returned)
  const { selected } = props
  useEffect(() => {
    if (!toFocus.current || !loaded || selected === null) return
    toFocus.current = false
    const row = body.current?.querySelector<HTMLElement>('tr[aria-current] .row-button')
    row?.scrollIntoView({ block: 'nearest' })
    // Not when they are doing something else already.
    if (document.activeElement === document.body) row?.focus()
  }, [loaded, selected])

  // Search as you type, a moment after the last key.
  useEffect(() => {
    if (text === asked.search) return
    const timer = setTimeout(() => onAsk({ ...asked, search: text }), 250)
    return () => clearTimeout(timer)
  }, [asked, onAsk, text])

  const reset = () => {
    setText('')
    onAsk({ ...freshAsk(section), sort: asked.sort, chart: asked.chart })
  }
  const move = (event: React.KeyboardEvent) => {
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key]
    if (!step) return
    const all = [...(body.current?.querySelectorAll<HTMLElement>('.row-button') ?? [])]
    const at = all.indexOf(document.activeElement as HTMLElement)
    if (at < 0) return
    event.preventDefault()
    all[at + step]?.focus()
  }

  const chips = [
    ...(asked.given ?? []).map((filter, i) => ({
      text: terms.filter(filter),
      // Without any, the table is back to its own usual records.
      remove: () => {
        const given = (asked.given ?? []).filter((_, j) => j !== i)
        onAsk({ ...asked, given: given.length > 0 ? given : null })
      },
    })),
    ...Object.entries(asked.picked).map(([field, filter]) => ({
      text: terms.filter(filter),
      remove: () => {
        const picked = { ...asked.picked }
        delete picked[field]
        onAsk({ ...asked, picked })
      },
    })),
  ]
  const total = loaded?.total ?? 0
  const first = loaded?.from ?? 0
  const shown = loaded?.rows.length ?? 0
  const narrowed = !!loaded && total < loaded.all
  const { onExport } = props
  // What narrows the table apart from a choice in this field, so that the
  // other values of the field stay on offer.
  const others = (field: string) => [
    ...(asked.given ?? (section.filter ? [section.filter] : [])),
    ...Object.entries(asked.picked).flatMap(([other, filter]) => (other === field ? [] : [filter])),
  ]
  const { chart } = asked
  const chartLabel = columns.find((c) => c.field === chart)?.label ?? ''
  const save = () => {
    const own = asked.given || !section.filter ? [] : [terms.filter(section.filter)]
    const added = [...chips.map((c) => c.text), ...(search.trim() ? [`contains "${search.trim()}"`] : [])]
    const by = (field: string, down: boolean) => {
      const label = columns.find((c) => c.field === field)?.label ?? terms.name(field)
      return `${label}, ${down ? 'last to first' : 'first to last'}`
    }
    onExport?.({
      // A tab's name describes its own records, not ones chosen elsewhere.
      name: (asked.given && section.filter ? '' : section.label) || terms.dataset.label,
      filters: [...own, ...added],
      short: added.join(', ').replaceAll(': ', ' ').replaceAll('"', ''),
      order: [...(group ? [by(group, false)] : []), ...(sort ? [by(...sort)] : [])].join('; then ') || 'As in the file',
      rows: total,
      section: section.id,
      question: { view, dataset, filters, search, sort, group },
    })
  }

  return (
    <div className={props.alone ? 'data-table alone' : 'data-table'}>
      <div className="table-bar">
        <input
          type="search"
          aria-label={`Search ${terms.dataset.label.toLowerCase()}`}
          placeholder="Search these records"
          value={text}
          onChange={(event) => setText(event.target.value)}
        />
        {!!section.filters?.length && (
          <button type="button" className="button small" aria-expanded={open} onClick={() => setOpen(!open)}>
            <FunnelIcon aria-hidden />
            Filters
          </button>
        )}
        {columns.length > 0 && (
          <button
            type="button"
            className="button small"
            aria-expanded={chart !== null}
            onClick={() => onAsk({ ...asked, chart: chart === null ? chartable(columns, terms) : null })}
          >
            <ChartBarIcon aria-hidden />
            Chart
          </button>
        )}
        <span className="table-count" role="status">
          {loaded &&
            (narrowed
              ? `${total.toLocaleString()} of ${loaded.all.toLocaleString()} records`
              : `${total.toLocaleString()} ${total === 1 ? 'record' : 'records'}`)}
        </span>
        {onExport && (
          <button type="button" className="button small export" disabled={old || total === 0} onClick={save}>
            <DownloadSimpleIcon aria-hidden />
            Export...
          </button>
        )}
      </div>
      {open && (
        <div className="pickers">
          {section.filters?.map((field) => (
            <Picker
              key={field}
              session={session}
              view={view}
              terms={terms}
              field={field}
              value={asked.picked[field]}
              filters={others(field)}
              onPick={(filter) => {
                const picked = { ...asked.picked }
                if (filter) picked[field] = filter
                else delete picked[field]
                onAsk({ ...asked, picked })
              }}
            />
          ))}
        </div>
      )}
      {chart !== null && (
        <div className="column-chart">
          <div className="picker">
            <label htmlFor={chartId}>Chart this column</label>
            <select id={chartId} value={chart} onChange={(event) => onAsk({ ...asked, chart: event.target.value })}>
              {columns.map((c) => (
                <option key={c.field} value={c.field}>
                  {c.label}
                </option>
              ))}
            </select>
          </div>
          <ColumnChart
            session={session}
            view={view}
            terms={terms}
            field={chart}
            label={chartLabel}
            filters={others(chart)}
            search={search}
            asTables={props.asTables}
            under={props.under}
            onPick={(filter) => onAsk({ ...asked, picked: { ...asked.picked, [chart]: filter } })}
            onExport={
              onExport &&
              ((numbers) =>
                onExport({
                  name: `${section.label || terms.dataset.label} by ${chartLabel}`,
                  filters: [
                    ...others(chart).map((f) => terms.filter(f)),
                    ...(search.trim() ? [`contains "${search.trim()}"`] : []),
                  ],
                  short: '',
                  rows: numbers.rows.length,
                  chart: numbers,
                }))
            }
          />
        </div>
      )}
      {(chips.length > 0 || (asked.given !== null && !!section.filter)) && (
        <div className="chips">
          {chips.length > 0 && (
            <ul>
              {chips.map((chip) => (
                <li key={chip.text} className="chip">
                  <span>{chip.text}</span>
                  <IconButton small label={`Remove filter ${chip.text}`} onClick={chip.remove}>
                    <XIcon aria-hidden />
                  </IconButton>
                </li>
              ))}
            </ul>
          )}
          {/* With nothing listed, the button brings the table's own filter back. */}
          <button type="button" className="button small" onClick={reset}>
            {chips.length === 0 ? 'Restore the table filter' : section.filter ? 'Clear filters' : 'Show all records'}
          </button>
        </div>
      )}
      {problem && <FailurePanel title="Cannot show these records" code={problem.code} detail={problem.detail} />}
      {!loaded && !problem && (
        <p className="empty-note" role="status">
          {read ? `Reading records. ${read.toLocaleString()} so far.` : 'Reading records...'}
        </p>
      )}
      {loaded && total === 0 && (
        <div className="empty-note">
          <p>
            {loaded.all === 0
              ? section.emptyText || 'This file has no records here.'
              : 'No records match. Change the search or filters to see more.'}
          </p>
        </div>
      )}
      {loaded && first > 0 && (
        <div className="table-foot">
          <button type="button" className="button small" onClick={() => show(Math.max(0, first - PAGE), shown + PAGE)}>
            Show earlier
          </button>
          <button type="button" className="button small" onClick={() => show(0, PAGE)}>
            Go to the first
          </button>
        </div>
      )}
      {loaded && total > 0 && (
        <div className="table-scroll" aria-busy={old}>
          {/* The arrow keys move between the buttons inside. */}
          {/* eslint-disable-next-line jsx-a11y/no-noninteractive-element-interactions */}
          <table onKeyDown={move}>
            <caption className="sr-only">{section.label || terms.dataset.label}</caption>
            <thead {...marked(props.found?.row === null && { field: null, reveal: props.found.reveal })}>
              <tr>
                {columns.map((column) => (
                  <Heading
                    key={column.field}
                    column={column}
                    sort={asked.sort}
                    onSort={(to) => onAsk({ ...asked, sort: to })}
                  />
                ))}
              </tr>
            </thead>
            <tbody ref={body}>
              {loaded.rows.map((row, at) => {
                const cell = group ? row.cells[columns.length] : undefined
                const own = JSON.stringify(cell)
                const before = loaded.rows[at - 1]?.cells[columns.length]
                // Unreadable values share one heading, as they share one count.
                const same = (other: typeof cell) =>
                  typeof cell === 'string' || cell === null
                    ? own === JSON.stringify(other)
                    : typeof other === 'object' && other !== null
                const starts = group !== null && (at === 0 || !same(before as typeof cell))
                const kind = cell === null ? 'not-stated' : typeof cell === 'string' ? 'value' : 'unreadable'
                const found = groups.value?.groups.find(
                  (g) => g.kind === kind && (kind !== 'value' || g.value === cell),
                )
                const name =
                  group &&
                  terms.group(group, {
                    kind,
                    value: typeof cell === 'string' ? cell : '',
                    rows: 0,
                    measure: null,
                    filter: {},
                    parts: [],
                  })
                return [
                  starts && (
                    <tr key={`group ${row.row}`} className="group-row">
                      <th scope="colgroup" colSpan={columns.length}>
                        {name}
                        {found && !search && (
                          <span className="quiet">
                            {` ${found.rows.toLocaleString()} ${found.rows === 1 ? 'record' : 'records'}`}
                          </span>
                        )}
                      </th>
                    </tr>
                  ),
                  // The button in the first cell does the same for the keyboard.
                  // eslint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-noninteractive-element-interactions
                  <tr
                    key={row.row}
                    ref={!old && props.found?.row === row.row ? props.found.reveal : undefined}
                    aria-current={props.selected === row.row ? 'true' : undefined}
                    onClick={() => props.onSelect(row.row)}
                  >
                    {columns.map((column, i) => {
                      const cell = row.cells[i] ?? null
                      const value = <CellValue cell={cell} shape={column} />
                      // A date or an identifier is not broken at its hyphens.
                      const whole = typeof cell === 'string' && /^\S{1,24}$/.test(cell) ? ' whole' : ''
                      return (
                        <td key={column.field} className={`col-${column.width}${whole}`}>
                          {i === 0 ? (
                            <button type="button" className="row-button">
                              {value}
                            </button>
                          ) : (
                            <div className="cell-text">{value}</div>
                          )}
                        </td>
                      )
                    })}
                  </tr>,
                ]
              })}
            </tbody>
          </table>
        </div>
      )}
      {loaded && shown > 0 && shown < total && (
        <div className="table-foot">
          <span>
            {`Showing ${(first + 1).toLocaleString()} to ${(first + shown).toLocaleString()} of ${total.toLocaleString()}`}
          </span>
          {first + shown < total && (
            <button type="button" className="button small" onClick={() => show(first, shown + PAGE)}>
              Load more
            </button>
          )}
          {total < SHOW_ALL && (
            <button type="button" className="button small" onClick={() => show(0, total)}>
              Show all {total.toLocaleString()}
            </button>
          )}
        </div>
      )}
    </div>
  )
}
