# Build vs buy

Need: flag private-to-public promotion, from a diff, for five languages, with no build.

| Tool | Flags private->public? | Build/toolchain | Evidence |
|---|---|---|---|
| [cargo-semver-checks](https://github.com/obi1kenobi/cargo-semver-checks) | No lint found. None of the 280 `.ron` names in [`src/lints`](https://github.com/obi1kenobi/cargo-semver-checks/tree/main/src/lints) describes it (name filter only; queries not read) | Needs rustdoc JSON | [README](https://github.com/obi1kenobi/cargo-semver-checks) via search |
| [apidiff / gorelease](https://github.com/golang/exp/tree/master/apidiff) | Not as such: a newly exported name is a *compatible* "added" ([apidiff.go](https://github.com/golang/exp/blob/master/apidiff/apidiff.go), line 219) | Type-checked Go packages (inferred from its design, not run) | source |
| [griffe check](https://mkdocstrings.github.io/griffe/checking/) | No: the member loop walks old members and skips non-public ones ([diff.py](https://github.com/mkdocstrings/griffe/blob/main/packages/griffelib/src/griffe/_internal/diff.py), `_member_incompatibilities`) | Static; compares git refs | source read |
| [API Extractor](https://api-extractor.com/pages/setup/invoking/) | Only as a changed `.api.md` report; it cannot say the name was private before ([report](https://api-extractor.com/pages/overview/demo_api_report/)) | Needs `tsc` to emit `.d.ts` first | docs |

Not researched: JavaScript-only tools, other Python/Go tools. No tool was installed or run.

## Recommendation: build
- None of the four was found to detect the promotion as a distinct review item; semver tools treat new public
  surface as compatible.
- None covers all five languages, and three of the four need a toolchain or build, which breaks
  the diff-only, no-config, no-new-dependency requirements.
- The increment is small: the extractors, baseline lookup and finding format already exist in
  `src/api_compat/`.
