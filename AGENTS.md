# Repository instructions

## Optional maintainer overlay

- If `.adh-maintainer/AGENTS.md` exists, read it after this file for local
  maintainer infrastructure and environment-specific instructions.
- The overlay is intentionally absent from public clones and must never be
  required for ordinary builds, tests, packaging, or contributions.

## ADH skill development boundary

- The installed ADH skill is an end-user artifact for agents that execute
  desktop workflows. It is not an instruction source for developing or testing
  this repository, and repository-development tasks must not load or follow the
  installed skill merely because they concern ADH internals.
- The canonical skill source in this repository is `skills/adh`. Edit that
  source only when the requested change affects the shipped agent workflow; do
  not edit an installed copy under a user profile.
- Skill source changes take effect for executing agents only after the Windows
  `refresh` script installs the updated artifact and the agent host reloads it.
- For ADH implementation work, use repository code, tests, design/reference
  documents, and development wrappers as the authoritative instructions.

## Windows native execution

- This project involves Rust compilation, Windows native processes, UIA,
  named pipes, and interactive desktop tests.
- If a sandboxed command fails with `Access denied`, `Permission denied`,
  `EPERM`, `os error 5`, missing GUI/UIA results, or invisible child processes,
  retry the same command outside the sandbox before changing code or tooling.
- A `link.exe` `LNK1104` error does not by itself prove a security-product
  block. Check for a running process holding the target executable, retry with
  the same `native/windows/target` directory, and use Cargo `-j 1` when needed
  to reduce transient linker contention. Do not use `cargo clean` or switch to
  an unrelated target directory merely to hide the underlying failure.
