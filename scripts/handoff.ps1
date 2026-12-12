#!/usr/bin/env pwsh
# Prints (and copies) the prompt that hands the current plan to a worker or auditor.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('worker', 'audit')][string]$Role
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'flow-common.ps1')

$plan = Read-FlowJson 'plan.json'
$id = "$($plan.id)".Trim()
if (-not $id) { throw '.lapis/plan.json has no id. Write a plan first (Fast Track needs no handoff).' }

$check = "$($plan.check_cmd)".Trim()
$checks = if ($check) { "``$check`` and ``just verify``" } else { '`just verify`' }

$prompt = if ($Role -eq 'worker') {
    @"
You are the WORKER for plan '$id': $($plan.goal)
1. Read CLAUDE.md and .lapis/plan.json ONLY before starting.
2. Implement its steps. Touch only the crates and files it lists; if that is not enough, stop and say why.
3. Make $checks pass.
4. Fill .lapis/change.json (type, scope, summary <= 72 chars, body), then stop. Do not commit or push.
"@
}
else {
    @"
You are the AUDITOR for plan '$id': $($plan.goal)
1. Read CLAUDE.md, .lapis/plan.json, and the diff (``git diff HEAD``, plus untracked files from ``git status``).
2. Verify: every acceptance criterion; zero unwrap()/expect() in library code; edge cases; only the listed crates/files changed and crate boundaries hold.
3. Write .lapis/audit.json: {"plan_id": "$id", "verdict": "pass" or "fail", "notes": [concrete findings]}.
4. Stop. Do not edit code, commit or push.
"@
}

Write-Output $prompt

if (Get-Command Set-Clipboard -ErrorAction SilentlyContinue) {
    try { Set-Clipboard -Value $prompt } catch { Write-Verbose "Clipboard unavailable: $_" }
}
