// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useId, useRef, useState, type ReactNode } from 'react'
import { asProblem, type Problem } from './api'
import type { StepProps } from './Builder'
import {
  addCategory,
  addCharts,
  addPage,
  allSections,
  CHARTS,
  chartFields,
  datasetOf,
  edit,
  editSection,
  fieldsOf,
  fromTests,
  moved,
  moveSection,
  moveToPage,
  object,
  objects,
  pagesOf,
  removeCategory,
  removePage,
  sectionsOf,
  setChart,
  setIn,
  simpleTests,
  TESTS,
  text,
  usesOf,
  type FieldInfo,
  type Obj,
  type Simple,
} from './builder-model'
import { CaretDownIcon, CaretRightIcon, CaretUpIcon, PlusIcon, TrashIcon } from './icons'
import { FailurePanel, IconButton } from './parts'
import { ask } from './useAnswer'
import type { Group } from './view-types'

/** A labelled choice. An empty value stands for none. */
export function Pick(props: {
  label: string
  /** What it is about, for those who hear the label without what is near. */
  of?: string
  value: string
  options: [string, string][]
  none?: string
  onChange: (value: string) => void
}) {
  const id = useId()
  // A value the list does not know stays visible, and is kept.
  const known = props.value === '' || props.options.some(([v]) => v === props.value)
  return (
    <div className="field">
      <label htmlFor={id}>{props.label}</label>
      <select
        id={id}
        aria-label={props.of && `${props.label}: ${props.of}`}
        value={props.value}
        onChange={(e) => props.onChange(e.target.value)}
      >
        {props.none !== undefined && <option value="">{props.none}</option>}
        {!known && <option value={props.value}>{props.value}</option>}
        {props.options.map(([value, label]) => (
          <option key={value} value={value}>
            {label}
          </option>
        ))}
      </select>
    </div>
  )
}

/** Earlier and later. Both stay focusable at the ends, so focus is not lost. */
function Moves(props: { name: string; at: number; of: number; onMove: (by: number) => void }) {
  const { name, at, of } = props
  const [said, setSaid] = useState('')
  const move = (by: number) => {
    const to = at + by
    if (to < 0 || to >= of) return
    props.onMove(by)
    setSaid(`${name} is now ${to + 1} of ${of}`)
  }
  return (
    <span className="moves">
      <button
        type="button"
        className="icon-button small"
        aria-label={`Move ${name} up`}
        title="Move up"
        aria-disabled={at === 0}
        onClick={() => move(-1)}
      >
        <CaretUpIcon aria-hidden />
      </button>
      <button
        type="button"
        className="icon-button small"
        aria-label={`Move ${name} down`}
        title="Move down"
        aria-disabled={at === of - 1}
        onClick={() => move(1)}
      >
        <CaretDownIcon aria-hidden />
      </button>
      <span className="sr-only" role="status">
        {said}
      </span>
    </span>
  )
}

const pairs = (fields: FieldInfo[]): [string, string][] => fields.map((f) => [f.id, f.label])

