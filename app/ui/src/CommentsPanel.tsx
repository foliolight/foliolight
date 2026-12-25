// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useId, useRef, useState } from 'react'
import { asProblem, call, type Problem } from './api'
import { CommentForm } from './CommentForm'
import {
  STATUSES,
  apart,
  group,
  inScope,
  isWithin,
  severityName,
  statusName,
  type CommentStatus,
  type ReviewComment,
  type Scope,
  type Spot,
} from './comment-model'
import { SaveDialog, Choice, type SaveAnswer } from './ExportDialog'
import { DownloadSimpleIcon, PlusIcon } from './icons'
import { Markdown } from './Markdown'
import { Dialog, FailurePanel, Notice, Status } from './parts'
import { ask } from './useAnswer'
import type { CommentsState } from './useComments'
import { count, dayOf, failureText } from './words'

/** Longest comment shown without asking for the rest. */
const LONG = 600

/** Who can read comments. Said before the first one, and in Help. */
export function WhoCanRead() {
  return (
    <ul>
      <li>
        Comments are saved next to the package files, in a file called <code>.foliolight-comments.yaml</code>.
      </li>
      <li>Anyone who can read the folder can read the comments.</li>
      <li>
        If the folder is copied, zipped or sent to someone, the comments go with it. That includes sending it
        back to the provider.
      </li>
      <li>If the folder is synced, for example with OneDrive, the comments are synced too.</li>
      <li>To share comments on purpose, use Export in the comments panel.</li>
    </ul>
  )
}

export function FirstNotice(props: { synced: boolean; onContinue: () => void; onClose: () => void }) {
  return (
    <Dialog
      title="Before your first comment here"
      onClose={props.onClose}
      footer={
        <>
          <button type="button" className="button" onClick={props.onClose}>
            Cancel
          </button>
          <button type="button" className="button primary" onClick={props.onContinue}>
            Continue
          </button>
        </>
      }
    >
      {props.synced && (
        <Status tone="warning">
          This folder looks like one that OneDrive or SharePoint syncs. Everyone it is shared with will get the
          comments.
        </Status>
      )}
      <WhoCanRead />
    </Dialog>
  )
}

function Reason({ code }: { code: string }) {
  const { what, next } = failureText(code)
  return (
    <>
      <p>{what}</p>
      <p>{next}</p>
      <p>Comments that are already there are shown, but cannot be changed.</p>
    </>
  )
}

function ExportComments(props: { session: number; mixed: boolean; loose: boolean; excerpts: boolean; onClose: () => void }) {
  const [format, setFormat] = useState<'md' | 'csv' | 'json'>('md')
  const [scope, setScope] = useState<'folder' | 'system' | 'library'>('folder')
  const [open, setOpen] = useState(false)
  const [excerpts, setExcerpts] = useState(props.excerpts)
  const start = () =>
    ask<SaveAnswer>('commentExport', {
      session: props.session,
      format,
      scope,
      excerpts,
      status: open ? ['open'] : [],
    })
  return (
    <SaveDialog title="Export comments" unit="comment" start={start} onClose={props.onClose}>
      <Choice
        legend="Format"
        name="comment-format"
        value={format}
        options={[
          ['md', 'Text to read (.md)'],
          ['csv', 'Table for Excel (.csv)'],
          ['json', 'For other programs (.json)'],
        ]}
        onChange={setFormat}
      />
      {!props.loose && (
        <Choice
          legend="Comments from"
          name="comment-scope"
          value={scope}
          options={[
            ['folder', props.mixed ? 'All files in this folder' : 'All versions of this document'],
            ['system', 'This system'],
            ['library', 'The whole library'],
          ]}
          onChange={setScope}
        />
      )}
      <fieldset>
        <legend>Include</legend>
        <label>
          <input type="checkbox" checked={open} onChange={(event) => setOpen(event.target.checked)} />
          Only open comments
        </label>
        <label>
          <input type="checkbox" checked={excerpts} onChange={(event) => setExcerpts(event.target.checked)} />
          What the document said, as an excerpt
        </label>
      </fieldset>
      <Status tone="info">
        Comments can hold package data. Store and share them the way you would the package itself.
      </Status>
    </SaveDialog>
  )
}

