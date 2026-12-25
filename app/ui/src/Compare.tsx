// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useId, useRef, useState } from 'react'
import { asProblem, call, type Problem } from './api'
import { CircleHalfIcon, MinusIcon, PlusIcon } from './icons'
import { FailurePanel, Notice, Status } from './parts'
import type { Entry, Listing, Place, Status as FileStatus } from './types'
import { useAnswer } from './useAnswer'
import { useSession } from './useSession'
import { NOT_STATED } from './values'
import type { Dataset, ViewAnswer } from './view-types'
import { wordDifferences, type Piece } from './word-diff'

type Outcome = 'different' | 'only-this' | 'only-other'

interface Item {
  outcome: Outcome
  name: string | null
  this: number | null
  other: number | null
}

interface Records {
  same: number
  different: number
  onlyThis: number
  onlyOther: number
  repeated: number
  unnamed: number
  total: number
  items: Item[]
  fitsOther: boolean
}

interface Difference {
  place: string[]
  this: string | null
  other: string | null
  cut: boolean
  how: 'value' | 'written' | 'order'
}

interface Found {
  differences: Difference[]
  more: boolean
  address?: string | null
  fitsOther?: boolean
}

const PAGE = 100
const REST = ''
const ICONS = { different: CircleHalfIcon, 'only-this': PlusIcon, 'only-other': MinusIcon }

const folderOf = (path: string) => path.split('/').slice(0, -1).join('/')
const nameOf = (path: string) => path.split('/').at(-1) ?? path
const count = (n: number, one: string, many: string) => `${n.toLocaleString()} ${n === 1 ? one : many}`

/** The version before this one, or else the one after it. */
function usualOther(documents: Entry[], path: string): Entry | undefined {
  const at = documents.findIndex((d) => d.path === path)
  return documents[at + 1] ?? documents[at - 1]
}

function Marked({ pieces }: { pieces: Piece[] }) {
  // The pieces are made at once and never move.
  // eslint-disable-next-line react/no-array-index-key
  return pieces.map((p, i) => (p.differs ? <mark key={i}>{p.text}</mark> : <span key={i}>{p.text}</span>))
}

function Side({ name, pieces }: { name: string; pieces: Piece[] | null | undefined }) {
  return (
    <div>
      <dt>{name}</dt>
      <dd>
        {!pieces ? (
          <span className="not-stated">{NOT_STATED}</span>
        ) : pieces.every((p) => p.text === '') ? (
          <span className="not-stated">Empty</span>
        ) : (
          <Marked pieces={pieces} />
        )}
      </dd>
    </div>
  )
}

function OneDifference({ found, otherName, level }: { found: Difference; otherName: string; level: 'h3' | 'h4' }) {
  const Heading = level
  const { how } = found
  const [mine, theirs] =
    how === 'value' && found.this !== null && found.other !== null
      ? wordDifferences(found.this, found.other)
      : [found.this, found.other].map((text) => (text === null ? null : [{ text, differs: false }]))
  return (
    <li>
      <Heading>{found.place.join(' / ') || 'The whole record'}</Heading>
      {how === 'written' && (
        <p>The words are the same. How they are written differs, such as formatting or a link.</p>
      )}
      {how === 'order' && <p>The same items are in another order.</p>}
      {how !== 'order' && (
        <dl className="two-sides">
          <Side name="This file" pieces={mine} />
          <Side name={otherName} pieces={theirs} />
        </dl>
      )}
      {found.cut && <p className="quiet">Only the beginning is shown.</p>}
    </li>
  )
}

function DifferenceList({ found, otherName, level }: { found: Found; otherName: string; level: 'h3' | 'h4' }) {
  if (found.differences.length === 0) return <Status tone="matches">No differences found.</Status>
  return (
    <>
      <ul className="difference-list">
        {found.differences.map((d, i) => (
          // The order never changes, so the position is a stable key.
          // eslint-disable-next-line react/no-array-index-key
          <OneDifference key={i} found={d} otherName={otherName} level={level} />
        ))}
      </ul>
      {found.more && <p>There are more differences than shown here.</p>}
    </>
  )
}

const Busy = ({ read }: { read: number | null }) => (
  <p className="empty-note" role="status">
    {read ? `Comparing: ${read.toLocaleString()} records read` : 'Comparing...'}
  </p>
)

