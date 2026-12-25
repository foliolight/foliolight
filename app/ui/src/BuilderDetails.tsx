// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import type { StepProps } from './Builder'
import {
  allSections,
  columnFormats,
  datasetOf,
  edit,
  editSection,
  fieldsOf,
  linkable,
  linksOf,
  newId,
  setLink,
  FORMATS,
  neededWords,
  object,
  objects,
  renameField,
  ruleWords,
  setFormat,
  setIn,
  text,
  type Obj,
  targetView,
  withTargetView,
} from './builder-model'
import { More, Pick } from './BuilderLayout'
import { TrashIcon } from './icons'
import { FailurePanel, IconButton } from './parts'
import { useAnswer } from './useAnswer'
import type { Group, Json, ViewsAnswer } from './view-types'

const TONES: [string, string][] = [
  ['neutral', 'Gray'],
  ['success', 'Green'],
  ['warning', 'Yellow'],
  ['danger', 'Red'],
  ['info', 'Blue'],
]

/** Words and colors for the values of a column. */
function Values(props: StepProps & { section: Obj; column: Obj; name: string }) {
  const { view, change, session, shown, section, column, name } = props
  const id = text(section.id)
  const field = text(column.field)
  const { value, problem } = useAnswer<{ groups: Group[]; more: number }>(
    'values',
    shown ? { session, view: shown, dataset: text(section.dataset), field } : null,
  )
  const labels = object(column.enumLabels)
  const badges = object(column.badges)
  if (problem) return <FailurePanel title="Cannot read the values" code={problem.code} detail={problem.detail} />
  if (!value) return <p>Reading...</p>
  const stated = value.groups.filter((g) => g.kind === 'value').map((g) => g.value)
  const values = [...new Set([...stated.slice(0, 40), ...Object.keys(labels), ...Object.keys(badges)])]
  const set = (part: 'enumLabels' | 'badges', of: string, to: string, key?: string) =>
    change(
      editSection(view, id, (s) => {
        const found = objects(s.columns).find((c) => c.field === field)
        if (!found) return
        const next = { ...object(found[part]) }
        setIn(next, of, to)
        setIn(found, part, Object.keys(next).length > 0 ? next : undefined)
      }),
      key,
    )
  return (
    <>
      <ul className="rows">
        {values.map((v) => (
          <li key={v}>
            <span className="grow">{v}</span>
            <input
              aria-label={`Name for ${v} in ${name}`}
              placeholder="As in the file"
              value={text(labels[v])}
              onChange={(e) => set('enumLabels', v, e.target.value, `value ${id} ${field} ${v}`)}
            />
            {column.format === 'badge' && (
              <select
                aria-label={`Color for ${v} in ${name}`}
                value={text(badges[v]) || 'neutral'}
                onChange={(e) => set('badges', v, e.target.value)}
              >
                {TONES.map(([tone, label]) => (
                  <option key={tone} value={tone}>
                    {label}
                  </option>
                ))}
              </select>
            )}
          </li>
        ))}
      </ul>
      {stated.length > 40 && <p className="quiet">Only the first 40 values are listed.</p>}
    </>
  )
}

/** As written, so that it can be cleared and typed again. */
function nameOf(dataset: Obj | null, field: string): string {
  const read = object(object(dataset?.fields)[field] ?? object(dataset?.derived)[field])
  return 'label' in read ? text(read.label) : field
}

function Columns(props: StepProps & { section: Obj }) {
  const { view, change, section } = props
  const id = text(section.id)
  const dataset = datasetOf(view, section.dataset)
  const fields = fieldsOf(dataset)
  return (
    <ul className="cards-list">
      {objects(section.columns).map((column) => {
        const field = text(column.field)
        const known = fields.find((f) => f.id === field)
        if (!known) return null
        const name = text(column.label) || known.label
        const formats = columnFormats(dataset, field)
        const format = text(column.format) || (['number', 'date', 'datetime', 'boolean'].includes(known.type) ? known.type : 'text')
        return (
          <li key={field}>
            <div className="fields-row">
              <div className="field">
                <label htmlFor={`${id}-${field}-name`}>Name</label>
                <input
                  id={`${id}-${field}-name`}
                  aria-label={`Name of ${known.id}`}
                  placeholder={known.id}
                  value={'label' in column ? text(column.label) : nameOf(dataset, field)}
                  onChange={(e) => change(renameField(view, id, field, e.target.value), `field ${id} ${field}`)}
                />
              </div>
              {formats.length > 0 && (
                <Pick
                  label={`Show ${name} as`}
                  value={format}
                  options={formats}
                  onChange={(to) => change(setFormat(view, id, field, to))}
                />
              )}
            </div>
            {['text', 'badge', 'enum-label'].includes(format) && (
              <More label={`Names${format === 'badge' ? ' and colors' : ''} for the values of ${name}`}>
                <Values {...props} column={column} name={name} />
              </More>
            )}
          </li>
        )
      })}
    </ul>
  )
}

