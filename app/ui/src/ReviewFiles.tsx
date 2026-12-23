// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useCallback, useEffect, useId, useRef, useState, type Ref } from 'react'
import { asProblem, call, type Problem } from './api'
import { FailurePanel, Status, type Tone } from './parts'
import { Differences } from './ViewChoice'
import type { Pending, ReviewRow, ReviewState, ReviewView } from './review-types'

const STATUS: Record<ReviewRow['status'], { tone: Tone; word: string }> = {
  matches: { tone: 'matches', word: 'Matches' },
  'looks-like': { tone: 'lookslike', word: 'Looks like' },
  'not-recognized': { tone: 'neutral', word: 'Not recognized' },
  skipped: { tone: 'cloud', word: 'Skipped' },
}

const files = (n: number) => `${n.toLocaleString()} ${n === 1 ? 'file' : 'files'}`

/** The quiet notice that leads to the review. */
export function PendingNotice(props: { pending: Pending | null; onReview: () => void }) {
  const systems = props.pending?.systems ?? []
  const fresh = systems.filter((s) => s.newSystem).length
  const found =
    fresh > 1
      ? `${fresh.toLocaleString()} new systems found. Review their files`
      : fresh === 1
        ? 'New system found. Review its files'
        : 'New folder found. Review its files'
  return (
    <>
      {/* In the page before there is anything to say, so it is announced. */}
      <p className="sr-only" role="status">
        {systems.length > 0 ? found : ''}
      </p>
      {systems.length > 0 && (
        <button type="button" className="button small pending-notice" onClick={props.onReview}>
          {found}
        </button>
      )}
    </>
  )
}

function explanation(row: ReviewRow): string | null {
  switch (row.reason) {
    case 'rules-only':
      return 'The rules of this view fit, but there is no published format to compare the files with.'
    case 'unreadable':
      return 'These files could not be read to the end.'
    case 'too-large':
      return 'Larger than the size limit, so not checked.'
    case 'cloud-only':
      return 'Stored in the cloud and not downloaded. Checked when opened.'
    default:
      return null
  }
}

const option = (v: ReviewView) => (
  <option key={v.id} value={v.id}>
    {v.name}
  </option>
)

function Choose(props: {
  ref: Ref<HTMLSelectElement>
  label: string
  fitting: ReviewView[]
  all: ReviewView[]
  value: string
  onChange: (view: string) => void
}) {
  const id = useId()
  const fits = new Set(props.fitting.map((v) => v.id))
  return (
    <div className="view-choice">
      <label htmlFor={id}>{props.label}</label>
      <select id={id} ref={props.ref} value={props.value} onChange={(event) => props.onChange(event.target.value)}>
        {props.value === '' && <option value="">Choose a view</option>}
        {props.fitting.length > 0 && <optgroup label="Made for this kind of file">{props.fitting.map(option)}</optgroup>}
        <optgroup label={props.fitting.length > 0 ? 'Other views' : 'Views'}>
          {props.all.filter((v) => !fits.has(v.id)).map(option)}
        </optgroup>
      </select>
    </div>
  )
}

