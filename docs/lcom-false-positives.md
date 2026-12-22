# `lcom` check: known false positives

`lcom` (`src/architecture_checks.rs`) reports a type whose methods split into groups that share no
field and do not call each other (LCOM4 > 1). It is opt-in and Go-only.

## Rust: not applicable

A Rust arm was prototyped on 2026-12-22 and not shipped. It grouped inherent, non-test methods by
shared `self.<field>` accesses and `self.method()` calls, and did not count one-line getters,
setters or builder methods as responsibilities of their own.

| Repo | Prototype findings | True | False |
|---|---|---|---|
| BurntSushi/ripgrep | 1 | 0 | 1 |
| denoland/deno | 16 | 2 | 14 |
| servo/servo | 9 | 0 | 9 |

All 26 were judged from each type's per-method field list. **Judged by the author of the
prototype, so this is not an independent labelling. 24/26 false (92%), Wilson 95% interval
76%-98%.** Before the accessor rule there were 86 findings.

The false positives were Rust's ordinary shapes: newtypes and tuple structs (`ServoUrl`, `Path`),
fieldless types (`TexFormat`, `ProcessEnvGuard`), read and write halves (`FullDuplexResource`,
`MessagePort`), and handle or facade structs (`Env`, `WatcherCommunicator`). The two plausible
findings were deno's LSP `Config` and `LoaderHookRegistry`. `god-class`, which also requires high
complexity and foreign-data access, stays available for Rust.
