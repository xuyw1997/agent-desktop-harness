# Lastest RPA Playground example

This example contains the Robot Framework workflows used to complete all 18
scenarios in the public [Lastest RPA Playground](https://lastest.cloud/playground):

- [Easy](easy/task.robot): 4 tasks covering forms, buttons, checkboxes/radios, and login flows.
- [Medium](medium/task.robot): 10 tasks covering selects, dynamic content, dialogs,
  waits, multiple windows, infinite scrolling, and file transfer.
- [Hard](hard/task.robot): 4 tasks covering drag-and-drop, iframes, Shadow DOM, and
  tricky selectors.

## Verified run evidence

<table>
  <tr>
    <td width="50%"><a href="evidence/file-upload-download-complete.png"><img src="evidence/file-upload-download-complete.png" alt="Unedited completion screenshot for file upload and download: 5 of 5 objectives"></a></td>
    <td width="50%"><a href="evidence/windows-tabs-complete.png"><img src="evidence/windows-tabs-complete.png" alt="Unedited completion screenshot for windows and tabs: 4 of 4 objectives"></a></td>
  </tr>
  <tr>
    <td align="center">File upload &amp; download — 5/5</td>
    <td align="center">Windows &amp; tabs — 4/4</td>
  </tr>
  <tr>
    <td colspan="2"><a href="evidence/drag-and-drop-complete.png"><img src="evidence/drag-and-drop-complete.png" alt="Unedited completion screenshot for the hard drag-and-drop challenge: 4 of 4 objectives"></a></td>
  </tr>
  <tr>
    <td colspan="2" align="center">Drag &amp; drop (Hard) — 4/4</td>
  </tr>
</table>

These are unedited completion screenshots from the real ADH runs. They are kept
with the executable examples instead of being used as promotional README artwork.

The workflows use `adh.robot.library.ADHLibrary`; they do not import Selenium,
Playwright, or a browser extension. Chrome must be installed, and the desktop must
remain interactive and unlocked.

From the repository root, validate and run one task at a time:

```powershell
adh rpa validate .\examples\rpa\lastest-playground\hard `
  --task "Complete Drag And Drop"

adh rpa run .\examples\rpa\lastest-playground\hard `
  --task "Complete Drag And Drop" `
  --output-root "$env:TEMP\adh-example-output"
```

Omit `--task` to run every task in one difficulty directory. The examples were
last verified against the live site on August 6, 2026; selectors may require
maintenance if the challenge UI changes.