function Comment(props: {
  comment: ReviewComment
  /** Null when nothing can be changed. */
  act: ((command: string, more?: object) => void) | null
  busy: boolean
  onGo: () => void
  onEdit: () => void
  onMove: () => void
  onDelete: () => void
}) {
  const { comment, act, busy } = props
  const id = useId()
  const [all, setAll] = useState(false)
  const last = comment.seenIn.at(-1)
  const long = comment.text.length > LONG
  const differs = comment.excerpt === null ? null : apart(comment.excerpt, comment.now ?? '')
  const resolved = comment.status === 'resolved'
  const about = (what: string) => `${what}: ${comment.title}`
  const small = (label: string, run: () => void, disabled = busy) => (
    <button type="button" className="button small" aria-label={about(label)} disabled={disabled} onClick={run}>
      {label}
    </button>
  )
  return (
    <li>
      <article className="comment" aria-labelledby={id}>
        <h4 id={id}>{comment.title}</h4>
        <p className="comment-facts">
          <span className="fact">{statusName(comment.status)}</span>
          {comment.severity && <span className="fact">{`${severityName(comment.severity)} severity`}</span>}
          <span className="quiet">{[comment.author, dayOf(comment.created)].filter(Boolean).join(', ')}</span>
        </p>
        <Markdown text={long && !all ? `${comment.text.slice(0, LONG)}…` : comment.text} />
        {long && (
          <button type="button" className="button small" onClick={() => setAll((a) => !a)}>
            {all ? 'Show less' : 'Show all of it'}
          </button>
        )}
        {comment.tags.length > 0 && <p className="quiet">{`Tags: ${comment.tags.join(', ')}`}</p>}
        {comment.state === 'relocated' && <Status tone="info">The same content is at another place now.</Status>}
        {comment.state === 'changed' && (
          <>
            <Status tone="warning">
              {`The content changed since this comment${last ? `, last checked in ${last.file}` : ''}.`}
            </Status>
            {comment.excerpt !== null && !differs ? (
              <p className="quiet">What changed comes after the first 300 characters.</p>
            ) : (
              <dl className="then-now">
                <dt>Then</dt>
                <dd>{differs?.before ?? 'Not kept'}</dd>
                <dt>Now</dt>
                <dd>{(differs?.after ?? comment.now) || 'Empty'}</dd>
              </dl>
            )}
          </>
        )}
        {comment.state === 'orphaned' && (
          <>
            <Status tone="warning">
              {`This is not in the open version${last ? `. Last seen in ${last.file}` : ''}.`}
            </Status>
            {comment.excerpt && (
              <dl className="then-now">
                <dt>Then</dt>
                <dd>{comment.excerpt}</dd>
              </dl>
            )}
          </>
        )}
        {comment.state === 'unread' && (
          <Status tone="warning">The file could not be read far enough to find this place.</Status>
        )}
        <div className="actions">
          {comment.address && small('Go to', props.onGo, false)}
          {act && comment.state === 'changed' && small('Still applies', () => act('commentConfirm'))}
          {act &&
            small(resolved ? 'Reopen' : 'Resolve', () =>
              act('commentEdit', {
                text: comment.text,
                severity: comment.severity,
                tags: comment.tags,
                status: resolved ? 'open' : 'resolved',
              }),
            )}
          {act && small('Edit', props.onEdit)}
          {act && comment.state === 'orphaned' && small('Attach elsewhere…', props.onMove)}
          {act && small('Delete…', props.onDelete)}
        </div>
      </article>
    </li>
  )
}

