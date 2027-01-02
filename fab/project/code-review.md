# Code Review

<!-- Optional review policy consumed by the validation sub-agent during review.
     Projects opt in by creating this file. All sections are independently optional.
     Delete or leave empty any section that doesn't apply to your project.

     This file guides the REVIEWING agent (critic). For the WRITING agent (author),
     see code-quality.md. Different cognitive modes, different concerns. -->

## Severity Definitions

<!-- Set project severity definitions within the kit's must-fix floor. -->

- **Must-fix** requires a basis under the kit-fixed floor in `_review.md` § Findings & Verdict. Declare any additional project must-fix classes under `## Project-Specific Review Rules`.
- **Should-fix**: Code quality issues, pattern inconsistencies — addressed when clear and low-effort
- **Nice-to-have**: Style suggestions, minor improvements — may be skipped

## Review Scope

<!-- What the review sub-agent inspects. Adjust to exclude generated code,
     vendor directories, or other paths that shouldn't be reviewed. -->

- Changed files only (files touched during apply)
- Skip generated code and vendor directories
- Skip binary files and assets

## False Positive Policy

<!-- How to suppress or override findings the reviewer flags incorrectly.
     Use inline comments in source code to mark intentional deviations. -->

- Inline `<!-- review-ignore: {reason} -->` in markdown files
- Inline `// review-ignore: {reason}` or `# review-ignore: {reason}` in code files
- Suppressed findings are noted in the review report but not counted as failures

## Rework Budget

<!-- Applies to the autonomous loop. See `_pipeline.md` § Auto-Rework Loop
     for the fixed escalation rule. -->

- Max cycles: 3

## Parsimony Pass

<!-- Single project-level knob for the review-stage parsimony pass.
     Threshold values (100 net added lines) and the change-type skip list
     (docs, chore, ci) are hard-coded in the kit and NOT configurable here. -->

- Enabled: true

## Project-Specific Review Rules

- **Must-fix**: Any `unsafe` code in `crates/*`, or any new dependency in `crates/gmux-proto` / `crates/gmux-bench-workload`
- **Must-fix**: Any backward-incompatible Wire Protocol v1 (`HMXP`) change, unnegotiated capability-gated opcode, or incompatible mutation of `fixtures/v1/*.hmx`
- **Must-fix**: Any violation of single-owner interactive input/resize fencing, `(terminal_id, incarnation)` validation, or honest `restorable` manifest boot behavior
- **Must-fix**: Any CLI command/flag/output change that leaves `docs/site/skill.md`, `help-dump`, callers, examples, tests, or release guidance out of sync
- **Must-fix**: Any standalone update/install change that could mutate or break Grid's pinned `gmux` + `gmuxd` binary pair
- **Must-fix**: Any HexoKit, tmux, or browser runtime dependency introduced into `crates/*` or `bench/`
