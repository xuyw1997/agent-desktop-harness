# Local VMware bridge

This development-only helper controls the fixed local `Windows 11 x64` VMware
Workstation VM. It is not packaged or shipped with ADH.

The bridge reads exactly these Windows Generic Credential targets at runtime:

- `VMware Encrypted VM: <fixed Windows 11 x64.vmx path>`
- `ADH VMware Guest: Windows 11 x64`
- `ADH GitHub: xuyw1997/agent-desktop-harness`

It never prints credentials or writes them to repository files. VMware `vmrun`
requires passwords as process arguments, so the values are transiently visible
in the child process command line to sufficiently privileged local processes.

Commands:

```text
adh-vmware-bridge check
adh-vmware-bridge status
adh-vmware-bridge start-clean
adh-vmware-bridge start-current
adh-vmware-bridge finish-reset
adh-vmware-bridge private-release-gate
adh-vmware-bridge capture <repository-local-output>
adh-vmware-bridge exec <repository-local.ps1>
adh-vmware-bridge exec-interactive <repository-local.ps1>
```

Both exec commands accept only a `.ps1` file beneath this repository. `exec`
runs without an interactive user session; `exec-interactive` targets the logged
in desktop and fails when that user is not logged in. Guest output is copied
through temporary files, printed, and then deleted from host and guest.
`start-clean` and both exec commands wait for VMware Tools to report `running`
before they return or execute guest code.

The fixed clean baseline is `clean-user-win11-logged-in`. It restores an
already logged-in Windows desktop; `start-clean` supports both powered-on
memory snapshots and powered-off snapshots.

`private-release-gate` reads the repository-scoped GitHub token only from the
fixed host Credential Manager target. For each run, the guest creates an
ephemeral RSA key whose private material is DPAPI-protected for the interactive
guest user. The host passes only RSA ciphertext to the guest; the token is
decrypted in guest process memory, exposed to the gate through its process
environment, and then cleared. The ephemeral key file is deleted after the
run, and the token is never stored in the VM snapshot or passed as an argument.

`start-current` cold-starts the VM from its current disk state without
reverting a snapshot. It is intended for recovery and inspection when a saved
memory checkpoint cannot be restored.