function Row(props: {
  row: ReviewRow
  all: ReviewView[]
  heading: 'h2' | 'h3'
  busy: boolean
  onDecide: (view: string | null) => void
  onOpen: (path: string) => void
  onBuild: (path: string) => void
}) {
  const { row, busy } = props
  const Heading = props.heading
  const [view, setView] = useState(row.views[0]?.id ?? '')
  const [changing, setChanging] = useState(false)
  const select = useRef<HTMLSelectElement>(null)
  useEffect(() => {
    if (changing) select.current?.focus()
  }, [changing])
  const { tone, word } = STATUS[row.status]
  const folder = row.folder || 'Files in the system folder'
  const where = `${row.names[0] ?? ''} in ${folder}, ${row.systemName}, ${word.toLowerCase()}`
  const more = row.count - row.names.length
  const tied = row.status === 'looks-like' && row.views.length > 1
  const choosing = changing || tied
  const why = explanation(row)
  return (
    <li className="review-row">
      <Status tone={tone}>{word}</Status>
      <div className="review-what">
        <Heading>{folder}</Heading>
        <p className="quiet">
          {row.names.join(', ')}
          {more > 0 && ` and ${more.toLocaleString()} more`}
        </p>
      </div>
      <div className="review-view">
        {row.views[0] && !choosing && !row.decided && <p>{row.views[0].name}</p>}
        {why && <p className="quiet">{why}</p>}
        {row.status === 'looks-like' && row.recognition && (
          <>
            {row.recognition.formats.length > 1 && (
              <p>{`It fits more than one format: ${row.recognition.formats.map((f) => f.name).join(', ')}.`}</p>
            )}
            <Differences recognition={row.recognition} />
          </>
        )}
        {row.decided && (
          <p>{row.decided.use ? `Using ${row.decided.use.name}` : 'Skipped. No view chosen.'}</p>
        )}
        {!row.decided && row.status === 'matches' && <p className="quiet">Included in Confirm.</p>}
        {!row.decided && row.status !== 'skipped' && (
          <>
            {choosing && (
              <Choose
                ref={select}
                label="View"
                fitting={row.views}
                all={props.all}
                value={view}
                onChange={setView}
              />
            )}
            <div className="actions">
              {(choosing || row.status === 'looks-like') && (
                <button
                  type="button"
                  className="button small"
                  aria-label={`Use this view for ${where}`}
                  disabled={busy || view === ''}
                  onClick={() => props.onDecide(view)}
                >
                  Use this view
                </button>
              )}
              {!choosing && (
                <button
                  type="button"
                  className="button small"
                  aria-label={`${row.views[0] ? 'Change view' : 'Choose a view'} for ${where}`}
                  onClick={() => setChanging(true)}
                >
                  {row.views[0] ? 'Change view' : 'Choose a view'}
                </button>
              )}
              {row.status !== 'matches' && (
                <button
                  type="button"
                  className="button small"
                  aria-label={`Open a file from ${where}`}
                  onClick={() => props.onOpen(row.path)}
                >
                  Open a file
                </button>
              )}
              {row.status !== 'matches' && row.reason !== 'unreadable' && (
                <button
                  type="button"
                  className="button small"
                  aria-label={`Build a view from ${where}`}
                  onClick={() => props.onBuild(row.path)}
                >
                  Build a view
                </button>
              )}
              <button
                type="button"
                className="button small"
                aria-label={`Skip ${where}`}
                disabled={busy}
                onClick={() => props.onDecide(null)}
              >
                Skip
              </button>
            </div>
          </>
        )}
      </div>
    </li>
  )
}

