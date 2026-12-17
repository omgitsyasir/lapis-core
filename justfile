# Every recipe delegates to scripts/dev.ps1 (PowerShell 7) so the two entry points can't drift.
set windows-shell := ["pwsh", "-NoLogo", "-NoProfile", "-Command"]

dev := "pwsh -NoLogo -NoProfile -ExecutionPolicy Bypass -File scripts/dev.ps1"

default: verify

# fmt check + clippy + test for one crate
check-crate name:
    {{dev}} check-crate {{name}}

# full workspace fmt + clippy + tests
verify:
    {{dev}} verify

# compare docs/reference/ with the public surface (blocking; also part of verify)
docs-check:
    {{dev}} docs-check

# cargo deny check licenses
deny:
    {{dev}} deny

# release build
build:
    {{dev}} build

# set the workspace version
bump version:
    {{dev}} bump {{version}}

# verify, then git push
push:
    {{dev}} push

# checks, then commit from .lapis/change.json
ship:
    {{dev}} ship

# ship, then push the current branch
ship-push:
    {{dev}} ship-push

# validate change.json, branch and audit gate only
ship-dry:
    {{dev}} ship-dry

# empty the .lapis/ flow files
reset-flow:
    {{dev}} reset-flow

# copy the worker handoff prompt
prompt-worker:
    {{dev}} prompt-worker

# copy the auditor handoff prompt
prompt-audit:
    {{dev}} prompt-audit

# release beta|stable <semver> [-DryRun]
release channel version *flags:
    {{dev}} release {{channel}} {{version}} {{flags}}