/** Columns, order, groups and filters of a table. */
function TableOptions({ view, change, section }: StepProps & { section: Obj }) {
  const id = text(section.id)
  const fields = fieldsOf(datasetOf(view, section.dataset))
  const columns = objects(section.columns)
  const sort = object(section.defaultSort)
  const filters = objects(section.filters).map((f) => text(f.field))
  const set = (name: string, value: Obj[] | Obj | string | undefined) =>
    change(editSection(view, id, (s) => setIn(s, name, value)))
  const nameOf = (field: string) => fields.find((f) => f.id === field)?.label ?? field
  return (
    <>
      <h4>Columns</h4>
      <ol className="rows">
        {columns.map((column, i) => {
          const name = text(column.label) || nameOf(text(column.field))
          return (
            <li key={text(column.field) || name}>
              <span className="grow">{name}</span>
              <select
                aria-label={`Width of ${name}`}
                value={text(column.width) || 'normal'}
                onChange={(e) =>
                  change(
                    editSection(view, id, (s) => {
                      const to = objects(s.columns)[i]
                      if (to) setIn(to, 'width', e.target.value === 'normal' ? undefined : e.target.value)
                    }),
                  )
                }
              >
                <option value="narrow">Narrow</option>
                <option value="normal">Normal</option>
                <option value="wide">Wide</option>
              </select>
              <Moves name={name} at={i} of={columns.length} onMove={(by) => set('columns', moved(columns, i, by))} />
            </li>
          )
        })}
      </ol>
      <div className="fields-row">
        <Pick
          label="Sort by"
          none="Order in the file"
          value={text(sort.field)}
          options={pairs(fields)}
          onChange={(field) => set('defaultSort', field ? { ...sort, field } : undefined)}
        />
        {text(sort.field) && (
          <Pick
            label="Direction"
            value={text(sort.direction) || 'asc'}
            options={[
              ['asc', 'Smallest first'],
              ['desc', 'Largest first'],
            ]}
            onChange={(direction) => set('defaultSort', { ...sort, direction })}
          />
        )}
        <Pick
          label="Group by"
          none="No groups"
          value={text(section.groupBy)}
          options={pairs(fields)}
          onChange={(field) => set('groupBy', field)}
        />
      </div>
      <fieldset>
        <legend>Filters above the table</legend>
        <div className="checks">
          {fields.map((f) => (
            <label key={f.id} className="check">
              <input
                type="checkbox"
                checked={filters.includes(f.id)}
                onChange={(e) =>
                  set(
                    'filters',
                    e.target.checked
                      ? [...objects(section.filters), { field: f.id }]
                      : objects(section.filters).filter((x) => x.field !== f.id),
                  )
                }
              />
              {f.label}
            </label>
          ))}
        </div>
      </fieldset>
    </>
  )
}

/** The tests of a condition, all of which must hold. */
function Tests(props: {
  name: string
  tests: Simple[]
  fields: FieldInfo[]
  least: number
  onChange: (tests: Simple[], typing: boolean) => void
}) {
  const { tests, fields, name } = props
  const set = (at: number, part: Partial<Simple>, typing = false) =>
    props.onChange(
      tests.map((t, i) => (i === at ? { ...t, ...part } : t)),
      typing,
    )
  return (
    <div className="tests">
      {tests.map((test, i) => {
        const needs = TESTS.find((t) => t.word === test.test)?.needs
        const which = `${name}, test ${i + 1}`
        return (
          // Tests have no name of their own, and only the last one is added.
          // eslint-disable-next-line react/no-array-index-key
          <div key={i} className="test">
            <span>{i === 0 ? 'When' : 'and'}</span>
            <select aria-label={`Field of ${which}`} value={test.field} onChange={(e) => set(i, { field: e.target.value })}>
              {fields.map((f) => (
                <option key={f.id} value={f.id}>
                  {f.label}
                </option>
              ))}
            </select>
            <select aria-label={`Kind of ${which}`} value={test.test} onChange={(e) => set(i, { test: e.target.value })}>
              {TESTS.map((t) => (
                <option key={t.word} value={t.word}>
                  {t.label}
                </option>
              ))}
            </select>
            {needs !== 'nothing' && (
              <input
                aria-label={`Value of ${which}`}
                placeholder={needs === 'bound' ? '10, 2026-01-31 or today' : undefined}
                value={test.value}
                onChange={(e) => set(i, { value: e.target.value }, true)}
              />
            )}
            {tests.length > props.least && (
              <IconButton small label={`Remove ${which}`} onClick={() => props.onChange(tests.filter((_, n) => n !== i), false)}>
                <TrashIcon aria-hidden />
              </IconButton>
            )}
          </div>
        )
      })}
      <button
        type="button"
        className="button small"
        aria-label={`${tests.length === 0 ? 'Count only some records' : 'Add a test'}: ${name}`}
        onClick={() => props.onChange([...tests, { field: fields[0]?.id ?? '', test: 'exists', value: '' }], false)}
      >
        <PlusIcon aria-hidden />
        {tests.length === 0 ? 'Count only some records' : 'Add a test'}
      </button>
    </div>
  )
}

