// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useId, useState } from 'react'
import { asProblem, call, type Problem } from './api'
import { mistakeWords, withAbout, type Building, type Checked, type StepProps } from './Builder'
import { allSections, layoutsFor, newId, nextVersion, notesFor, object, objects, text } from './builder-model'
import { CopyButton, FailurePanel, Status } from './parts'
import type { ViewsAnswer } from './view-types'
import { count } from './words'

/** Choose what to start from. */
export function SampleStep(
  props: StepProps & { views: ViewsAnswer; from: Building; onFrom: (from: Building) => void },
) {
  const { draft, view, views, from } = props
  const id = useId()
  const made = views.all.filter((v) => views.matching.includes(v.id))
  const others = views.all.filter((v) => !views.matching.includes(v.id))
  const sections = allSections(view)
  const own = views.all.find((v) => v.id === from.from && v.own)
  return (
    <>
      <p>A view says how a kind of file is shown. This file is the sample. Nothing in it is changed.</p>
      <div className="field">
        <label htmlFor={id}>Start from</label>
        <select
          id={id}
          value={from.from ?? ''}
          onChange={(event) => props.onFrom({ from: event.target.value || null, add: false })}
        >
          <option value="">What is in this file</option>
          {made.length > 0 && (
            <optgroup label="Made for this kind of file">
              {made.map((v) => (
                <option key={v.id} value={v.id}>
                  {v.own ? `${v.name} (yours)` : `A copy of ${v.name}`}
                </option>
              ))}
            </optgroup>
          )}
          <optgroup label="Other views">
            {others.map((v) => (
              <option key={v.id} value={v.id}>
                {v.own ? `${v.name} (yours)` : `A copy of ${v.name}`}
              </option>
            ))}
          </optgroup>
        </select>
      </div>
      {own && <p>{`You are changing your own view. Saving replaces it.`}</p>}
      {draft.base && !own && (
        <p>The copy keeps only what you change, so it also gets later improvements to the original.</p>
      )}
      {from.from === null && (
        <>
          <h3>Found in this file</h3>
          <ul className="plain-list">
            {sections.map((s) => (
              <li key={text(s.id)}>{`${text(s.label)}: ${foundWords(s)}`}</li>
            ))}
          </ul>
          {draft.partial && (
            <Status tone="info">The file has more parts than are listed. Outline shows all of them.</Status>
          )}
          <p>The view on the right already works. Choose Next to adjust it, or go to Save.</p>
        </>
      )}
    </>
  )
}

function foundWords(section: ReturnType<typeof allSections>[number]): string {
  if (section.layout === 'table') {
    const fields = objects(object(section.detail).fields).length
    return `a list, shown as a table with ${count(objects(section.columns).length, 'column')} of ${count(fields, 'field')}`
  }
  if (section.layout === 'fields') return count(objects(section.fields).length, 'value')
  return (layoutsFor(section)[0]?.[1] ?? 'outline').toLowerCase()
}

