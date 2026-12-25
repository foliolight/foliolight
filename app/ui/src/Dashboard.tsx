// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { Fragment, useEffect, useId, useRef, useState, type ReactNode } from 'react'
import type { Exported } from './ExportDialog'
import { CellValue } from './FieldValues'
import { ChartBarIcon, DownloadSimpleIcon, TableIcon, WarningIcon, XCircleIcon } from './icons'
import { FailurePanel, IconButton } from './parts'
import { useAnswer } from './useAnswer'
import { cellText, filtersOf, periodText, share, type Terms } from './values'
import type { Filter, Group, Section, Widget, WidgetAnswer } from './view-types'
import { pixels } from './window'

/** Slices of a donut before the rest are put together. */
const SLICES = 6

const ORDER: Group['kind'][] = ['value', 'other', 'unreadable', 'not-stated']

/** Stripes and dots that repeat the pattern of the legend inside a slice. */
const PATTERNS: Record<string, { turn?: number; dots?: boolean; cross?: boolean }> = {
  2: { turn: 45 },
  3: {},
  4: { turn: -45 },
  5: { turn: 90 },
  6: { dots: true },
  other: { turn: 45, cross: true },
  unreadable: { dots: true },
}

interface Drawn {
  key: string
  name: string
  rows: number
  /** What the bar stands for: records, or a sum or average of a field. */
  size: number
  filter: Filter
  parts: Drawn[]
  kind: Group['kind']
  /** How many values are put together here. */
  stands: number
}

function drawn(terms: Terms, widget: Widget, groups: Group[], counts: boolean, field: string): Drawn[] {
  return groups.map((group) => ({
    key: JSON.stringify(group.filter),
    name:
      widget.type === 'timeline' && group.kind === 'value'
        ? periodText(group.value)
        : terms.group(field, group),
    rows: group.rows,
    size: counts ? group.rows : (group.measure ?? 0),
    filter: group.filter,
    parts: widget.then ? drawn(terms, widget, group.parts, counts, widget.then) : [],
    kind: group.kind,
    stands: group.kind === 'other' ? Number(group.value) : 1,
  }))
}

/** Groups left out of a chart, as one group. */
function rest(shown: Drawn[], groups: number, rows: number): Drawn {
  const filter: Filter = { not: { any: shown.map((g) => g.filter) } }
  return {
    key: 'rest',
    name: `${groups.toLocaleString()} other values`,
    rows,
    size: rows,
    filter,
    parts: [],
    kind: 'other',
    stands: groups,
  }
}

const amount = (n: number) => n.toLocaleString(undefined, { maximumFractionDigits: 2 })
const records = (n: number) => `${n.toLocaleString()} ${n === 1 ? 'record' : 'records'}`

/** Every second part of a chart, in the same order in each group. */
function kinds(groups: Drawn[]): Drawn[] {
  const found = new Map<string, Drawn>()
  for (const group of groups) for (const part of group.parts) if (!found.has(part.key)) found.set(part.key, part)
  // Named values come first, then the rest put together, then what is missing.
  return [...found.values()].toSorted((a, b) => ORDER.indexOf(a.kind) - ORDER.indexOf(b.kind))
}

/** How a part is drawn: a numbered color and pattern, or one for what it stands for. */
const mark = (part: Drawn, i: number) =>
  part.kind === 'value' ? String((i % 8) + 1) : part.kind === 'not-stated' ? 'none' : part.kind
const fill = (part: Drawn, i: number) => `fill-${mark(part, i)}`

type Open = (...filters: Filter[]) => void

function Bars({ groups, total, counts, open }: { groups: Drawn[]; total: number; counts: boolean; open: Open }) {
  const most = Math.max(...groups.map((g) => g.size), 0)
  return (
    <ul className="bars">
      {groups.map((group) => (
        <li key={group.key}>
          <button type="button" className="bar" onClick={() => open(group.filter)}>
            <span className="bar-name">{group.name}</span>
            <span className="bar-track">
              <span
                className={`bar-fill ${fill(group, 0)}`}
                style={{ width: `${most > 0 ? Math.max(0, group.size / most) * 100 : 0}%` }}
              />
            </span>
            <span className="bar-value">
              {amount(group.size)}
              <span className="quiet"> {counts ? share(group.rows, total) : records(group.rows)}</span>
            </span>
          </button>
        </li>
      ))}
    </ul>
  )
}