interface Question {
  session: number
  other: number
  view?: string
  withoutUuids: boolean
}

function ComparedRecord(props: {
  question: Question & { dataset: string }
  item: Item
  title: string
  otherName: string
  onOutline: (address: string) => void
}) {
  const { item, question, otherName } = props
  const args = { ...question, this: item.this, otherRow: item.other }
  const { value, read, problem } = useAnswer<Found>('compareRecord', args, JSON.stringify(args))
  const address = value?.address
  const area = useRef<HTMLElement>(null)
  // With little room this is below the list, where nobody would see it open.
  useEffect(() => {
    if (value) area.current?.scrollIntoView({ block: 'nearest' })
  }, [value])
  return (
    <section ref={area} className="compare-record" aria-label={props.title}>
      <header>
        <h3>{props.title}</h3>
        {address && (
          <button type="button" className="button small" onClick={() => props.onOutline(address)}>
            Show in outline
          </button>
        )}
      </header>
      {item.outcome === 'only-this' && <p>{`This record is not in ${otherName}.`}</p>}
      {item.outcome === 'only-other' && <p>{`This record is only in ${otherName}.`}</p>}
      {problem && <FailurePanel title="Cannot compare this record" code={problem.code} detail={problem.detail} />}
      {!value && !problem && <Busy read={read} />}
      {value && <DifferenceList found={value} otherName={otherName} level="h4" />}
    </section>
  )
}

const WrongView = ({ otherName }: { otherName: string }) => (
  <Notice tone="warning" title={`This view does not fit ${otherName}`}>
    <p>Most of what is listed here may only mean that the two files are of different kinds.</p>
  </Notice>
)

/** The records of one table that are not the same in both files. */
function ComparedRecords(props: {
  question: Question & { dataset: string }
  otherName: string
  onOutline: (address: string) => void
}) {
  const { question, otherName } = props
  const id = useId()
  const [outcome, setOutcome] = useState<Outcome | null>(null)
  const [search, setSearch] = useState('')
  const [from, setFrom] = useState(0)
  const [chosen, setChosen] = useState<Item | null>(null)
  const answer = useAnswer<Records>('compare', { ...question, outcome, search, from, count: PAGE })
  const { value, problem } = answer
  if (problem) return <FailurePanel title="Cannot compare these files" code={problem.code} detail={problem.detail} />
  if (!value) return <Busy read={answer.read} />
  const all = value.different + value.onlyThis + value.onlyOther
  const filters: [Outcome | null, string, number][] = [
    [null, 'All differences', all],
    ['different', 'Different', value.different],
    ['only-this', 'Only in this file', value.onlyThis],
    ['only-other', `Only in ${otherName}`, value.onlyOther],
  ]
  const words = { different: 'Different', 'only-this': 'Only in this file', 'only-other': `Only in ${otherName}` }
  const title = (item: Item) => item.name ?? `Record ${((item.this ?? item.other ?? 0) + 1).toLocaleString()}`
  const show = (change: () => void) => {
    change()
    setFrom(0)
    setChosen(null)
  }
  return (
    <>
      {!value.fitsOther && <WrongView otherName={otherName} />}
      <p role="status">
        {all === 0
          ? `No differences. ${count(value.same, 'record is', 'records are')} the same in both files.`
          : `${count(all, 'record differs', 'records differ')}. ${count(value.same, 'record is', 'records are')} the same.`}
      </p>
      {value.repeated > 0 && (
        <p className="quiet">
          {`${count(value.repeated, 'record shares its name', 'records share their names')} with another record. These are matched by content and then by order.`}
        </p>
      )}
      {value.unnamed > 0 && (
        <p className="quiet">
          {`${count(value.unnamed, 'record has', 'records have')} no name to match by. These are matched by content, so a changed one is listed once for each file.`}
        </p>
      )}
      {all > 0 && (
        <div className="compare-filters">
          {filters
            .filter(([, , n]) => n > 0)
            .map(([which, label, n]) => (
              <button
                key={label}
                type="button"
                className="button small"
                aria-pressed={outcome === which}
                onClick={() => show(() => setOutcome(which))}
              >
                {`${label}: ${n.toLocaleString()}`}
              </button>
            ))}
          <div className="compare-search">
            <label htmlFor={id}>Search names</label>
            <input id={id} type="search" value={search} onChange={(e) => show(() => setSearch(e.target.value))} />
          </div>
        </div>
      )}
      {all > 0 && value.items.length === 0 && !answer.old && <p>Nothing here has that name.</p>}
      {value.items.length > 0 && (
        <div className="compare-body">
          <div className="compare-list">
            <ul aria-label="Records that differ">
              {value.items.map((item) => {
                const Icon = ICONS[item.outcome]
                return (
                  <li key={`${item.this}-${item.other}`}>
                    <button
                      type="button"
                      aria-current={chosen?.this === item.this && chosen?.other === item.other}
                      onClick={() => setChosen(item)}
                    >
                      <Icon aria-hidden />
                      <span>
                        {title(item)}
                        <small>{words[item.outcome]}</small>
                      </span>
                    </button>
                  </li>
                )
              })}
            </ul>
            {value.total > PAGE && (
              <div className="compare-pages">
                <span>{`${(from + 1).toLocaleString()} to ${(from + value.items.length).toLocaleString()} of ${value.total.toLocaleString()}`}</span>
                <button type="button" className="button small" disabled={from === 0} onClick={() => setFrom(from - PAGE)}>
                  Previous
                </button>
                <button
                  type="button"
                  className="button small"
                  disabled={from + PAGE >= value.total}
                  onClick={() => setFrom(from + PAGE)}
                >
                  Next
                </button>
              </div>
            )}
          </div>
          {chosen ? (
            <ComparedRecord
              question={question}
              item={chosen}
              title={title(chosen)}
              otherName={otherName}
              onOutline={props.onOutline}
            />
          ) : (
            <p className="empty-note">Choose a record to see what differs.</p>
          )}
        </div>
      )}
    </>
  )
}

