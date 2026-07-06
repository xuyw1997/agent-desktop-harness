# macOS TCC Repair Runbook

Purpose: make `adh grant --repair` predictable without pretending ADH can silently bypass macOS TCC.

## User Promise

`adh grant --repair` may:

- reset Accessibility and ScreenCapture TCC records for the current ADH bundle id
- open the correct System Settings page
- print exact reset commands with `--dry-run --json`
- re-run permission probes

`adh grant --repair` must not:

- silently reset TCC without an explicit `--repair` command
- silently modify `/Applications`
- ask users to grant Terminal, node, npm, python, or shell permissions
- hide code-signing or bundle-id drift
- mark the system ready without functional screenshot and Accessibility probes

## Stable Identity

Release identity:

```text
CFBundleIdentifier: dev.adh.agent
CFBundleDisplayName: ADH
CFBundleExecutable: adh
Stable paths:
  /Applications/ADH.app
  ~/Applications/ADH.app
```

Dev identity:

```text
CFBundleIdentifier: dev.adh.agent.dev
CFBundleDisplayName: ADH Dev
```

Dev and release builds must not share the same display name or bundle id.

## Repair Checks

### 1. Locate App Copies

Search:

```text
/Applications/ADH.app
~/Applications/ADH.app
$(npm root -g)/@adhq/adh/dist/darwin/*/ADH.app
$(brew --prefix)/Caskroom/adh/*/ADH.app
```

Report:

```json
{
  "copies": [
    {
      "path": "/Applications/ADH.app",
      "bundle_id": "dev.adh.agent",
      "display_name": "ADH",
      "version": "0.1.0",
      "stable": true,
      "recommended": true
    }
  ]
}
```

### 2. Detect Wrong Authorization Targets

Warn if likely wrong targets have TCC grants while `ADH.app` does not:

```text
Terminal.app
iTerm.app
Visual Studio Code.app
node
npm
python
osascript
```

The user-facing message should say:

```text
ADH needs permissions on ADH.app, not on your terminal or Node runtime.
```

### 3. Explicit TCC Repair

Preview the exact repair actions:

```bash
adh grant --repair --dry-run --json
```

Reset stale TCC rows for the current ADH bundle id and reopen Settings:

```bash
adh grant --repair
```

Equivalent reset commands for the release bundle id:

```bash
tccutil reset Accessibility dev.adh.agent
tccutil reset ScreenCapture dev.adh.agent
```

### 4. Verify App Identity

Run:

```bash
scripts/release/check-macos-app-identity.sh /Applications/ADH.app
```

Equivalent runtime checks:

- bundle id equals `dev.adh.agent`
- display name equals `ADH`
- executable equals `adh`
- executable exists and is executable
- version fields match `package.json` unless `ADH_EXPECTED_VERSION` overrides the expected value
- release builds are Developer ID signed and notarized

### 5. Probe Permissions

Use runtime APIs from inside `ADH.app`:

```text
Accessibility:
  AXIsProcessTrustedWithOptions(prompt=false)

Screen Recording:
  CGPreflightScreenCaptureAccess()
```

Then run functional probes:

```text
Accessibility probe:
  read frontmost app
  enumerate at least one window
  read role/title/bounds

Screen probe:
  capture a small target or target window
  assert image buffer is non-empty
  assert width/height/scale are present
```

## Repair Actions

### Missing Stable App

If npm package contains `dist/darwin/<arch>/ADH.app`:

```text
copy to ~/Applications/ADH.app
launch that stable copy
```

If Homebrew Cask is installed:

```text
recommend brew reinstall --cask adh-dev/tap/adh
```

### Multiple App Copies

Preferred order:

1. `/Applications/ADH.app`
2. `~/Applications/ADH.app`
3. npm packaged app, only as bootstrap source
4. Homebrew Caskroom app, only as install source

Do not silently delete old copies. Print paths and recommendation.

### Stale or Wrong TCC Entries

Print commands, do not run automatically:

```bash
tccutil reset Accessibility dev.adh.agent
tccutil reset ScreenCapture dev.adh.agent
```

If dev build is involved:

```bash
tccutil reset Accessibility dev.adh.agent.dev
tccutil reset ScreenCapture dev.adh.agent.dev
```

### Screen Recording Requires Restart

If Screen Recording was just granted:

```text
terminate ADH.app agent
relaunch through LaunchServices
rerun CGPreflightScreenCaptureAccess()
rerun screenshot probe
```

## `adh grant --repair --json`

Recommended JSON shape:

```json
{
  "platform": "macos",
  "stable_app": {
    "path": "/Applications/ADH.app",
    "bundle_id": "dev.adh.agent",
    "identity_ok": true,
    "recommended": true
  },
  "permissions": {
    "accessibility": {
      "granted": false,
      "probe": "not_run"
    },
    "screen_recording": {
      "granted": true,
      "probe": "passed"
    }
  },
  "wrong_targets": ["Terminal.app"],
  "actions": [
    {
      "kind": "open_settings",
      "target": "accessibility"
    }
  ],
  "manual_commands": [
    "tccutil reset Accessibility dev.adh.agent"
  ],
  "ready": false
}
```

## Acceptance

`adh grant --repair` is complete only when:

- stable app copy exists
- app identity check passes
- Accessibility runtime check passes
- Screen Recording runtime check passes
- Accessibility functional probe passes
- screenshot functional probe passes
- `adh doctor --json` and `adh grant --status --json` agree
