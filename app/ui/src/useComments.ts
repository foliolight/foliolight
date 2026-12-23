// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useCallback, useMemo, useState } from 'react'
import { asProblem, call, type Problem } from './api'
import type { CommentsAnswer, Draft, ReviewComment } from './comment-model'
import type { Status } from './types'
import { useAnswer } from './useAnswer'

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
  const { value, problem } = useAnswer<CommentsAnswer>('comments', readable && session !== null ? { session, again } : null)
  // The answer for the last file stays until the next one comes.
  const mine = readable ? value : null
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
      session: readable ? session : null,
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
    }),
    [drafts, key, mine, move, problem, readable, refusals, reload, session, setDraft, setMoving, setRefused],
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