function ComparedRest({ question, otherName }: { question: Question; otherName: string }) {
  const { value, read, problem } = useAnswer<Found>('compare', question, JSON.stringify(question))
  if (problem) return <FailurePanel title="Cannot compare these files" code={problem.code} detail={problem.detail} />
  if (!value) return <Busy read={read} />
  return (
    <>
      {value.fitsOther === false && <WrongView otherName={otherName} />}
      <DifferenceList found={value} otherName={otherName} level="h3" />
    </>
  )
}

function Compared(props: {
  status: FileStatus
  view: { id: string; datasets: Dataset[] } | null
  other: Place
  otherName: string
  onOutline: (address: string) => void
}) {
  const { view, otherName, status } = props
  const [download, setDownload] = useState(false)
  const [again, setAgain] = useState(0)
  const other = useSession(props.other, download, again)
  const datasets = view?.datasets ?? []
  const [dataset, setDataset] = useState(datasets[0]?.id ?? REST)
  const [withoutUuids, setWithoutUuids] = useState(false)
  const id = useId()
  const { problem } = other
  if (problem?.code === 'cloud-only') {
    return (
      <Notice
        tone="info"
        title={`${otherName} is in the cloud`}
        actions={
          <button type="button" className="button primary" onClick={() => setDownload(true)}>
            Download and compare
          </button>
        }
      >
        <p>It is not on this computer yet. Your sync application will download it.</p>
      </Notice>
    )
  }
  const failure = problem ?? other.status?.failure
  if (failure) {
    return (
      <FailurePanel
        title={`Cannot read all of ${otherName}`}
        code={failure.code}
        detail={failure.detail}
        actions={
          <button type="button" className="button" onClick={() => setAgain((n) => n + 1)}>
            Try again
          </button>
        }
      />
    )
  }
  if (!other.status?.finished) return <Busy read={null} />
  const question: Question = {
    session: status.session,
    other: other.status.session,
    ...(view && { view: view.id }),
    withoutUuids,
  }
  const hasRest = status.format !== 'CSV'
  return (
    <>
      <div className="compare-what">
        {datasets.length > 0 && (
          <div className="view-choice">
            <label htmlFor={id}>What to compare</label>
            <select id={id} value={dataset} onChange={(event) => setDataset(event.target.value)}>
              {datasets.map((d) => (
                <option key={d.id} value={d.id}>
                  {d.label}
                </option>
              ))}
              {hasRest && <option value={REST}>The rest of the file</option>}
            </select>
          </div>
        )}
        <label className="check">
          <input type="checkbox" checked={withoutUuids} onChange={(e) => setWithoutUuids(e.target.checked)} />
          Leave out UUIDs
        </label>
      </div>
      {dataset === REST ? (
        <ComparedRest question={question} otherName={otherName} />
      ) : (
        <ComparedRecords
          key={`${dataset} ${withoutUuids} ${question.other}`}
          question={{ ...question, dataset }}
          otherName={otherName}
          onOutline={props.onOutline}
        />
      )}
    </>
  )
}