/** Names and formats of single values. */
function Singles({ view, change, section }: StepProps & { section: Obj }) {
  const id = text(section.id)
  const set = (at: number, name: string, value: string, key?: string) =>
    change(
      editSection(view, id, (s) => {
        const field = objects(s.fields)[at]
        if (field) setIn(field, name, value)
      }),
      key,
    )
  return (
    <ul className="cards-list">
      {objects(section.fields).map((field, i) => (
        <li key={text(field.path)} className="fields-row">
          <div className="field">
            <label htmlFor={`${id}-${i}-name`}>Name</label>
            <input
              id={`${id}-${i}-name`}
              aria-label={`Name of ${text(field.path)}`}
              value={text(field.label)}
              onChange={(e) => set(i, 'label', e.target.value, `single ${id} ${i}`)}
            />
          </div>
          <Pick
            label={`Show ${text(field.label) || text(field.path)} as`}
            value={text(field.format) || 'text'}
            options={FORMATS}
            onChange={(format) => set(i, 'format', format === 'text' ? '' : format)}
          />
        </li>
      ))}
    </ul>
  )
}

/** A list of conditions in words, each of which can be taken away. */
function Rules(props: {
  label: string
  items: Json[]
  words: (item: Json) => string
  /** How many must stay. */
  least: number
  onRemove: (at: number) => void
}) {
  return (
    <ul className="rows" aria-label={props.label}>
      {props.items.map((item, i) => {
        const words = props.words(item)
        return (
          <li key={JSON.stringify(item)}>
            <span className="grow">{words}</span>
            {props.items.length > props.least && (
              <button
                type="button"
                className="button small"
                aria-label={`Remove: ${words}`}
                onClick={() => props.onRemove(i)}
              >
                Remove
              </button>
            )}
          </li>
        )
      })}
    </ul>
  )
}

const ID_KINDS: [string, string][] = [
  ['oscal-control-id', 'A control, such as AC-2'],
  ['oscal-uuid', 'An item with this UUID'],
  ['record-key', 'A record with this key'],
  ['json-pointer', 'A place in the file'],
]

/** What the view says is offered too, even if this library has no such type. */
const withOwn = (options: [string, string][], own: string): [string, string][] =>
  !own || options.some(([id]) => id === own) ? options : [...options, [own, own]]

/** Fields that lead to an item in another file of the same system. */
function OtherFiles({ view, change, session }: StepProps) {
  const { value } = useAnswer<{ id: string; label: string }[]>('otherTypes', { session })
  const views = useAnswer<ViewsAnswer>('views', { session })
  const links = linksOf(view)
  const fields = linkable(view)
  const known = (value ?? []).filter((t) => t.id !== 'Other').map((t): [string, string] => [t.id, t.label])
  const first = fields[0]
  if (links.length === 0 && (!first || known.length === 0)) return null
  return (
    <section className="builder-page">
      <h3>Links to other files</h3>
      <p className="quiet">
        A value can open another file of the same system, at the item it names. The other file is read only when
        someone selects the value.
      </p>
      <ul className="cards-list">
        {links.map((link, i) => {
          const target = object(link.target)
          const field = text(link.field)
          const name = `link ${i + 1}`
          const set = (next: Obj, key?: string) => change(setLink(view, i, { ...link, ...next }), key)
          return (
            <li key={text(link.id) || i}>
              <div className="fields-row">
                <Pick
                  label="From"
                  of={name}
                  value={field}
                  options={withOwn(fields, field)}
                  onChange={(to) => set({ field: to })}
                />
                <Pick
                  label="To the"
                  of={name}
                  value={text(target.documentType)}
                  options={withOwn(known, text(target.documentType))}
                  onChange={(to) => set({ target: { ...withTargetView(target, ''), documentType: to } })}
                />
                <Pick
                  label="The value names"
                  of={name}
                  value={text(target.idKind)}
                  options={ID_KINDS}
                  onChange={(to) => set({ target: { ...withTargetView(target, ''), idKind: to } })}
                />
                {(target.idKind === 'record-key' || targetView(target)) && (
                  <Pick
                    label="The view that names records there"
                    of={name}
                    value={targetView(target)}
                    none="The one that file is shown with"
                    options={(views.value?.all ?? []).map((v): [string, string] => [v.id, v.name])}
                    onChange={(to) => set({ target: withTargetView(target, to) })}
                  />
                )}
                <Pick
                  label="Version"
                  of={name}
                  value={text(target.version) || 'current'}
                  options={[
                    ['current', 'The current one'],
                    ['same-period', 'From the same time as this file'],
                  ]}
                  onChange={(to) => set({ target: { ...target, version: to } })}
                />
                <div className="field">
                  <label htmlFor={`link-${i}-label`}>Words for it</label>
                  <input
                    id={`link-${i}-label`}
                    aria-label={`Words for it: ${name}`}
                    placeholder={`Open in ${text(target.documentType)}`}
                    value={text(link.label)}
                    onChange={(e) => {
                      const next: Obj = { ...link }
                      setIn(next, 'label', e.target.value)
                      change(setLink(view, i, next), `link ${i}`)
                    }}
                  />
                </div>
                <IconButton small label={`Remove ${name}`} onClick={() => change(setLink(view, i, null))}>
                  <TrashIcon aria-hidden />
                </IconButton>
              </div>
            </li>
          )
        })}
      </ul>
      {first && known[0] && (
        <button
          type="button"
          className="button small"
          onClick={() => {
            const id = newId('link', links.map((l) => text(l.id)))
            const target = { documentType: known[0]?.[0] ?? '', version: 'current', idKind: 'oscal-control-id' }
            change(setLink(view, links.length, { id, field: first[0], target }))
          }}
        >
          Add a link to another file
        </button>
      )}
    </section>
  )
}

