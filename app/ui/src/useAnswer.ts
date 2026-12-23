// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useState } from 'react'
import { asProblem, call, type Problem } from './api'

export interface Answer<T> {
  /** The newest answer. It stays while the next one is on its way. */
  value: T | null
  /** Records read so far, while they are still being read. */
  read: number | null
  problem: Problem | null
  /** The value belongs to an earlier question. */
  old: boolean
}

type Waiting = { waiting?: boolean; read?: number }

/** Ask, and ask again until the records have been read. */
export async function ask<T>(
  command: string,
  args: object,
  onWait: (read: number) => void = () => undefined,
  stopped: () => boolean = () => false,
): Promise<T> {
  for (;;) {
    const answer = await call<T & Waiting>(command, args)
    if (!answer?.waiting || stopped()) return answer
    onWait(answer.read ?? 0)
  }
}

const NOTHING = { value: null, read: null, problem: null, old: true }

/**
 * Ask whenever the question changes. Only the newest answer is used. An answer
 * about another `subject` is never given, not even while the next one is on
 * its way.
 */
export function useAnswer<T>(command: string, args: object | null, subject: unknown = null): Answer<T> {
  const question = args && JSON.stringify(args)
  const [answer, setAnswer] = useState<Answer<T> & { subject: unknown }>({ ...NOTHING, old: false, subject })
  useEffect(() => {
    if (!question) return
    let stop = false
    setAnswer((a) => (a.subject === subject ? { ...a, old: true, problem: null } : { ...NOTHING, subject }))
    const onWait = (read: number) => {
      if (!stop) setAnswer((a) => ({ ...a, read }))
    }
    ask<T>(command, JSON.parse(question) as object, onWait, () => stop)
      .then((value) => {
        if (!stop) setAnswer({ value, read: null, problem: null, old: false, subject })
      })
      .catch((error) => {
        if (!stop) setAnswer({ value: null, read: null, problem: asProblem(error), old: false, subject })
      })
    return () => {
      stop = true
    }
  }, [command, question, subject])
  return answer.subject === subject ? answer : NOTHING
}
