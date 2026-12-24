// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useCallback, useMemo, useState } from 'react'
import { asProblem, call, type Problem } from './api'
import type { CommentStatus, CommentsAnswer, Draft, ReviewComment, Scope } from './comment-model'
import type { Status } from './types'
import { useAnswer } from './useAnswer'

type Filter = CommentStatus | 'all'

const NONE: ReviewComment[] = []

function put<T>(all: Record<string, T>, key: string, value: T | null): Record<string, T> {
  const kept = Object.fromEntries(Object.entries(all).filter(([k]) => k !== key))
  return value === null ? kept : { ...kept, [key]: value }
}

export interface CommentsState {
  session: number | null
  answer: CommentsAnswer | null
  comments: ReviewComment[]
  problem: Problem | null
  reload: () => void
  /** Why nothing can be written in this folder, once that was tried. */
  refused: Problem | null
  setRefused: (problem: Problem | null) => void
  draft: Draft | null
  setDraft: (draft: Draft | null) => void
  /** The comment that gets a new place. */
  moving: ReviewComment | null
  setMoving: (comment: ReviewComment | null) => void
  /** Which comments are listed. */
  filter: Filter
  setFilter: (filter: Filter) => void
  scope: Scope
  setScope: (scope: Scope) => void
}

/**
 * The comments of the open file. What is being written is kept for each file,
 * so that looking at another one does not lose it.
 */
export function useComments(status: Status | null, file: string | null): CommentsState {
  const session = status?.session ?? null
  const readable = !!status && ['ready', 'damaged', 'partly-read'].includes(status.phase)
  const [again, setAgain] = useState(0)
  const [drafts, setDrafts] = useState<Record<string, Draft>>({})
  const [refusals, setRefusals] = useState<Record<string, Problem>>({})
  const [move, setMove] = useState<{ session: number; comment: ReviewComment } | null>(null)
  const [filtered, setFiltered] = useState<{ session: number; filter: Filter } | null>(null)
  const filter = filtered && filtered.session === session ? filtered.filter : 'all'
  const setFilter = useCallback(
    (to: Filter) => setFiltered(session === null ? null : { session, filter: to }),
    [session],
  )
  const [scoped, setScoped] = useState<{ session: number; scope: Scope } | null>(null)
  const scope = scoped && scoped.session === session ? scoped.scope : 'record'
  const setScope = useCallback(
    (to: Scope) => setScoped(session === null ? null : { session, scope: to }),
    [session],
  )
  const open = readable ? session : null
  const { value: mine, problem } = useAnswer<CommentsAnswer>(
    'comments',
    open === null ? null : { session: open, again },
    open,
  )
  const key = file ?? ''
  const reload = useCallback(() => setAgain((n) => n + 1), [])
  const setDraft = useCallback(
    (draft: Draft | null) =>
      setDrafts((all) => put(all, key, draft)),
    [key],
  )
  const setRefused = useCallback(
    (refused: Problem | null) =>
      setRefusals((all) => put(all, key, refused)),
    [key],
  )
  const setMoving = useCallback(
    (comment: ReviewComment | null) => setMove(comment && session !== null ? { session, comment } : null),
    [session],
  )
  return useMemo(
    () => ({
      session: open,
      answer: mine,
      comments: mine?.comments ?? NONE,
      problem,
      reload,
      refused: refusals[key] ?? null,
      setRefused,
      draft: drafts[key] ?? null,
      setDraft,
      moving: move && move.session === session ? move.comment : null,
      setMoving,
      filter,
      setFilter,
      scope,
      setScope,
    }),
    [
      drafts, filter, key, mine, move, open, problem, refusals, reload, scope, session,
      setDraft, setFilter, setMoving, setRefused, setScope,
    ],
  )
}

/** Try whether comments can be saved in the folder of this file. */
export async function canWrite(session: number): Promise<Problem | null> {
  try {
    await call('commentStart', { session })
    return null
  } catch (error) {
    return asProblem(error)
  }
}