/** The numbers and charts of a page. */
function Charts({ view, change, section }: StepProps & { section: Obj }) {
  const id = text(section.id)
  const fields = fieldsOf(datasetOf(view, section.dataset))
  const widgets = objects(section.widgets)
  const set = (next: Obj[], key?: string) =>
    change(
      editSection(view, id, (s) => {
        s.widgets = next
      }),
      key,
    )
  const swap = (at: number, widget: Obj, key?: string) =>
    set(
      widgets.map((w, i) => (i === at ? widget : w)),
      key,
    )
  return (
    <>
      <ol className="cards-list">
        {widgets.map((widget, i) => {
          const name = text(widget.label) || `Chart ${i + 1}`
          const kind = CHARTS.find((c) => c.type === widget.type)
          const tests = simpleTests(widget.filter)
          const part = (field: string, value: string, key?: string) => {
            const next = { ...widget }
            setIn(next, field, value)
            // An order or names belong to the field they were made for.
            if (field === 'groupBy') for (const k of ['order', 'labels']) delete next[k]
            if (field === 'stackBy') for (const k of ['stackOrder', 'stackLabels']) delete next[k]
            swap(i, next, key)
          }
          return (
            // eslint-disable-next-line react/no-array-index-key
            <li key={i}>
              <div className="row-head">
                <input
                  aria-label={`Name of chart ${i + 1}`}
                  value={text(widget.label)}
                  onChange={(e) => part('label', e.target.value, `chart ${id} ${i}`)}
                />
                <Moves name={name} at={i} of={widgets.length} onMove={(by) => set(moved(widgets, i, by))} />
                <IconButton small label={`Remove ${name}`} onClick={() => set(widgets.filter((_, n) => n !== i))}>
                  <TrashIcon aria-hidden />
                </IconButton>
              </div>
              {kind ? (
                <div className="fields-row">
                  <Pick
                    label="Shown as"
                    of={name}
                    value={kind.type}
                    options={CHARTS.filter((c) => c.fields.every(([slot]) => chartFields(fields, slot).length > 0)).map(
                      (c) => [c.type, c.label],
                    )}
                    onChange={(type) => swap(i, setChart(widget, type, fields))}
                  />
                  {kind.fields.map(([slot, label]) => (
                    <Pick
                      key={slot}
                      label={label}
                      of={name}
                      value={text(widget[slot])}
                      options={pairs(chartFields(fields, slot))}
                      onChange={(field) => part(slot, field)}
                    />
                  ))}
                </div>
              ) : (
                <p className="quiet">A short table. Its columns can be changed in the file.</p>
              )}
              {tests ? (
                <Tests
                  name={name}
                  tests={tests}
                  fields={fields}
                  least={0}
                  onChange={(next, typing) => {
                    const changed = { ...widget }
                    setIn(changed, 'filter', next.length > 0 ? fromTests(next) : undefined)
                    swap(i, changed, typing ? `chart filter ${id} ${i}` : undefined)
                  }}
                />
              ) : (
                <p className="quiet">Counts only some records, by a rule that can be changed in the file.</p>
              )}
            </li>
          )
        })}
      </ol>
      <button
        type="button"
        className="button small"
        onClick={() => set([...widgets, { type: 'tile', label: 'New number' }])}
      >
        <PlusIcon aria-hidden />
        Add a number or chart
      </button>
    </>
  )
}

