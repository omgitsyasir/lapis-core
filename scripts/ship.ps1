#!/usr/bin/env pwsh
# Validates .lapis/change.json, the branch and the audit gate, runs all checks, then commits.
[CmdletBinding()]
param(
    [switch]$DryRun,
    [switch]$Push
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'flow-common.ps1')

function Get-CommitMessage {
    $change = Read-FlowJson 'change.json'
    foreach ($field in 'type', 'scope', 'summary', 'body') {
        if ($null -ne $change.$field -and $change.$field -isnot [string]) {
            throw "change.json: '$field' must be a string"
        }
    }

    $types = 'feat', 'fix', 'hotfix', 'refactor', 'chore', 'docs'
    $type = "$($change.type)"
    $scope = "$($change.scope)".Trim()
    $summary = "$($change.summary)".Trim()
    $body = "$($change.body)".Trim()

    if ($type -cnotin $types) { throw "change.json: 'type' must be one of $($types -join ', ') (got '$type')" }
    if ($scope -match '[\r\n()]') { throw "change.json: 'scope' must not contain newlines or parentheses" }
    if (-not $summary) { throw "change.json: 'summary' is required" }
    if ($summary -match '[\r\n]') { throw "change.json: 'summary' must be a single line" }
    if ($summary.Length -gt 72) { throw "change.json: 'summary' is $($summary.Length) chars (max 72)" }
    if ($body -match '(?im)^\s*Co-Authored-By:') { throw "change.json: 'body' must not contain Co-Authored-By trailers" }

    $subject = if ($scope) { "${type}(${scope}): $summary" } else { "${type}: $summary" }
    $text = if ($body) { "$subject`n`n$body" } else { $subject }
    return [pscustomobject]@{ Type = $type; Text = $text }
}

function Assert-Branch {
    param([string]$Type, [string]$Branch)

    if ($Branch -eq 'main') { throw 'Direct commits on main are blocked' }
    if ($Type -eq 'hotfix') {
        if ($Branch -cnotlike 'hotfix/*') { throw "'hotfix' commits require a hotfix/* branch (on '$Branch')" }
    }
    elseif ($Branch -cne 'dev' -and $Branch -cnotlike 'feat/*' -and $Branch -cnotlike 'fix/*') {
        throw "'$Type' commits require dev, feat/* or fix/* (on '$Branch')"
    }
}

# Full Track (plan has an id) needs a passing audit of that plan. Fast Track has no gate.
function Assert-AuditGate {
    param($Plan)

    $id = "$($Plan.id)"
    if ([string]::IsNullOrWhiteSpace($id)) { return 'Fast Track (no plan id): audit gate skipped' }

    $audit = Read-FlowJson 'audit.json'
    if ("$($audit.plan_id)" -cne $id) {
        throw "Audit gate: audit.json plan_id '$($audit.plan_id)' does not match plan '$id'"
    }
    if ("$($audit.verdict)" -cne 'pass') {
        throw "Audit gate: verdict for plan '$id' is '$($audit.verdict)', not 'pass'"
    }
    return "Full Track: plan '$id' passed audit"
}

function Invoke-PlanChecks {
    param($Plan)

    $command = "$($Plan.check_cmd)".Trim()
    if ($command) {
        # Stop on the first failing native command, so 'a; b' cannot hide a failure of 'a'.
        $strict = '$ErrorActionPreference = ''Stop''; $PSNativeCommandUseErrorActionPreference = $true'
        Invoke-Step pwsh @('-NoLogo', '-NoProfile', '-Command', "$strict; $command")
        return
    }

    $checks = Join-Path $Flow 'checks'
    if (-not (Test-Path -LiteralPath $checks)) { return }
    foreach ($script in Get-ChildItem -LiteralPath $checks -File | Sort-Object Name) {
        switch ($script.Extension) {
            '.ps1' { Invoke-Step pwsh @('-NoLogo', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $script.FullName) }
            '.sh' { Invoke-Step bash @($script.FullName.Replace('\', '/')) }
            { $_ -in '.cmd', '.bat' } { Invoke-Step $script.FullName @() }
            default { throw "Unsupported check script: $($script.Name) (use .ps1, .sh, .cmd or .bat)" }
        }
    }
}

Push-Location $Root
try {
    $message = Get-CommitMessage
    $branch = Get-CurrentBranch
    Assert-Branch $message.Type $branch
    $plan = Read-FlowJson 'plan.json'
    Write-Host (Assert-AuditGate $plan)

    $pending = git status --porcelain --untracked-files=all
    if ($LASTEXITCODE -ne 0) { throw 'git status failed' }
    if (-not $pending) { throw 'Nothing to commit' }

    if ($DryRun) {
        Write-Host "Dry run on '$branch'. Files that would be committed:"
        $pending | ForEach-Object { Write-Host "  $_" }
        Write-Host "Planned commit message:`n---`n$($message.Text)`n---"
        return
    }

    Invoke-PlanChecks $plan
    Invoke-Dev @('verify')

    Invoke-Step git @('add', '--all')
    $messageFile = New-TemporaryFile
    try {
        Set-Content -LiteralPath $messageFile -Value $message.Text
        Invoke-Step git @('commit', '--file', $messageFile.FullName)
    }
    finally {
        Remove-Item -LiteralPath $messageFile -Force
    }

    & (Join-Path $PSScriptRoot 'reset-flow.ps1')

    if ($Push) { Invoke-Step git @('push', '--set-upstream', 'origin', $branch) }
}
finally {
    Pop-Location
}
