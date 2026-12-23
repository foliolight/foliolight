// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useRef, useState, type ReactNode } from 'react'
import { asProblem, call, type Problem } from './api'
import { Dialog, FailurePanel, Status } from './parts'
import type { Settings } from './types'
import { ask } from './useAnswer'
import { count } from './words'

/** What to export: a table with its question, or the numbers of a chart. */
export interface Exported {
  name: string
  /** Filters in words, as shown above the table. */
  filters: string[]
  /** Filters a person added, for the file name. */
  short: string
  order?: string
  rows: number
  section?: string
  question?: object
  chart?: { headings: string[]; rows: (string | number | null)[][] }
}

interface Progress {
  done: boolean
  rows: number
  total: number
  shortened?: number
  unread?: number
  path?: string
}

type Step =
  | { at: 'choose' }
  | { at: 'dialog' }
  | { at: 'ask'; job: number; path: string }
  | { at: 'writing'; job: number; progress: Progress | null }
  | { at: 'done'; job: number; progress: Progress }

/** Most rows on one sheet of a spreadsheet, without the heading. */
const SHEET = 1_048_575

export function Choice<T extends string | boolean>(props: {
  legend: string
  name: string
  value: T
  options: [T, string, string?][]
  onChange: (value: T) => void
}) {
  return (
    <fieldset>
      <legend>{props.legend}</legend>
      {props.options.map(([value, label, hint]) => (
        <label key={String(value)}>
          <input
            type="radio"
            name={props.name}
            checked={props.value === value}
            onChange={() => props.onChange(value)}
          />
          <span>
            {label}
            {hint && <span className="quiet"> {hint}</span>}
          </span>
        </label>
      ))}
    </fieldset>
  )
}

export interface SaveAnswer {
  job?: number
  ask?: string
  path?: string
  cancelled?: boolean
}

/** Choosing where to save, saving, and what came of it. */
export function SaveDialog(props: {
  title: string
  unit: 'row' | 'comment'
  start: () => Promise<SaveAnswer>
  onClose: () => void
  /** What can be chosen before. */
  children: ReactNode
}) {
  const { unit } = props
  const [step, setStep] = useState<Step>({ at: 'choose' })
  const [problem, setProblem] = useState<Problem | null>(null)
  const [cancelled, setCancelled] = useState(false)
  const gone = useRef(false)
  useEffect(() => {
    gone.current = false
    return () => {
      gone.current = true
    }
  }, [])

  const failed = (error: unknown) => {
    if (gone.current) return
    const found = asProblem(error)
    if (found.code === 'cancelled') setCancelled(true)
    else setProblem(found)
    setStep({ at: 'choose' })
  }

  const follow = async (job: number) => {
    setStep({ at: 'writing', job, progress: null })
    while (!gone.current) {
      // Each question waits a moment for the end, so this does not spin.
      const progress = await call<Progress>('exportStatus', { job })
      if (gone.current) return
      setStep({ at: progress.done ? 'done' : 'writing', job, progress })
      if (progress.done) return
    }
  }

  const begin = async () => {
    setProblem(null)
    setCancelled(false)
    setStep({ at: 'dialog' })
    try {
      const answer = await props.start()
      if (gone.current) return
      if (answer.job === undefined) setStep({ at: 'choose' })
      else if (answer.ask) setStep({ at: 'ask', job: answer.job, path: answer.path ?? '' })
      else await follow(answer.job)
    } catch (error) {
      failed(error)
    }
  }

  const anyway = async (job: number) => {
    try {
      await call('exportAnyway', { job })
      await follow(job)
    } catch (error) {
      failed(error)
    }
  }

  const close = () => {
    // Closing the dialog while it writes is the same as Cancel.
    if (step.at === 'writing') void call('exportCancel', { job: step.job }).catch(() => undefined)
    props.onClose()
  }

  let body
  let footer
  if (step.at === 'ask') {
    body = (
      <>
        <Status tone="warning">This folder is part of your package library.</Status>
        <p>
          Saving here mixes exports in with package files and may sync them back to the provider. Save here
          anyway?
        </p>
        <p className="path quiet">{step.path}</p>
      </>
    )
    footer = (
      <>
        <button type="button" className="button" onClick={() => void anyway(step.job)}>
          Save here anyway
        </button>
        <button type="button" className="button primary" onClick={() => void begin()}>
          Choose another folder...
        </button>
      </>
    )
  } else if (step.at === 'writing') {
    const { progress } = step
    body = (
      <div className="progress">
        <label htmlFor="exporting">Saving</label>
        {/* Without a value the bar only says that something is happening. */}
        <progress
          id="exporting"
          max={Math.max(1, progress?.total ?? 1)}
          value={progress?.total === 0 ? undefined : (progress?.rows ?? 0)}
        />
        <span>{progress?.total ? `${progress.rows.toLocaleString()} of ${count(progress.total, unit)}` : ''}</span>
      </div>
    )
    footer = (
      <button
        type="button"
        className="button"
        onClick={() => void call('exportCancel', { job: step.job }).catch(() => undefined)}
      >
        Cancel
      </button>
    )
  } else if (step.at === 'done') {
    const { path, rows, shortened, unread } = step.progress
    body = (
      <>
        <Status tone="matches">{`Saved ${count(rows, unit)}.`}</Status>
        <p className="path">{path}</p>
        {!!shortened && (
          <Status tone="warning">
            {`${count(shortened, 'value')} did not fit in a spreadsheet cell. Each one ends in [truncated].`}
          </Status>
        )}
        {!!unread && (
          <Status tone="warning">
            {`Comments are missing from the export: ${count(unread, 'folder')} or comments files could not be read.`}
          </Status>
        )}
        {problem && <FailurePanel title="Cannot show the folder" code={problem.code} detail={problem.detail} />}
      </>
    )
    footer = (
      <>
        <button
          type="button"
          className="button"
          onClick={() => {
            call('exportReveal', { job: step.job }).catch((error) => setProblem(asProblem(error)))
          }}
        >
          Show in folder
        </button>
        <button type="button" className="button primary" onClick={close}>
          Done
        </button>
      </>
    )
  } else {
    const waiting = step.at === 'dialog'
    body = (
      <>
        {problem && <FailurePanel title="Nothing was saved" code={problem.code} detail={problem.detail} />}
        {cancelled && <Status tone="info">Export cancelled. Nothing was saved.</Status>}
        {props.children}
      </>
    )
    footer = (
      <>
        <button type="button" className="button" onClick={close}>
          Cancel
        </button>
        <button type="button" className="button primary" disabled={waiting} onClick={() => void begin()}>
          Choose where to save...
        </button>
      </>
    )
  }
  // Said by a screen reader as each step comes. The box is always there, so
  // that a change in it is noticed.
  const announced =
    step.at === 'writing'
      ? 'Saving the export.'
      : step.at === 'done'
        ? `Export complete, ${count(step.progress.rows, unit)} written.`
        : ''
  return (
    <Dialog title={props.title} onClose={close} footer={footer}>
      {body}
      <p className="sr-only" role="status">
        {announced}
      </p>
    </Dialog>
  )
}

