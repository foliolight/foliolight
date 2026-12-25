// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { invoke } from '@tauri-apps/api/core'

/** Why a request failed. `words.ts` turns the code into a sentence. */
export class Problem extends Error {
  code: string
  detail: string
  line: number | undefined

  constructor(from: { code?: string; detail?: string; line?: number }) {
    super(from.code ?? 'internal')
    this.code = from.code ?? 'internal'
    this.detail = from.detail ?? ''
    this.line = from.line
  }
}

export function asProblem(error: unknown): Problem {
  if (error instanceof Problem) return error
  if (typeof error === 'object' && error !== null && 'code' in error) {
    return new Problem(error as { code: string })
  }
  return new Problem({ code: 'internal', detail: String(error) })
}

async function send(command: string, args: object): Promise<unknown> {
  // Only the build for browser tests has this branch.
  if (import.meta.env.MODE === 'bridge') {
    const response = await fetch(`/call/${command}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(args),
    })
    const answer: unknown = await response.json()
    if (!response.ok) throw answer
    return answer
  }
  return invoke('call', { command, args })
}

/** Ask the application for something. Throws a `Problem`. */
export async function call<T>(command: string, args: object = {}): Promise<T> {
  try {
    return (await send(command, args)) as T
  } catch (error) {
    throw asProblem(error)
  }
}
