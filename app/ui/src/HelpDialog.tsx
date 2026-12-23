// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

import { WhoCanRead } from './CommentsPanel'
import { Dialog } from './parts'

const KEYS: [string, string][] = [
  ['Ctrl+O', 'Add a library folder'],
  ['Ctrl+F', 'Find in the open file'],
  ['Ctrl+Shift+F', 'Filter the library'],
  ['Ctrl+G', 'Go to a line'],
  ['Ctrl+Shift+E', 'Export the table or chart you are in'],
  ['Ctrl+Shift+H', 'File identity and hash check'],
  ['Ctrl+Alt+M', 'Comment on what is selected'],
  ['F6, Shift+F6', 'Move between parts of the window'],
  ['Alt+Left, Alt+Right', 'Back and forward'],
  ['Alt+1, Alt+2, Alt+3', 'Document, Outline, Source'],
  ['Arrow keys', 'Move in lists. Right opens, Left closes'],
  ['Shift+F10', 'Actions for a file or folder'],
  ['F5', 'Refresh the library'],
  ['Ctrl+Plus, Ctrl+Minus', 'Zoom'],
  ['Esc', 'Close a panel or dialog'],
]

export function HelpDialog(props: { mac: boolean; onClose: () => void }) {
  return (
    <Dialog
      title="Help"
      onClose={props.onClose}
      footer={
        <button type="button" className="button primary" onClick={props.onClose}>
          Close
        </button>
      }
    >
      <p>
        Foliolight reads files and never changes them. The only file it writes beside them is the one with your
        comments. Choose a file on the left, then read it
        with a view, as an outline, or as source text.
      </p>
      <h3>Keyboard</h3>
      <dl className="keys">
        {KEYS.map(([keys, what]) => (
          <div key={keys} className="pair">
            <dt>
              <kbd>{props.mac ? keys.replaceAll('Ctrl', 'Cmd').replaceAll('Alt', 'Option') : keys}</kbd>
            </dt>
            <dd>{what}</dd>
          </div>
        ))}
      </dl>
      <h3>Who can read comments</h3>
      <WhoCanRead />
    </Dialog>
  )
}