function Stacks({ groups, open }: { groups: Drawn[]; open: Open }) {
  // The longest bar fills the track, whatever the sizes of the parts add up to.
  const most = Math.max(...groups.map((g) => g.parts.reduce((sum, p) => sum + Math.max(0, p.size), 0)), 0)
  const all = kinds(groups)
  return (
    <>
      <ul className="legend">
        {all.map((part, i) => (
          <li key={part.key}>
            <span className={`swatch ${fill(part, i)}`} />
            {part.name}
          </li>
        ))}
      </ul>
      <ul className="bars">
        {groups.map((group) => (
          <li key={group.key} className="bar">
            <span className="bar-name">{group.name}</span>
            <span className="bar-track">
              {all.map((kind, i) => {
                const part = group.parts.find((p) => p.key === kind.key)
                if (!part || part.size <= 0 || most <= 0) return null
                const says = `${group.name}, ${part.name}: ${records(part.rows)}`
                return (
                  <button
                    key={part.key}
                    type="button"
                    className={`bar-fill ${fill(part, i)}`}
                    style={{ width: `${(part.size / most) * 100}%` }}
                    aria-label={says}
                    title={says}
                    onClick={() => open(group.filter, part.filter)}
                  />
                )
              })}
            </span>
            <button
              type="button"
              className="bar-value number-button"
              aria-label={`${group.name}: ${records(group.rows)}`}
              onClick={() => open(group.filter)}
            >
              {amount(group.size)}
            </button>
          </li>
        ))}
      </ul>
    </>
  )
}

function Columns({ groups, open }: { groups: Drawn[]; open: Open }) {
  const most = Math.max(...groups.map((g) => g.size), 0)
  return (
    <ul className="columns">
      {groups.map((group) => (
        <li key={group.key}>
          <button type="button" onClick={() => open(group.filter)}>
            <span className="column-track">
              <span className="column-value">{amount(group.size)}</span>
              <span
                className={`column-fill ${fill(group, 0)}`}
                style={{ height: `${most > 0 ? Math.max(0, group.size / most) * 80 : 0}%` }}
              />
            </span>
            <span className="column-name">{group.name}</span>
          </button>
        </li>
      ))}
    </ul>
  )
}