/** Categories worked out from the fields of a list. */
function Categories({ view, change, dataset }: StepProps & { dataset: Obj }) {
  const id = text(dataset.id)
  const derived = Object.entries(object(dataset.derived))
  const set = (field: string, next: Obj, key?: string) =>
    change(
      edit(view, (v) => {
        const to = datasetOf(v, id)
        if (to) to.derived = { ...object(to.derived), [field]: next }
      }),
      key,
    )
  return (
    <>
      <p className="quiet">
        A category is a new field with a value worked out by rules, such as “Overdue”. The first rule that fits is
        used.
      </p>
      <ul className="cards-list">
        {derived.map(([field, raw], n) => {
          const category = object(raw)
          const name = text(category.label) || field
          const rules = objects(category.rules)
          // A category cannot be worked out from itself.
          const fields = fieldsOf(dataset).filter((f) => !f.derived)
          const uses = usesOf(view, id, field)
          const tests = rules.map((r) => simpleTests(r.when))
          const simple = tests.every((t) => t?.every((s) => fields.some((f) => f.id === s.field)))
          const swap = (at: number, rule: Obj, key?: string) =>
            set(field, { ...category, rules: rules.map((r, i) => (i === at ? rule : r)) }, key)
          return (
            <li key={field}>
              <div className="row-head">
                <input
                  aria-label={`Name of category ${n + 1}`}
                  value={text(category.label)}
                  onChange={(e) => set(field, { ...category, label: e.target.value }, `category ${id} ${field}`)}
                />
                {uses.length === 0 && (
                  <IconButton small label={`Remove ${name}`} onClick={() => change(removeCategory(view, id, field))}>
                    <TrashIcon aria-hidden />
                  </IconButton>
                )}
              </div>
              {uses.length > 0 && <p className="quiet">{`Used in ${uses.join(', ')}`}</p>}
              {simple ? (
                <>
                  <ol className="rules">
                    {rules.map((rule, i) => (
                      // eslint-disable-next-line react/no-array-index-key
                      <li key={i}>
                        <Tests
                          name={`${name}, rule ${i + 1}`}
                          tests={tests[i] ?? []}
                          fields={fields}
                          least={1}
                          onChange={(next, typing) =>
                            swap(i, { ...rule, when: fromTests(next) }, typing ? `rule ${field} ${i}` : undefined)
                          }
                        />
                        <div className="test">
                          <span>then it is</span>
                          <input
                            aria-label={`Result of ${name}, rule ${i + 1}`}
                            value={text(rule.value)}
                            onChange={(e) => swap(i, { ...rule, value: e.target.value }, `result ${field} ${i}`)}
                          />
                          {rules.length > 1 && (
                            <IconButton
                              small
                              label={`Remove rule ${i + 1} of ${name}`}
                              onClick={() => set(field, { ...category, rules: rules.filter((_, n) => n !== i) })}
                            >
                              <TrashIcon aria-hidden />
                            </IconButton>
                          )}
                        </div>
                      </li>
                    ))}
                  </ol>
                  <button
                    type="button"
                    className="button small"
                    aria-label={`Add a rule to ${name}`}
                    onClick={() =>
                      set(field, {
                        ...category,
                        rules: [...rules, { when: { field: fields[0]?.id ?? '', exists: true }, value: 'New value' }],
                      })
                    }
                  >
                    <PlusIcon aria-hidden />
                    Add a rule
                  </button>
                </>
              ) : (
                <p className="quiet">Its rules can be changed in the file.</p>
              )}
              <div className="test">
                <span>Otherwise it is</span>
                <input
                  aria-label={`${name} when no rule fits`}
                  value={text(category.otherwise)}
                  onChange={(e) => {
                    const next = { ...category }
                    setIn(next, 'otherwise', e.target.value)
                    set(field, next, `otherwise ${field}`)
                  }}
                />
              </div>
            </li>
          )
        })}
      </ul>
      <button type="button" className="button small" onClick={() => change(addCategory(view, id, 'New category'))}>
        <PlusIcon aria-hidden />
        Add a category
      </button>
    </>
  )
}

/** A part that opens to show its options. */
export function More(props: { label: string; children: ReactNode }) {
  const [open, setOpen] = useState(false)
  return (
    <div className="more">
      <button type="button" className="button small" aria-expanded={open} onClick={() => setOpen(!open)}>
        {open ? <CaretDownIcon aria-hidden /> : <CaretRightIcon aria-hidden />}
        {props.label}
      </button>
      {open && <div className="part-more">{props.children}</div>}
    </div>
  )
}

