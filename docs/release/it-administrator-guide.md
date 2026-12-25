# IT Administrator Guide

Status: Draft. Windows allowlisting examples have not been tested. This guide is for Windows; the Mac disk image is not covered.

## What it is

Foliolight is a portable viewer for security package files. It has two programs: `foliolight.exe` (the window) and `foliolight-cli.exe` (for scripts). It needs no installer, service, scheduled task, registry entry, or administrator rights.

It reads the files in folders the user chooses. It never changes, moves, or deletes them. It runs no code from a file or a view pack.

## Network

There is no telemetry. The only connection Foliolight opens is the update check, which is off until the user says yes. It reads one small file, at most once a day unless the user asks (once each start where it cannot save its settings), and downloads nothing else:

- Address: `https://github.com/foliolight/foliolight/releases/latest/download/latest.json`. GitHub sends it on to `release-assets.githubusercontent.com`, and may change that name.
- It sends the version of Foliolight as the user agent, and nothing else about the user or the files.
- It uses the proxy, the certificates and the TLS of Windows. A proxy script (PAC) is not read; name the proxy in `network.proxy`.
- To rule it out, lock `updates.check: false` in the policy. The user is then not asked, and `foliolight-cli doctor` says that the network is not used.

The window is drawn by Microsoft's WebView2 runtime, which follows its own settings and your organization's policy for it. Foliolight gives its pages no network access.

A library on a network share, or in a folder that a sync client keeps, is read through Windows like any other folder.

## What it writes

| Where | What | When |
| --- | --- | --- |
| `%APPDATA%\Foliolight\` | `config.yaml`, `trust.yaml`, `pins.yaml`, `schemas\` (own views), `packs\` | As the user changes settings |
| `%APPDATA%\Foliolight\` | `updates.json`, what the last update check found | When the check runs |
| `%LOCALAPPDATA%\Foliolight\webview\` | The WebView2 user data folder | While the window is used |
| A library folder | `.foliolight-comments.yaml` | Only when the user adds a comment there |
| Where the user chooses | Exports (XLSX or CSV), saved attachments | On request, through a Save dialog |

`library add`, `csp scaffold`, `pack install`, and `trust add` in the command line write what their names say.

**Portable mode:** create an empty file named `foliolight.portable` next to the programs. Everything in the first two rows then goes to a `data\` folder beside them. If that folder cannot be written, as on read-only media, settings last only until Foliolight closes, and the WebView2 folder is made under `%TEMP%\Foliolight-webview`.

## Requirements

- Windows 10, Windows 11, or Windows Server. Only Windows 11 on ARM, in a virtual machine, has been tried.
- The Microsoft Edge WebView2 runtime. Windows 11 includes it. Windows Server 2019 and 2022 do not by default. Without it, Foliolight shows a message and closes.

## Policy

An administrator can lock settings with a file named `foliolight-policy.yaml`, in `%ProgramData%\Foliolight\` or next to the programs. No Group Policy template or registry key is needed. The [configuration specification](../specs/app-config.md#5-admin-policy) lists the keys. For example:

```yaml
apiVersion: foliolight/policy/v1
kind: Policy
locked:
  links.launch.unknownTypes: block
  export.enabled: false
trust:
  allowUserKeys: false
  allowUnsignedPacks: false
```

Locked settings show as "Managed by your organization." Run `foliolight-cli doctor` on a test computer to see which policy file is used, what it locks, and anything in it that could not be read.

## Opening attachments

Foliolight can hand an attachment or a linked file to its default application after asking the user. Programs, scripts, shortcuts, disk images, and similar types are never opened, and no setting or policy can change that. Other types that are not on the allowed list are asked about every time, or refused with `links.launch.unknownTypes: block`.

## Allowlisting

The programs are not code signed, so a publisher rule cannot be written. SmartScreen may warn on first start, and Smart App Control blocks unsigned programs.

Use hash rules, and update them with every release. For AppLocker, in PowerShell (not tested):

```powershell
Get-AppLockerFileInformation -Path C:\Tools\Foliolight\*.exe |
  New-AppLockerPolicy -RuleType Hash -User Everyone -Xml
```

Merge the rules into your existing policy. For Windows Defender Application Control, add hash rules for both programs to a supplemental policy.

## Checking a download

A release comes with `SHA256SUMS`. The project has no release key yet, so there is no minisign signature over it, and the last two of these wait for one.

- `Get-FileHash -Algorithm SHA256 <zip>`, and compare with `SHA256SUMS`.
- `minisign -Vm SHA256SUMS -P <published key>`.
- Or, with a copy of Foliolight you already trust: `foliolight-cli update verify <zip> --key <release.pub>`. Without a key it compares the hash only, says so, and exits with 4.

A hash list from the same place as the download does not show who made either one.

## Updating and removing

To update, close Foliolight and replace the program files. Keep `data\` and `foliolight.portable` in portable mode.

To remove it, delete the folder with the programs, then `%APPDATA%\Foliolight` and `%LOCALAPPDATA%\Foliolight`. Comment files stay in the library folders until someone deletes them.