function Donut({ groups, open }: { groups: Drawn[]; open: Open }) {
  const id = useId()
  const whole = groups.reduce((sum, g) => sum + g.size, 0)
  let shown = groups
  if (groups.length > SLICES) {
    // What is missing keeps a slice of its own, so it is never counted as a value.
    const missing = groups.filter((g) => g.kind === 'not-stated' || g.kind === 'unreadable')
    const named = groups.filter((g) => !missing.includes(g))
    const kept = named.slice(0, SLICES - 1 - missing.length)
    const others = named.slice(kept.length)
    const values = others.reduce((sum, g) => sum + g.stands, 0)
    const other = rest([...kept, ...missing], values, others.reduce((sum, g) => sum + g.rows, 0))
    shown = [...kept, { ...other, size: others.reduce((sum, g) => sum + g.size, 0) }, ...missing]
  }
  // Each slice is part of a circle whose length is 100.
  const part = (group: Drawn) => (whole > 0 ? (group.size / whole) * 100 : 0)
  const from = (i: number) => shown.slice(0, i).reduce((sum, g) => sum + part(g), 0)
  return (
    <div className="donut">
      <svg viewBox="0 0 42 42" aria-hidden="true">
        <defs>
          {Object.entries(PATTERNS).map(([as, p]) => (
            <pattern
              key={as}
              id={`${id}-${as}`}
              width="1.7"
              height="1.7"
              patternUnits="userSpaceOnUse"
              patternTransform={p.turn ? `rotate(${p.turn})` : undefined}
            >
              <rect width="1.7" height="1.7" className={`paint-${as}`} />
              {p.dots ? (
                <circle className="paint-mark" cx="0.85" cy="0.85" r="0.4" />
              ) : (
                <rect className="paint-mark" width="1.7" height="0.45" />
              )}
              {p.cross && <rect className="paint-mark" width="0.45" height="1.7" />}
            </pattern>
          ))}
        </defs>
        <mask id={id}>
          <rect width="42" height="42" fill="#fff" />
          {shown.length > 1 &&
            shown.map((group, i) => (
              <line
                key={group.key}
                x1="21"
                y1="21"
                x2="21"
                y2="0"
                stroke="#000"
                strokeWidth="0.6"
                transform={`rotate(${from(i) * 3.6} 21 21)`}
              />
            ))}
        </mask>
        <g mask={`url(#${id})`}>
          {shown.map((group, i) => {
            const as = mark(group, i)
            // What is missing is drawn as an outline, like its swatch in the legend.
            const hollow = as === 'none' || as === 'unreadable'
            const arc = {
              cx: 21,
              cy: 21,
              r: 15.9155,
              strokeDasharray: `${part(group)} ${100 - part(group)}`,
              strokeDashoffset: 25 - from(i),
            }
            return (
              <Fragment key={group.key}>
                {hollow && <circle className="slice-edge" {...arc} />}
                <circle
                  className={`slice-${as}`}
                  stroke={PATTERNS[as] ? `url(#${id}-${as})` : undefined}
                  {...arc}
                />
              </Fragment>
            )
          })}
        </g>
        <text x="21" y="23">
          {amount(whole)}
        </text>
      </svg>
      <ul className="donut-legend">
        {shown.map((group, i) => (
          <li key={group.key}>
            <button type="button" className="bar" onClick={() => open(group.filter)}>
              <span className={`swatch ${fill(group, i)}`} />
              <span className="bar-name">{group.name}</span>
              <span className="bar-value">
                {amount(group.size)} <span className="quiet">{share(group.size, whole)}</span>
              </span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  )
}

/** Two fields against each other. Also the table behind a stacked chart. */
function Matrix(props: { widget: Widget; terms: Terms; groups: Drawn[]; shaded: boolean; open: Open }) {
  const { widget, terms, groups, open } = props
  const all = kinds(groups)
  const most = Math.max(...groups.flatMap((g) => g.parts.map((p) => p.size)), 0)
  const down = widget.group ? terms.name(widget.group) : ''
  const across = widget.then ? terms.name(widget.then) : ''
  return (
    <div className="chart-scroll">
      <table className="matrix">
        <caption className="sr-only">{widget.label}</caption>
        <thead>
          <tr>
            <th scope="col">
              {down} <span className="quiet">by {across.toLowerCase()}</span>
            </th>
            {all.map((part) => (
              <th key={part.key} scope="col">
                {part.name}
              </th>
            ))}
            <th scope="col">Total</th>
          </tr>
        </thead>
        <tbody>
          {groups.map((group) => (
            <tr key={group.key}>
              <th scope="row">{group.name}</th>
              {all.map((kind) => {
                const part = group.parts.find((p) => p.key === kind.key)
                const size = part?.size ?? 0
                const shade = props.shaded && most > 0 ? Math.ceil((size / most) * 4) : 0
                return (
                  <td key={kind.key} className={`shade-${shade}`}>
                    {part && part.rows > 0 ? (
                      <button
                        type="button"
                        className="number-button"
                        aria-label={`${group.name}, ${kind.name}: ${records(part.rows)}`}
                        onClick={() => open(group.filter, part.filter)}
                      >
                        {amount(size)}
                      </button>
                    ) : (
                      0
                    )}
                  </td>
                )
              })}
              <td>
                <button
                  type="button"
                  className="number-button"
                  aria-label={`${group.name}: ${records(group.rows)}`}
                  onClick={() => open(group.filter)}
                >
                  {amount(group.size)}
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}

function Numbers(props: { widget: Widget; terms: Terms; groups: Drawn[]; total: number; counts: boolean; open: Open }) {
  const { widget, terms, groups, total, counts, open } = props
  return (
    <div className="chart-scroll">
      <table className="matrix">
        <caption className="sr-only">{widget.label}</caption>
        <thead>
          <tr>
            <th scope="col">{widget.group ? terms.name(widget.group) : ''}</th>
            {!counts && <th scope="col">Value</th>}
            <th scope="col">Records</th>
            <th scope="col">Share</th>
          </tr>
        </thead>
        <tbody>
          {groups.map((group) => (
            <tr key={group.key}>
              <th scope="row">{group.name}</th>
              {!counts && <td>{amount(group.size)}</td>}
              <td>
                <button
                  type="button"
                  className="number-button"
                  aria-label={`${group.name}: ${records(group.rows)}`}
                  onClick={() => open(group.filter)}
                >
                  {group.rows.toLocaleString()}
                </button>
              </td>
              <td>{share(group.rows, total)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}

/** The numbers of a card as rows, the way its table shows them. */
function chartRows(
  widget: Widget,
  answer: WidgetAnswer,
  terms: Terms,
  groups: Drawn[],
): NonNullable<Exported['chart']> {
  if (widget.type === 'table') {
    const cells = (answer.table ?? []).map((row) =>
      widget.columns.map((c, i) => cellText(row.cells[i] ?? null, c)),
    )
    return { headings: widget.columns.map((c) => c.label), rows: cells }
  }
  const first = widget.group ? terms.name(widget.group) : ''
  if (widget.then) {
    const all = kinds(groups)
    return {
      headings: [first, ...all.map((k) => k.name), 'Total'],
      rows: groups.map((g) => [
        g.name,
        ...all.map((k) => g.parts.find((p) => p.key === k.key)?.size ?? 0),
        g.size,
      ]),
    }
  }
  const counts = answer.counts ?? true
  return {
    headings: [first, ...(counts ? [] : ['Value']), 'Records', 'Share'],
    rows: groups.map((g) => [g.name, ...(counts ? [] : [g.size]), g.rows, share(g.rows, answer.rows)]),
  }
}

const CHARTS = ['bar', 'stacked-bar', 'donut', 'timeline']

function Card(props: {
  widget: Widget
  answer: WidgetAnswer
  terms: Terms
  span: number
  asTable: boolean
  onAsTable: () => void
  onExport: ((chart: NonNullable<Exported['chart']>) => void) | undefined
  open: Open
  onRow: (row: number) => void
  /** Whether a heading of the section stands above the card. */
  under: boolean
}) {
  const { widget, answer, terms, asTable, open, onExport } = props
  const Heading = props.under ? 'h3' : 'h2'
  const id = useId()
  const counts = answer.counts ?? true
  const groups = widget.group ? drawn(terms, widget, answer.groups ?? [], counts, widget.group) : []
  const left = answer.left
  if (left && left.groups > 0) groups.push(rest(groups, left.groups, left.rows))
  // Nothing in the file has this field, so bars would only repeat that.
  const absent = groups.length > 0 && groups.every((g) => g.kind === 'not-stated')
  const total = answer.rows
  let body: ReactNode
  if (widget.type === 'table') {
    body = (
      <div className="chart-scroll">
        <table className="matrix words">
          <caption className="sr-only">{widget.label}</caption>
          <thead>
            <tr>
              {widget.columns.map((c) => (
                <th key={c.field} scope="col">
                  {c.label}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {answer.table?.map((row) => (
              <tr key={row.row}>
                {widget.columns.map((c, i) => {
                  const value = <CellValue cell={row.cells[i] ?? null} shape={c} />
                  return (
                    <td key={c.field}>
                      {i === 0 ? (
                        <button type="button" className="row-button" onClick={() => props.onRow(row.row)}>
                          {value}
                        </button>
                      ) : (
                        value
                      )}
                    </td>
                  )
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    )
  } else if (total === 0) body = <p className="quiet">No records.</p>
  else if (absent) {
    body = (
      <button type="button" className="button small" onClick={() => open()}>
        Not stated in any of {records(total)}
      </button>
    )
  } else if (widget.type === 'matrix' || (asTable && widget.then)) {
    body = <Matrix widget={widget} terms={terms} groups={groups} shaded={!asTable} open={open} />
  } else if (asTable) {
    body = <Numbers widget={widget} terms={terms} groups={groups} total={total} counts={counts} open={open} />
  } else if (widget.type === 'stacked-bar') body = <Stacks groups={groups} open={open} />
  else if (widget.type === 'donut') body = <Donut groups={groups} open={open} />
  else if (widget.type === 'timeline') body = <Columns groups={groups} open={open} />
  else body = <Bars groups={groups} total={total} counts={counts} open={open} />
  return (
    <div className="card" role="group" aria-labelledby={id} style={{ gridColumn: `span ${props.span}` }}>
      <header>
        <Heading id={id}>{widget.label}</Heading>
        {CHARTS.includes(widget.type) && total > 0 && !absent && (
          <IconButton
            small
            label={asTable ? `Show ${widget.label} as a chart` : `Show ${widget.label} as a table`}
            onClick={props.onAsTable}
          >
            {asTable ? <ChartBarIcon aria-hidden /> : <TableIcon aria-hidden />}
          </IconButton>
        )}
        {onExport && total > 0 && (
          <button
            type="button"
            className="icon-button small export"
            aria-label={`Export ${widget.label}`}
            title={`Export ${widget.label}`}
            onClick={() => onExport(chartRows(widget, answer, terms, groups))}
          >
            <DownloadSimpleIcon aria-hidden />
          </button>
        )}
      </header>
      {widget.note && <p className="quiet">{widget.note}</p>}
      {body}
    </div>
  )
}

/** The records of a table counted by one of its columns, without changing the view. */
export function ColumnChart(props: {
  session: number
  view: string
  terms: Terms
  field: string
  label: string
  filters: Filter[]
  search: string
  asTables: boolean
  onExport: ((chart: NonNullable<Exported['chart']>) => void) | undefined
  under: boolean
  /** Show only the records behind one bar. */
  onPick: (filter: Filter) => void
}) {
  const { terms, field, label } = props
  const [turned, setTurned] = useState(false)
  const args = { session: props.session, view: props.view, dataset: terms.dataset.id, field }
  const answer = useAnswer<WidgetAnswer>('chart', { ...args, filters: props.filters, search: props.search }, field)
  if (answer.problem) {
    return <FailurePanel title="Cannot count these records" code={answer.problem.code} detail={answer.problem.detail} />
  }
  const found = answer.value
  if (!found) {
    return (
      <p className="quiet" role="status">
        Counting records...
      </p>
    )
  }
  if (found.rows > 0 && found.groups?.every((g) => g.kind === 'not-stated')) {
    return <p className="quiet">{`${label} is not stated in any of ${records(found.rows)}.`}</p>
  }
  const widget: Widget = {
    type: terms.field(field)?.type === 'date' ? 'timeline' : 'bar',
    label: `Records by ${label}`,
    note: '',
    tone: 'neutral',
    filter: null,
    ofTotal: false,
    group: field,
    labels: [],
    thenLabels: [],
    columns: [],
    span: 1,
  }
  return (
    <Card
      widget={widget}
      answer={found}
      terms={terms}
      span={1}
      asTable={props.asTables !== turned}
      onAsTable={() => setTurned(!turned)}
      onExport={props.onExport}
      open={(filter) => filter && props.onPick(filter)}
      onRow={() => undefined}
      under={props.under}
    />
  )
}

const TILE_ICONS = { danger: XCircleIcon, warning: WarningIcon }

/** A tile with no `open` has no records to show, so it is not a button. */
function Tile({ widget, answer, open }: { widget: Widget; answer: WidgetAnswer; open: Open | undefined }) {
  // An alarming color with a zero beside it would mislead.
  const tone = answer.rows > 0 && (widget.tone === 'danger' || widget.tone === 'warning') ? widget.tone : null
  const Icon = tone && TILE_ICONS[tone]
  const Frame = open ? 'button' : 'div'
  return (
    <Frame
      className={tone ? `tile tile-${tone}` : 'tile'}
      {...(open && { type: 'button' as const, onClick: () => open() })}
    >
      <span className="tile-name">
        {Icon && <Icon weight="fill" aria-hidden />}
        {widget.label}
      </span>
      <span className="tile-value">
        {answer.measure === null || answer.measure === undefined ? 'Not stated' : amount(answer.measure)}
        {widget.ofTotal && answer.total > 0 && (
          <span className="tile-share">{` ${share(answer.rows, answer.total)} of ${answer.total.toLocaleString()}`}</span>
        )}
      </span>
      {widget.note && <span className="quiet">{widget.note}</span>}
    </Frame>
  )
}

export function Dashboard(props: {
  session: number
  view: string
  section: Section
  terms: Terms
  textScale: number
  asTables: boolean
  onAsTables: (on: boolean) => void
  onExport: ((what: Exported) => void) | undefined
  /** Stands on one line with the button for all charts. */
  heading?: ReactNode
  under: boolean
  /** Whether the view has a table of these records to open. */
  opens: boolean
  onOpen: (filters: Filter[]) => void
  onRow: (row: number) => void
}) {
  const { session, view, section, terms, asTables, onExport } = props
  const answer = useAnswer<{ all: number; widgets: WidgetAnswer[] }>('dashboard', {
    session,
    view,
    section: section.id,
  })
  const area = useRef<HTMLDivElement>(null)
  const [fits, setFits] = useState(1)
  // Charts shown the other way round from the rest.
  const [turned, setTurned] = useState<number[]>([])
  const { textScale } = props
  useEffect(() => {
    const element = area.current
    if (!element) return
    const measure = () => setFits(Math.max(1, Math.floor(element.clientWidth / pixels(18, textScale))))
    measure()
    const observer = new ResizeObserver(measure)
    observer.observe(element)
    return () => observer.disconnect()
  }, [textScale])

  const widgets = section.widgets ?? []
  const most = typeof section.columns === 'number' ? section.columns : 3
  const columns = Math.min(fits, most)
  const found = answer.value
  const charts = widgets.some((w) => CHARTS.includes(w.type))
  // Tiles stand together in rows of their own.
  const runs: { tiles: boolean; at: number[] }[] = []
  widgets.forEach((widget, i) => {
    const tiles = widget.type === 'tile'
    const last = runs.at(-1)
    if (last?.tiles === tiles) last.at.push(i)
    else runs.push({ tiles, at: [i] })
  })
  return (
    <div className="dashboard" ref={area}>
      {(props.heading || (charts && found && found.all > 0)) && (
        <div className="dashboard-head">
          {props.heading}
          {charts && found && found.all > 0 && (
            <button
              type="button"
              className="button small all-tables"
              aria-pressed={asTables}
              onClick={() => {
                setTurned([])
                props.onAsTables(!asTables)
              }}
            >
              <TableIcon aria-hidden />
              Show all as tables
            </button>
          )}
        </div>
      )}
      {answer.problem && (
        <FailurePanel title="Cannot count these records" code={answer.problem.code} detail={answer.problem.detail} />
      )}
      {!found && !answer.problem && (
        <p className="empty-note" role="status">
          {answer.read ? `Reading records. ${answer.read.toLocaleString()} so far.` : 'Reading records...'}
        </p>
      )}
      {found &&
        (found.all === 0 ? (
          <p className="empty-note">{section.emptyText || 'This file has no records here.'}</p>
        ) : (
          runs.map((run) => (
            <div
              key={run.at[0]}
              className={run.tiles ? 'tiles' : 'cards'}
              style={run.tiles ? undefined : { gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))` }}
            >
              {run.at.map((i) => {
                const widget = widgets[i]
                const own = found.widgets[i]
                if (!widget || !own) return null
                const open: Open = (...filters) => props.onOpen([...filtersOf(section, widget), ...filters])
                return run.tiles ? (
                  <Tile key={i} widget={widget} answer={own} open={props.opens ? open : undefined} />
                ) : (
                  <Card
                    key={i}
                    widget={widget}
                    answer={own}
                    terms={terms}
                    span={Math.min(columns, widget.span || 1)}
                    asTable={asTables !== turned.includes(i)}
                    onAsTable={() =>
                      setTurned((t) => (t.includes(i) ? t.filter((n) => n !== i) : [...t, i]))
                    }
                    onExport={
                      onExport &&
                      ((chart) =>
                        onExport({
                          name: widget.label,
                          filters: filtersOf(section, widget).map((f) => terms.filter(f)),
                          short: '',
                          rows: chart.rows.length,
                          chart,
                        }))
                    }
                    open={open}
                    onRow={props.onRow}
                    under={props.under}
                  />
                )
              })}
            </div>
          ))
        ))}
    </div>
  )
}