/** Pages, the order of their parts, tables, categories and charts. */
export function LayoutStep(props: StepProps) {
  const { view, change, session, shown } = props
  const pages = pagesOf(view)
  const real = objects(view.pages)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<Problem | null>(null)
  const sections = allSections(view)
  const lists = objects(view.datasets).filter((d) => sections.some((s) => s.dataset === d.id))
  const charted = new Set(sections.filter((s) => s.layout === 'dashboard').map((s) => s.dataset))

  // Leaving the step ends it.
  const here = useRef(true)
  useEffect(() => {
    here.current = true
    return () => {
      here.current = false
    }
  }, [])

  // Fields with a few values that repeat make the useful charts.
  const chart = async (dataset: Obj) => {
    setBusy(true)
    setProblem(null)
    try {
      const id = text(dataset.id)
      const columns = sections.filter((s) => s.dataset === id).flatMap((s) => objects(s.columns).map((c) => text(c.field)))
      const repeating: string[] = []
      // A column that reads a place of its own has no field to count by.
      for (const field of new Set(columns.filter(Boolean))) {
        if (repeating.length === 4 || !here.current) break
        // One at a time, since the first good ones are enough.
        // eslint-disable-next-line no-await-in-loop
        const { groups } = await ask<{ groups: Group[] }>('values', { session, view: shown, dataset: id, field })
        const stated = groups.filter((g) => g.kind === 'value')
        const rows = stated.reduce((sum, g) => sum + g.rows, 0)
        if (stated.length > 1 && stated.length <= 12 && rows > stated.length) repeating.push(field)
      }
      if (!here.current) return
      change((now) => addCharts(now, id, repeating))
    } catch (error) {
      setProblem(asProblem(error))
    }
    setBusy(false)
  }

  const part = (section: Obj, among: Obj[], at: number, page: Obj, top: boolean): ReactNode => {
    const id = text(section.id)
    const name = text(section.label) || id
    const inside = sectionsOf(section)
    return (
      <li key={id}>
        <div className="row-head">
          <input
            aria-label={`Name of the part ${id}`}
            value={text(section.label)}
            onChange={(e) =>
              change(
                editSection(view, id, (s) => {
                  s.label = e.target.value
                }),
                `label ${id}`,
              )
            }
          />
          <Moves name={name} at={at} of={among.length} onMove={(by) => change(moveSection(view, id, by))} />
        </div>
        {top && real.length > 1 && (
          <Pick
            label="Page"
            of={name}
            value={text(page.id)}
            options={real.map((p) => [text(p.id), text(p.label) || text(p.id)])}
            onChange={(to) => change(moveToPage(view, id, to))}
          />
        )}
        {section.layout === 'table' && (
          <More label={`Table options of ${name}`}>
            <TableOptions {...props} section={section} />
          </More>
        )}
        {section.layout === 'dashboard' && (
          <More label={`Charts of ${name}`}>
            <Charts {...props} section={section} />
          </More>
        )}
        {inside.length > 0 && (
          <ol className="cards-list">{inside.map((s, i) => part(s, inside, i, page, false))}</ol>
        )}
      </li>
    )
  }

  return (
    <>
      {pages.map((page, i) => {
        const id = text(page.id)
        const name = text(page.label) || id
        const among = sectionsOf(page)
        return (
          <section key={id || 'only'} className="builder-page" aria-label={real.length > 0 ? `Page ${name}` : 'Parts'}>
            {real.length > 0 && (
              <div className="row-head">
                <h3>{`Page ${i + 1}`}</h3>
                <input
                  aria-label={`Name of page ${i + 1}`}
                  value={text(page.label)}
                  onChange={(e) =>
                    change(
                      edit(view, (v) => {
                        const to = objects(v.pages)[i]
                        if (to) to.label = e.target.value
                      }),
                      `page ${id}`,
                    )
                  }
                />
                <Moves
                  name={`page ${name}`}
                  at={i}
                  of={pages.length}
                  onMove={(by) =>
                    change(
                      edit(view, (v) => {
                        v.pages = moved(objects(v.pages), i, by)
                      }),
                    )
                  }
                />
                {among.length === 0 && pages.length > 1 && (
                  <IconButton small label={`Remove page ${name}`} onClick={() => change(removePage(view, id))}>
                    <TrashIcon aria-hidden />
                  </IconButton>
                )}
              </div>
            )}
            {among.length === 0 ? (
              <p className="quiet">Nothing on this page yet. Move a part here with its Page list.</p>
            ) : (
              <ol className="cards-list">{among.map((s, n) => part(s, among, n, page, true))}</ol>
            )}
          </section>
        )
      })}
      <div className="actions">
        <button type="button" className="button small" onClick={() => change(addPage(view, 'New page'))}>
          <PlusIcon aria-hidden />
          Add a page
        </button>
      </div>
      {problem && <FailurePanel title="Cannot make the charts" code={problem.code} detail={problem.detail} />}
      {lists.map((dataset) => {
        const name = text(dataset.label) || text(dataset.id)
        return (
          <section key={text(dataset.id)} aria-label={`Counts of ${name}`} className="builder-page">
            <h3>{name}</h3>
            {!charted.has(dataset.id ?? null) && (
              <button
                type="button"
                className="button small"
                disabled={busy || !shown}
                onClick={() => void chart(dataset)}
              >
                <PlusIcon aria-hidden />
                {busy ? 'Reading the values...' : `Add charts of ${name}`}
              </button>
            )}
            <More label={`Categories of ${name}`}>
              <Categories {...props} dataset={dataset} />
            </More>
          </section>
        )
      })}
    </>
  )
}