/** This file next to another one, usually an older version of it. */
export function Compare(props: {
  place: Place
  status: FileStatus
  view: ViewAnswer | null
  /** The table of a CSV file, for when no view is in use. */
  plain: string | null
  /** Whether it is on screen, not set aside to look at the file. */
  shown: boolean
  onOutline: (address: string) => void
  onClose: () => void
}) {
  const { place, status, view, plain, shown } = props
  const { library, path } = place
  const [documents, setDocuments] = useState<Entry[] | null>(null)
  const [other, setOther] = useState<Place | null>(null)
  const [problem, setProblem] = useState<Problem | null>(null)
  const heading = useRef<HTMLHeadingElement>(null)
  const id = useId()
  useEffect(() => {
    if (shown) heading.current?.focus()
  }, [shown])
  useEffect(() => {
    let stop = false
    call<Listing>('list', { library, path: folderOf(path) })
      .then(({ entries }) => {
        if (stop) return
        const found = entries
          .filter((e) => e.kind === 'document')
          .toSorted((a, b) => (a.version?.rank ?? 1e9) - (b.version?.rank ?? 1e9))
        setDocuments(found)
        const usual = usualOther(found, path)
        setOther((o) => o ?? (usual ? { library, path: usual.path } : null))
      })
      .catch((error) => {
        if (stop) return
        setDocuments([])
        setProblem(asProblem(error))
      })
    return () => {
      stop = true
    }
  }, [library, path])
  const table = useAnswer<ViewAnswer>('view', !view && plain ? { session: status.session, view: plain } : null)
  const used = view ?? table.value
  const waiting = documents === null || (!view && !!plain && !table.value && !table.problem)

  const chooseFile = async () => {
    try {
      const chosen = await call<Place | null>('chooseFile')
      if (!chosen) return
      setProblem(null)
      setOther(chosen)
    } catch (error) {
      setProblem(asProblem(error))
    }
  }
  const others = (documents ?? []).filter((d) => d.path !== path)
  const elsewhere = other && !others.some((d) => other.library === library && d.path === other.path)
  const otherName = other ? nameOf(other.path) : ''
  // Two folders often hold files of the same name.
  const label = otherName === status.name ? 'the other file' : otherName
  return (
    <section className="compare" aria-labelledby={`${id}-title`}>
      <header className="compare-head">
        <h2 id={`${id}-title`} tabIndex={-1} ref={heading}>
          Compare files
        </h2>
        <button type="button" className="button small" onClick={props.onClose}>
          Close comparison
        </button>
      </header>
      <div className="compare-what">
        {(others.length > 0 || other) && (
          <div className="view-choice">
            <label htmlFor={id}>Compare this file with</label>
            <select
              id={id}
              value={elsewhere ? '' : (other?.path ?? '')}
              onChange={(event) => setOther({ library, path: event.target.value })}
            >
              {elsewhere && <option value="">{otherName}</option>}
              {others.map((d) => (
                <option key={d.path} value={d.path}>
                  {d.name}
                </option>
              ))}
            </select>
          </div>
        )}
        <button type="button" className="button small" onClick={() => void chooseFile()}>
          Choose another file...
        </button>
      </div>
      {problem && <FailurePanel title="Cannot find other files" code={problem.code} detail={problem.detail} />}
      {!problem && !waiting && !other && <p>There is no other file in this folder to compare with.</p>}
      {!waiting && other && (
        <Compared
          key={`${other.library} ${other.path} ${used?.about.id}`}
          status={status}
          view={used && { id: used.about.id, datasets: used.datasets }}
          other={other}
          otherName={label}
          onOutline={props.onOutline}
        />
      )}
    </section>
  )
}