export function ExportDialog(props: {
  session: number
  view: string
  what: Exported
  settings: Settings['export']
  onClose: () => void
}) {
  const { session, view, what, settings } = props
  const [format, setFormat] = useState(settings.defaultFormat)
  const [raw, setRaw] = useState(settings.defaultValues === 'raw')
  const [allFields, setAllFields] = useState(false)
  const [about, setAbout] = useState(settings.aboutFile)
  const start = () => {
    const { rows: _, ...rest } = what
    return ask<SaveAnswer>('export', { session, view, format, raw, allFields, about, ...rest })
  }
  return (
    <SaveDialog
      title={what.chart ? 'Export chart data' : 'Export'}
      unit="row"
      start={start}
      onClose={props.onClose}
    >
      <p>
        {`${what.name}: ${count(what.rows, 'row')}`}
        {what.filters.length > 0 && <span className="quiet">{`, filtered by ${what.filters.join('; ')}`}</span>}
      </p>
      <Choice
        legend="Format"
        name="format"
        value={format}
        options={[
          ['xlsx', 'Excel (.xlsx)'],
          ['csv', 'CSV (.csv)'],
        ]}
        onChange={setFormat}
      />
      {format === 'csv' && (
        <fieldset>
          <label>
            <input type="checkbox" checked={about} onChange={(event) => setAbout(event.target.checked)} />
            Also save a text file that says where the data came from
          </label>
        </fieldset>
      )}
      {what.section && (
        <>
          <Choice
            legend="Values"
            name="values"
            value={raw}
            options={[
              [false, 'As shown', 'such as High or Not stated'],
              [true, 'As in the file', 'such as high or an empty cell'],
            ]}
            onChange={setRaw}
          />
          <Choice
            legend="Columns"
            name="columns"
            value={allFields}
            options={[
              [false, 'The columns of this table'],
              [true, 'All fields of these records'],
            ]}
            onChange={setAllFields}
          />
        </>
      )}
      {format === 'xlsx' && what.rows > SHEET && (
        <Status tone="info">There are too many rows for one sheet. The rest go on more sheets.</Status>
      )}
      <Status tone="info">
        Exports contain package data. Store and share them the way you would the package itself.
      </Status>
    </SaveDialog>
  )
}