/** Name the view and save it. */
export function SaveStep(
  props: StepProps & {
    checked: Checked | null
    /** The last change has not been checked yet. */
    waiting: boolean
    /** Ids that views have already. */
    used: string[]
    canBind: boolean
    onSaved: (view: string, forFolder: boolean) => void
  },
) {
  const { draft, view, change, checked, waiting } = props
  const about = object(view.metadata)
  const wasId = text(object(draft.view.metadata).id)
  const id = useId()
  // The id follows the name until someone writes one.
  const [free, setFree] = useState(!draft.own)
  const [forFolder, setForFolder] = useState(props.canBind)
  const [showText, setShowText] = useState(false)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<Problem | null>(null)
  const [exported, setExported] = useState<string | null>(null)
  const replaces = draft.own && text(about.id) === wasId
  const mistakes = checked?.errors ?? []

  const rename = (name: string) => {
    let next = withAbout(view, 'name', name)
    if (free) next = withAbout(next, 'id', `local/${newId(name, props.used.map((u) => u.replace(/^local\//, '')))}`)
    change(next, 'name')
  }
  const save = async () => {
    setBusy(true)
    setProblem(null)
    try {
      // The version tells one saved form of a view from the next.
      const now = object(draft.view.metadata)
      const next = replaces ? withAbout(view, 'version', nextVersion(text(now.version))) : view
      const saved = await call<{ id: string }>('draftSave', { session: props.session, view: next, base: draft.base, replace: replaces })
      props.onSaved(saved.id, forFolder)
    } catch (error) {
      setProblem(asProblem(error))
      setBusy(false)
    }
  }
  const send = async () => {
    setProblem(null)
    setExported(null)
    try {
      const done = await call<{ path?: string }>('draftExport', { session: props.session, view, notes: notesFor(draft, view) })
      if (done.path) setExported(done.path)
    } catch (error) {
      setProblem(asProblem(error))
    }
  }
  return (
    <>
      <div className="field">
        <label htmlFor={`${id}-name`}>Name</label>
        <input id={`${id}-name`} value={text(about.name)} maxLength={100} onChange={(e) => rename(e.target.value)} />
      </div>
      <div className="field">
        <label htmlFor={`${id}-about`}>What it is for (optional)</label>
        <input
          id={`${id}-about`}
          value={text(about.description)}
          maxLength={300}
          onChange={(e) => change(withAbout(view, 'description', e.target.value), 'description')}
        />
      </div>
      <div className="field">
        <label htmlFor={`${id}-id`}>Id</label>
        <input
          id={`${id}-id`}
          value={text(about.id)}
          maxLength={200}
          spellCheck={false}
          aria-describedby={`${id}-id-note`}
          onChange={(e) => {
            setFree(false)
            change(withAbout(view, 'id', e.target.value), 'id')
          }}
        />
        <p className="quiet" id={`${id}-id-note`}>
          {draft.own
            ? 'With another id this is saved as a new view, and the old one stays.'
            : 'Tells views apart. Small letters, digits and dashes, like my-team/scan-report.'}
        </p>
      </div>
      {props.canBind && (
        <label className="check">
          <input type="checkbox" checked={forFolder} onChange={(e) => setForFolder(e.target.checked)} />
          Use it for the folder of this file
        </label>
      )}
      {mistakes.length > 0 ? (
        <div>
          <Status tone="warning">Correct this before you save:</Status>
          <ul className="plain-list">
            {mistakes.map((m) => (
              <li key={`${m.at} ${m.message}`}>{mistakeWords(view, m)}</li>
            ))}
          </ul>
        </div>
      ) : (
        checked && <Status tone="matches">The view is ready to save.</Status>
      )}
      {(checked?.warnings.length ?? 0) > 0 && (
        <ul className="plain-list">
          {checked?.warnings.map((m) => (
            <li key={`${m.at} ${m.message}`}>{mistakeWords(view, m)}</li>
          ))}
        </ul>
      )}
      {draft.base && checked && !checked.extends && mistakes.length === 0 && (
        <p>
          Because of what you changed, this is saved as a full copy. Later improvements to the original will not reach
          it.
        </p>
      )}
      {problem && <FailurePanel title="Not saved" code={problem.code} detail={problem.detail} />}
      {exported && <Status tone="matches">{`Saved a copy as ${exported}`}</Status>}
      <div className="actions">
        <button type="button" className="button primary" disabled={busy || waiting || !checked?.id} onClick={() => void save()}>
          {replaces ? 'Save changes' : 'Save view'}
        </button>
        <button type="button" className="button" disabled={waiting || !checked?.id} onClick={() => void send()}>
          Save a copy as a file...
        </button>
        <button type="button" className="button" aria-expanded={showText} onClick={() => setShowText(!showText)}>
          {showText ? 'Hide YAML' : 'Show YAML'}
        </button>
      </div>
      {showText && checked && (
        <div className="yaml">
          <CopyButton small disabled={waiting} text={checked.text} label="Copy" />
          {/* Long, so the keyboard needs to be able to scroll it. */}
          {/* eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex */}
          <pre tabIndex={0} role="region" aria-label="The view as YAML">
            {checked.text}
          </pre>
        </div>
      )}
    </>
  )
}