export function CommentsPanel(props: {
  state: CommentsState
  spot: Spot | null
  author: string
  authorLocked: boolean
  /** Whether words of the document are kept with comments. */
  excerpts: boolean
  loose: boolean
  /** A record was chosen, and where it is is still being read. */
  placing: boolean
  /** Below a record in the large window. */
  large?: boolean
  /** Begin a comment, on the whole document or on what is selected. */
  onStart: (whole: boolean) => void
  onGo: (address: string) => void
  onSetting: (name: string, value: unknown) => Promise<void>
}) {
  const { state, spot, placing, large = false } = props
  const { session, answer, draft, moving, refused } = state
  const { filter: status, setFilter: setStatus, setScope } = state
  // With nothing selected there is no record to list the comments of.
  const scope = state.scope === 'record' && !spot && !placing ? 'all' : state.scope
  const [exporting, setExporting] = useState(false)
  const [deleting, setDeleting] = useState<ReviewComment | null>(null)
  const [problem, setProblem] = useState<Problem | null>(null)
  const [busy, setBusy] = useState(false)
  const [said, setSaid] = useState('')
  const addButton = useRef<HTMLButtonElement>(null)
  const wasDraft = useRef(false)
  useEffect(() => {
    // The form is gone, so go on from where it was opened.
    if (!draft && wasDraft.current) addButton.current?.focus()
    // Saying the same again is only heard when it was silent in between.
    if (draft && !wasDraft.current) setSaid('')
    wasDraft.current = !!draft
  }, [draft])

  if (state.problem) {
    return (
      <div className="details">
        <FailurePanel title="Cannot show comments" code={state.problem.code} detail={state.problem.detail} />
      </div>
    )
  }
  if (!answer || session === null) return <p className="empty-note">Reading...</p>

  const act = async (comment: ReviewComment, command: string, more: object, words: string) => {
    setBusy(true)
    setProblem(null)
    setSaid('')
    try {
      await call(command, { session, id: comment.id, updated: comment.updated, ...more })
      setSaid(words)
      state.setMoving(null)
      addButton.current?.focus()
    } catch (error) {
      setProblem(asProblem(error))
    }
    setBusy(false)
    state.reload()
  }
  const closed = answer.problem ?? refused
  const start = () => props.onStart(scope === 'document')
  const thing = placing || spot?.view ? 'record' : 'item'
  const scoped = inScope(answer.comments, spot, scope)
  const found = group(scoped, spot, status)
  const listed = found.here.length + found.file.length + found.lost.length
  const scopes: [Scope, string][] = [
    ...(spot || placing ? [['record', `This ${thing}`] as [Scope, string]] : []),
    ['document', 'Whole document'],
    ['all', 'All'],
  ]
  // The numbers are of what would be listed, so they follow the status too.
  const wanted = answer.comments.filter((c) => status === 'all' || c.status === status)
  const list = (title: string, comments: ReviewComment[]) =>
    comments.length > 0 && (
      <section>
        <h3>{title}</h3>
        <ul className="comments">
          {comments.map((comment) => (
            <Comment
              key={comment.id}
              comment={comment}
              busy={busy || !!draft}
              act={closed ? null : (command, more = {}) => void act(comment, command, more, 'The comment was changed.')}
              onGo={() => props.onGo(comment.address)}
              onEdit={() =>
                state.setDraft({
                  id: comment.id,
                  updated: comment.updated,
                  spot: comment.wholeFile ? null : { address: comment.address, title: comment.title, view: null },
                  text: comment.text,
                  status: comment.status,
                  severity: comment.severity,
                  tags: comment.tags.join(', '),
                  problem: null,
                })
              }
              onMove={() => {
                state.setMoving(comment)
                // Selecting its new place does not change the list.
                setScope('all')
                setSaid('Select a row in the outline or in a table, then attach the comment there.')
              }}
              onDelete={() => setDeleting(comment)}
            />
          ))}
        </ul>
      </section>
    )
  return (
    <div className="details comments-panel">
      {closed && (
        <Notice
          tone="warning"
          title={answer.problem ? 'The comments here cannot be used' : 'Comments are turned off for this folder'}
          actions={
            refused &&
            !answer.problem && (
              <button type="button" className="button small" onClick={start}>
                Try again
              </button>
            )
          }
        >
          <Reason code={closed.code} />
        </Notice>
      )}
      {draft ? (
        <CommentForm
          key={draft.id ?? 'new'}
          state={state}
          draft={draft}
          spot={spot}
          author={props.author}
          authorLocked={props.authorLocked}
          onSetting={props.onSetting}
          onSaved={(saved) => {
            setSaid('The comment was saved.')
            // A new one is listed, whatever it is about and whatever its status.
            if (saved.id !== null) return
            if (status !== saved.status) setStatus('all')
            if (scope === 'all') return
            if (!saved.spot) setScope('document')
            else setScope(spot && isWithin(saved.spot.address, spot.address) ? 'record' : 'all')
          }}
        />
      ) : (
        <div className="actions">
          {!closed && (
            <button ref={addButton} type="button" className="button primary" onClick={start}>
              <PlusIcon aria-hidden />
              Add comment
            </button>
          )}
          {!large && (answer.exists || !props.loose) && (
            <button type="button" className="button" onClick={() => setExporting(true)}>
              <DownloadSimpleIcon aria-hidden />
              Export…
            </button>
          )}
        </div>
      )}
      {moving && (
        <Notice
          tone="info"
          title={`Attach the comment on ${moving.title} elsewhere`}
          actions={
            <>
              {spot && (
                <button
                  type="button"
                  className="button primary"
                  disabled={busy}
                  onClick={() =>
                    void act(moving, 'commentMove', { address: spot.address, view: spot.view }, 'The comment was attached.')
                  }
                >
                  Attach here
                </button>
              )}
              <button
                type="button"
                className="button"
                disabled={busy}
                onClick={() => void act(moving, 'commentMove', { address: null }, 'The comment was attached.')}
              >
                Attach to the whole document
              </button>
              <button type="button" className="button" onClick={() => state.setMoving(null)}>
                Cancel
              </button>
            </>
          }
        >
          <p>{spot ? `Selected now: ${spot.title}` : 'Select a row in the outline or in a table.'}</p>
          {spot && (
            <p>{large ? 'For another place, close this window and select it.' : 'For another place, select it first.'}</p>
          )}
        </Notice>
      )}
      {problem && <FailurePanel title="The comment was not changed" code={problem.code} detail={problem.detail} />}
      {(answer.comments.length > 0 || !closed) && (
        <div className="comment-filters">
          <div className="scope" role="group" aria-label="Show comments on">
            {scopes.map(([id, name]) => (
              <button
                key={id}
                type="button"
                className="button small"
                aria-pressed={scope === id}
                onClick={() => setScope(id)}
              >
                {id === 'record' && placing
                  ? name
                  : `${name} (${inScope(wanted, spot, id).length.toLocaleString()})`}
              </button>
            ))}
          </div>
          <label className="comment-filter">
            <span>Status</span>
            <select
              aria-label="Show comments that are"
              value={status}
              onChange={(event) => setStatus(event.target.value as CommentStatus | 'all')}
            >
              <option value="all">Any</option>
              {STATUSES.map(([id, name]) => (
                <option key={id} value={id}>
                  {name}
                </option>
              ))}
            </select>
          </label>
        </div>
      )}
      {list(`On ${spot?.title ?? 'this item'}`, found.here)}
      {list(
        scope === 'document' ? 'On the whole document' : found.here.length > 0 ? 'Elsewhere in this file' : 'In this file',
        found.file,
      )}
      {list('Not found in this version', found.lost)}
      {listed === 0 && !answer.problem && !draft && (
        <p className={large ? 'quiet' : 'empty-note'}>
          {scope === 'record' && placing
            ? 'Reading...'
            : scoped.length > 0
              ? 'No comments with this status.'
              : scope === 'record'
                ? `No comments on this ${thing} yet.`
                : scope === 'document'
                  ? 'No comments on the whole document yet.'
                  : 'No comments yet.'}
        </p>
      )}
      {!large && answer.others > 0 && (
        <p className="quiet">{`${count(answer.others, 'comment')} in this folder ${answer.others === 1 ? 'is' : 'are'} about other files.`}</p>
      )}
      <p className="quiet">
        {`Comments are kept in the folder ${answer.folder ?? 'of this file'}, in ${answer.file}. Anyone who can read the folder can read them.`}
      </p>
      <p className="sr-only" role="status">
        {said}
      </p>
      {exporting && (
        <ExportComments
          excerpts={props.excerpts}
          session={session}
          mixed={answer.mixed}
          loose={props.loose}
          onClose={() => setExporting(false)}
        />
      )}
      {deleting && (
        <Dialog
          title="Delete this comment?"
          onClose={() => setDeleting(null)}
          footer={
            <>
              <button type="button" className="button" onClick={() => setDeleting(null)}>
                Keep it
              </button>
              <button
                type="button"
                className="button"
                onClick={() => {
                  setDeleting(null)
                  void act(deleting, 'commentDelete', {}, 'The comment was deleted.')
                }}
              >
                Delete
              </button>
            </>
          }
        >
          <p>{`The comment on ${deleting.title} is removed for everyone who uses this folder. This cannot be undone.`}</p>
        </Dialog>
      )}
    </div>
  )
}
