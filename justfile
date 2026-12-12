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

# release build
build:
    {{dev}} build

# set the workspace version
bump version:
    {{dev}} bump {{version}}

# verify, then git push
push:
    {{dev}} push