/** Check the files of new systems, and confirm their views once. */
export function ReviewFiles(props: {
  library: string
  libraryName: string
  /** A review already under way, or `null` to start one. */
  job: number | null
  onJob: (job: number) => void
  onChanged: () => void
  /** Leave the review to come back to it. */
  onClose: () => void
  /** Leave a review with nothing left to decide. */
  onDone: () => void
  onOpen: (path: string) => void
  onBuild: (path: string) => void
}) {
  const { library, onJob, onChanged } = props
  const [state, setState] = useState<ReviewState | null>(null)
  const [problem, setProblem] = useState<Problem | null>(null)
  const [round, setRound] = useState({ job: props.job, ask: 0 })
  const heading = useRef<HTMLHeadingElement>(null)

  useEffect(() => heading.current?.focus(), [])

  // The button just used may be gone, which would leave the keyboard nowhere.
  const root = useRef<HTMLDivElement>(null)
  const acted = useRef(false)
  useEffect(() => {
    if (!acted.current || !state || state.running) return
    acted.current = false
    if (document.activeElement && document.activeElement !== document.body) return
    const next =
      root.current?.querySelector<HTMLElement>('.review-row button') ??
      root.current?.querySelector<HTMLElement>('.review-head .button.primary')
    ;(next ?? heading.current)?.focus()
  }, [state])

  useEffect(() => {
    let stopped = false
    let timer: number | undefined
    const follow = async (job: number) => {
      const found = await call<ReviewState>('reviewStatus', { job })
      if (stopped) return
      setState(found)
      if (found.running) timer = window.setTimeout(() => run(job), 200)
    }
    const run = async (job: number | null) => {
      try {
        if (job === null) {
          const started = await call<{ job: number }>('reviewStart', { library })
          if (stopped) return
          onJob(started.job)
          setRound({ job: started.job, ask: 0 })
        } else await follow(job)
      } catch (error) {
        if (stopped) return
        const found = asProblem(error)
        // Another review took its place, so check again.
        if (found.code === 'no-review') setRound((r) => ({ job: null, ask: r.ask + 1 }))
        else setProblem(found)
      }
    }
    void run(round.job)
    return () => {
      stopped = true
      window.clearTimeout(timer)
    }
  }, [library, onJob, round])

  const act = useCallback(
    async (command: string, args: object = {}) => {
      try {
        setProblem(null)
        await call(command, { job: round.job, ...args })
        acted.current = true
        setRound((r) => ({ ...r, ask: r.ask + 1 }))
        onChanged()
        return true
      } catch (error) {
        setProblem(asProblem(error))
        return false
      }
    },
    [onChanged, round.job],
  )
  const startAgain = () => {
    setState(null)
    setProblem(null)
    setRound((r) => ({ job: null, ask: r.ask + 1 }))
  }

  // Matches first, then what needs a decision. Folder order within each.
  const order = Object.keys(STATUS)
  const rows = (state?.rows ?? []).toSorted((a, b) => order.indexOf(a.status) - order.indexOf(b.status))
  const systems = [...new Map(rows.map((r) => [r.system, r.systemName]))]
  const several = systems.length > 1
  const running = !state || state.running
  const stopped =
    !!state && !state.running && state.cancelled && (state.total === 0 || state.checked < state.total)
  const open = rows.filter((r) => !r.decided && r.status !== 'skipped')
  const green = open.filter((r) => r.status === 'matches').reduce((sum, r) => sum + r.count, 0)
  const count = (status: ReviewRow['status']) =>
    rows.filter((r) => r.status === status).reduce((sum, r) => sum + r.count, 0)
  const quarter = state && state.total > 0 ? Math.floor((state.checked / state.total) * 4) * 25 : 0

  return (
    <div className="review" ref={root}>
      <header className="review-head">
        <h1 tabIndex={-1} ref={heading}>
          {systems.length === 1 ? `Review files for ${systems[0]?.[1] ?? ''}` : `Review files in ${props.libraryName}`}
        </h1>
        <p className="sr-only" role="status">
          {running ? `${quarter} percent of the files checked` : `${files(state.checked)} checked`}
        </p>
        {rows.length > 0 && (
          <ul className="review-counts">
            {(Object.keys(STATUS) as ReviewRow['status'][])
              .filter((status) => count(status) > 0)
              .map((status) => (
                <li key={status}>
                  <Status tone={STATUS[status].tone}>{`${STATUS[status].word}: ${files(count(status))}`}</Status>
                </li>
              ))}
          </ul>
        )}
        {state?.running && (
          <div className="progress">
            <progress aria-label="Checking files" max={Math.max(1, state.total)} value={state.checked} />
            <span>
              {state.total > 0
                ? `Checking files: ${state.checked.toLocaleString()} of ${state.total.toLocaleString()}`
                : 'Looking for files'}
            </span>
            <button type="button" className="button small" onClick={() => void act('reviewCancel')}>
              Cancel
            </button>
          </div>
        )}
        {stopped && (
          <p>
            {state.total > 0
              ? `Stopped after ${state.checked.toLocaleString()} of ${files(state.total)}. `
              : 'Stopped before any file was checked. '}
            <button type="button" className="button small" onClick={startAgain}>
              Start again
            </button>
          </p>
        )}
        {state && state.left > 0 && (
          <p className="quiet">{`${files(state.left)} more were not checked. Each is checked when you open it.`}</p>
        )}
        <div className="actions">
          {green > 0 && (
            <button
              type="button"
              className="button primary"
              disabled={running}
              onClick={() => void act('reviewConfirm')}
            >
              {`Confirm ${green === 1 ? '1 matching file' : `${green.toLocaleString()} matching files`}`}
            </button>
          )}
          {open.length > 0 && (
            <button type="button" className="button" disabled={running} onClick={() => void act('reviewSkip')}>
              Skip the rest
            </button>
          )}
          {!running && open.length === 0 && (
            <button
              type="button"
              className="button primary"
              onClick={() => void act('reviewSkip').then((done) => done && props.onDone())}
            >
              Done
            </button>
          )}
          {(running || open.length > 0) && (
            <button type="button" className="button" onClick={props.onClose}>
              Open library now
            </button>
          )}
        </div>
      </header>
      {problem && <FailurePanel title="Cannot review files" code={problem.code} detail={problem.detail} />}
      {!running && rows.length === 0 && !state.cancelled && <p>There is nothing new to review.</p>}
      {systems.map(([system, name]) => (
        <section key={system} aria-label={name}>
          {several && <h2>{name}</h2>}
          <ul className="review-rows">
            {rows
              .filter((r) => r.system === system)
              .map((row) => (
                <Row
                  key={`${state?.job}-${row.id}`}
                  row={row}
                  all={state?.views ?? []}
                  heading={several ? 'h3' : 'h2'}
                  busy={running}
                  onDecide={(view) => void act('reviewDecide', { row: row.id, view })}
                  onOpen={props.onOpen}
                  onBuild={props.onBuild}
                />
              ))}
          </ul>
        </section>
      ))}
      <p className="quiet">Choices are saved in Foliolight settings. Nothing is written in your library.</p>
    </div>
  )
}