const listOf = (value: Json | undefined): Json[] => (Array.isArray(value) ? value : value === undefined ? [] : [value])

/** How values are written, and which files the view is for. */
export function DetailsStep(props: StepProps) {
  const { view, change, draft } = props
  const sections = allSections(view)
  const match = object(view.match)
  const fit = object(view.fit)
  const all = listOf(match.all)
  const any = listOf(match.any)
  const required = listOf(fit.required)
  const expected = listOf(fit.expected)
  const drop = (part: 'match' | 'fit', name: string, at: number) =>
    change(
      edit(view, (v) => {
        const holder = object(v[part])
        holder[name] = listOf(holder[name]).filter((_, i) => i !== at)
      }),
    )
  const singles = sections.flatMap((s) =>
    s.layout === 'fields' || s.layout === 'cards'
      ? objects(s.fields).map((f): [string, string] => [
          text(f.path).startsWith('/') ? text(f.path) : `${text(s.source).replace(/\/$/, '')}/${text(f.path)}`,
          text(f.label) || text(f.path),
        ])
      : [],
  )
  const title = text(object(view.display).title)
  // Only places that hold one value can name a file.
  const titles = singles.filter(([path]) => !path.includes('*'))
  return (
    <>
      <section className="builder-page">
        <h3>How values are shown</h3>
        {sections.map((s) => {
          const name = text(s.label) || text(s.id)
          if (s.layout === 'table' && s.dataset) {
            return (
              <More key={text(s.id)} label={`Columns of ${name}`}>
                <Columns {...props} section={s} />
              </More>
            )
          }
          return objects(s.fields).length > 0 ? (
            <More key={text(s.id)} label={`Values of ${name}`}>
              <Singles {...props} section={s} />
            </More>
          ) : null
        })}
        {(titles.length > 0 || title) && (
          <Pick
            label="Title above the file"
            none="None"
            value={title}
            options={titles}
            onChange={(path) =>
              change(
                edit(view, (v) => {
                  const display = { ...object(v.display) }
                  setIn(display, 'title', path)
                  setIn(v, 'display', Object.keys(display).length > 0 ? display : undefined)
                }),
              )
            }
          />
        )}
      </section>

      <OtherFiles {...props} />

      <section className="builder-page">
        <h3>Which files it is for</h3>
        <p className="quiet">The view is offered for files where all of this is true.</p>
        {listOf(match.formats).length > 0 && (
          <p>{`Kind of file: ${listOf(match.formats).map((f) => text(f).toUpperCase()).join(', ')}`}</p>
        )}
        <Rules
          label="All of these"
          items={all}
          words={(rule) => ruleWords(object(rule))}
          least={any.length > 0 ? 0 : 1}
          onRemove={(at) => drop('match', 'all', at)}
        />
        {any.length > 0 && (
          <>
            <p>And at least one of these:</p>
            <Rules
              label="At least one of these"
              items={any}
              words={(rule) => ruleWords(object(rule))}
              least={1}
              onRemove={(at) => drop('match', 'any', at)}
            />
          </>
        )}
        {all.length + any.length === 0 && (
          <p>Nothing in this file tells it apart from others, so the view is not offered. You can still choose it.</p>
        )}
      </section>

      <section className="builder-page">
        <h3>What a file must have</h3>
        {view.fit === undefined ? (
          <p>This is worked out from what the view shows.</p>
        ) : (
          <>
            <p className="quiet">A file without these gets a warning that the view does not fit.</p>
            {required.length === 0 && <p>Nothing.</p>}
            <Rules
              label="Must have"
              items={required}
              words={neededWords}
              least={0}
              onRemove={(at) => drop('fit', 'required', at)}
            />
            {expected.length > 0 && (
              <More label={`Fields worth a note when they are missing (${expected.length})`}>
                <Rules
                  label="Worth a note"
                  items={expected}
                  words={neededWords}
                  least={0}
                  onRemove={(at) => drop('fit', 'expected', at)}
                />
              </More>
            )}
          </>
        )}
        {draft.partial && (
          <p className="quiet">The sample is large, so only part of it was read to work this out.</p>
        )}
      </section>
    </>
  )
}
