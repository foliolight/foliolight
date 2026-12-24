// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useRef, useState } from 'react'
import { asProblem, call } from './api'
import { SEVERITIES, STATUSES, splitTags, type CommentStatus, type Draft, type Severity, type Spot } from './comment-model'
import { FailurePanel, Notice } from './parts'
import type { CommentsState } from './useComments'

/** Writing a comment, or changing one. */
export function CommentForm(props: {
  state: CommentsState
  draft: Draft
  spot: Spot | null
  author: string
  authorLocked: boolean
  onSetting: (name: string, value: unknown) => Promise<void>
  /** With what was saved. Its id is null when it is a new comment. */
  onSaved: (saved: Draft) => void
}) {
  const { state, draft, spot, authorLocked } = props
  const { session } = state
  const [saving, setSaving] = useState(false)
  // Asked for only while there is no name yet.
  const [askName] = useState(!props.author && !authorLocked)
  const name = draft.name ?? ''
  const text = useRef<HTMLTextAreaElement>(null)
  useEffect(() => text.current?.focus(), [])
  const change = (to: Partial<Draft>) => state.setDraft({ ...draft, ...to })
  const isNew = draft.id === null
  const theirs = draft.problem?.code === 'comment-changed' && state.comments.find((c) => c.id === draft.id)

  const save = async (as: Draft) => {
    if (saving || !as.text.trim()) return
    setSaving(true)
    const words = { text: as.text, status: as.status, severity: as.severity, tags: splitTags(as.tags) }
    try {
      if (name.trim()) {
        await props.onSetting('comments.author', name.trim())
      }
      if (as.id === null) {
        await call('commentAdd', { session, address: as.spot?.address ?? null, view: as.spot?.view ?? null, ...words })
      } else {
        await call('commentEdit', { session, id: as.id, updated: as.updated, ...words })
      }
      state.setDraft(null)
      props.onSaved(as)
    } catch (error) {
      state.setDraft({ ...as, problem: asProblem(error) })
      setSaving(false)
    }
    state.reload()
  }
  const other = spot && spot.address !== draft.spot?.address ? spot : null
  return (
    <form
      className="comment-form"
      aria-label={isNew ? 'New comment' : 'Change comment'}
      onSubmit={(event) => {
        event.preventDefault()
        void save(draft)
      }}
    >
      <h3>{isNew ? 'New comment' : `Comment on ${draft.spot?.title ?? 'the whole document'}`}</h3>
      {theirs ? (
        <Notice
          tone="warning"
          title="Someone else changed this comment"
          actions={
            <>
              <button
                type="button"
                className="button"
                onClick={() => void save({ ...draft, updated: theirs.updated, problem: null })}
              >
                Keep mine
              </button>
              <button type="button" className="button" onClick={() => state.setDraft(null)}>
                Keep theirs
              </button>
            </>
          }
        >
          <p>Yours is below. Theirs says:</p>
          <blockquote>{theirs.text}</blockquote>
        </Notice>
      ) : (
        draft.problem && (
          <FailurePanel
            title="The comment was not saved"
            code={draft.problem.code}
            detail={draft.problem.detail}
            actions={
              draft.problem.code === 'comment-gone' && (
                <button type="button" className="button" onClick={() => void save({ ...draft, id: null, problem: null })}>
                  Save it as a new comment
                </button>
              )
            }
          />
        )
      )}
      {isNew && (
        <fieldset>
          <legend>About</legend>
          {draft.spot && (
            <label>
              <input type="radio" name="about" checked readOnly />
              <span>{draft.spot.title}</span>
            </label>
          )}
          {other && (
            <label>
              <input type="radio" name="about" checked={false} onChange={() => change({ spot: other })} />
              <span>{`${other.title} (selected now)`}</span>
            </label>
          )}
          <label>
            <input
              type="radio"
              name="about"
              checked={draft.spot === null}
              onChange={() => change({ spot: null })}
            />
            <span>The whole document</span>
          </label>
        </fieldset>
      )}
      <label>
        <span>Comment</span>
        <textarea
          ref={text}
          rows={5}
          maxLength={20_000}
          value={draft.text}
          onChange={(event) => change({ text: event.target.value })}
          onKeyDown={(event) => {
            if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) void save(draft)
          }}
        />
      </label>
      <div className="comment-choices">
        <label htmlFor="comment-status">Status</label>
        <select
          id="comment-status"
          value={draft.status}
          onChange={(event) => change({ status: event.target.value as CommentStatus })}
        >
          {STATUSES.map(([id, label]) => (
            <option key={id} value={id}>
              {label}
            </option>
          ))}
        </select>
        <label htmlFor="comment-severity">Severity</label>
        <select
          id="comment-severity"
          value={draft.severity ?? ''}
          onChange={(event) => change({ severity: (event.target.value || null) as Severity | null })}
        >
          <option value="">Not set</option>
          {SEVERITIES.map(([id, label]) => (
            <option key={id} value={id}>
              {label}
            </option>
          ))}
        </select>
        <label htmlFor="comment-tags">Tags</label>
        <input
          id="comment-tags"
          placeholder="Separated by commas"
          value={draft.tags}
          onChange={(event) => change({ tags: event.target.value })}
        />
        {askName && isNew && (
          <>
            <label htmlFor="comment-name">Your name</label>
            <input
              id="comment-name"
              maxLength={100}
              placeholder="Shown with your comments"
              value={name}
              onChange={(event) => change({ name: event.target.value })}
            />
          </>
        )}
      </div>
      <div className="actions">
        <button type="submit" className="button primary" disabled={saving || !draft.text.trim()}>
          Save comment
        </button>
        <button type="button" className="button" onClick={() => state.setDraft(null)}>
          {draft.text.trim() && isNew ? 'Discard' : 'Cancel'}
        </button>
      </div>
    </form>
  )
}
