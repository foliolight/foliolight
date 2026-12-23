// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useId, useRef, useState } from 'react'
import type { StepProps } from './Builder'
import {
  datasetOf,
  editSection,
  find,
  layoutsFor,
  object,
  objects,
  pagesOf,
  placeOf,
  removeSection,
  restoreSection,
  sectionsOf,
  setLayout,
  setPlace,
  text,
  type FieldFound,
  type Obj,
  type Place,
} from './builder-model'
import { CaretDownIcon, CaretRightIcon } from './icons'
import { FailurePanel } from './parts'
import { useAnswer } from './useAnswer'
import type { Json } from './view-types'

const PLACES: [Place, string][] = [
  ['column', 'Column'],
  ['details', 'Details only'],
  ['hidden', 'Hidden'],
]

/** Every field of a list, and where each is shown. */
function ListFields(props: StepProps & { section: Obj }) {
  const { session, view, change, section } = props
  const names = useId()
  const source = datasetOf(view, section.dataset)?.source ?? ''
  const { value, problem } = useAnswer<FieldFound[]>('draftFields', { session, source })
  if (problem) return <FailurePanel title="Cannot read the fields" code={problem.code} detail={problem.detail} />
  if (!value) return <p>Reading...</p>
  const id = text(section.id)
  return (
    <ul className="field-places">
      {value.map((found, i) => (
        <li key={found.path} className="field-place">
            <span className="grow">
              <label htmlFor={`${names}-${i}`}>{found.label}</label>
              {found.records < found.of && (
                <span className="quiet">{` in ${Math.round((found.records / found.of) * 100)}% of records`}</span>
              )}
            </span>
            <select
              id={`${names}-${i}`}
              value={placeOf(view, section, found)}
              onChange={(e) => change(setPlace(view, id, value, found, e.target.value as Place))}
            >
              {PLACES.map(([place, label]) => (
                <option key={place} value={place}>
                  {label}
                </option>
              ))}
            </select>
        </li>
      ))}
    </ul>
  )
}

/** The values of a part that is not a list. */
function PlainFields({ start, view, change, section }: StepProps & { section: Obj }) {
  const id = text(section.id)
  const now = objects(section.fields)
  const before = objects(find(start, id)?.section.fields)
  const paths = new Set(before.map((f) => f.path))
  const all = [...before, ...now.filter((f) => !paths.has(f.path))]
  const toggle = (field: Obj, on: boolean) =>
    change(
      editSection(view, id, (s) => {
        const kept = new Set(now.map((f) => f.path))
        if (on) kept.add(field.path)
        else kept.delete(field.path)
        // As it is now where it is shown, and in the order of the file.
        s.fields = all.filter((f) => kept.has(f.path)).map((f) => now.find((n) => n.path === f.path) ?? f)
      }),
    )
  return (
    <ul className="field-places">
      {all.map((field) => (
        <li key={text(field.path)}>
          <label className="check">
            <input
              type="checkbox"
              checked={now.some((f) => f.path === field.path)}
              onChange={(e) => toggle(field, e.target.checked)}
            />
            {text(field.label) || text(field.path)}
          </label>
        </li>
      ))}
    </ul>
  )
}

/** Choose the parts of the file to show, and how. */
export function ContentStep(props: StepProps) {
  const { start, view, change } = props
  const [open, setOpen] = useState<string | null>(null)
  // What a part was before it was shown another way.
  const before = useRef(new Map<string, Obj>())
  // Parts of the start that are gone can come back, so they stay listed.
  const pages = pagesOf(start)
  const known = new Set<Json | undefined>()
  const list = (sections: Obj[]): Obj[] => sections.flatMap((s) => [s, ...list(sectionsOf(s))])
  for (const page of pages) for (const s of list(sectionsOf(page))) known.add(s.id)
  const added = pagesOf(view).flatMap((p) => list(sectionsOf(p))).filter((s) => !known.has(s.id))

  const show = (id: string, layout: string) => {
    const now = find(view, id)?.section
    if (!now) return
    before.current.set(`${id} ${text(now.layout)}`, now)
    const old = before.current.get(`${id} ${layout}`)
    change(
      old
        ? editSection(view, id, (s) => {
            for (const key of Object.keys(s)) delete s[key]
            Object.assign(s, structuredClone(old), { label: now.label ?? '' })
          })
        : setLayout(view, id, layout),
    )
  }

  const row = (was: Obj, depth: number) => {
    const id = text(was.id)
    const section = find(view, id)?.section
    const label = text((section ?? was).label) || id
    const layouts = section ? layoutsFor(section) : []
    // Any layout a part can be changed to, from how it started.
    const options = layoutsFor(was).length > layouts.length ? layoutsFor(was) : layouts
    const hasFields = section?.layout === 'table' ? !!section.dataset : objects(was.fields).length > 0 && !!section?.fields
    return (
      <li key={id}>
        <div className="part-row" data-depth={depth}>
          <label className="check">
            <input
              type="checkbox"
              checked={!!section}
              onChange={(e) => change(e.target.checked ? restoreSection(view, start, id) : removeSection(view, id))}
            />
            {label}
          </label>
          {section && options.length > 1 && (
            <select
              aria-label={`Show ${label} as`}
              value={text(section.layout)}
              onChange={(e) => show(id, e.target.value)}
            >
              {options.map(([value, words]) => (
                <option key={value} value={value}>
                  {words}
                </option>
              ))}
            </select>
          )}
          {section && hasFields && (
            <button
              type="button"
              className="button small"
              aria-expanded={open === id}
              aria-label={`Fields of ${label}`}
              onClick={() => setOpen(open === id ? null : id)}
            >
              {open === id ? <CaretDownIcon aria-hidden /> : <CaretRightIcon aria-hidden />}
              Fields
            </button>
          )}
        </div>
        {section && open === id && hasFields && (
          <div className="part-more">
            {section.layout === 'table' ? (
              <ListFields {...props} section={section} />
            ) : (
              <PlainFields {...props} section={section} />
            )}
          </div>
        )}
        {sectionsOf(was).length > 0 && (
          <ul className="parts">{sectionsOf(was).map((s) => row(s, depth + 1))}</ul>
        )}
      </li>
    )
  }

  return (
    <>
      <p>Clear a part to leave it out. Outline and Source always show the whole file.</p>
      {props.draft.added > 0 && (
        <p>
          {`${props.draft.added === 1 ? 'One new field was' : `${props.draft.added.toLocaleString()} new fields were`} added to the details of a record. Open Fields to give one a column.`}
        </p>
      )}
      {pages.map((page) => (
        <div key={text(page.id)} role="group" aria-label={text(object(page).label) || 'Parts'}>
          {pages.length > 1 && <h3>{text(page.label)}</h3>}
          <ul className="parts">{sectionsOf(page).map((s) => row(s, 0))}</ul>
        </div>
      ))}
      {added.length > 0 && (
        <div role="group" aria-label="Added by you">
          <h3>Added by you</h3>
          <ul className="parts">{added.map((s) => row({ ...s, sections: [] }, 0))}</ul>
        </div>
      )}
    </>
  )
}
