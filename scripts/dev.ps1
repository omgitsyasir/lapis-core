#!/usr/bin/env pwsh
# Single-command developer targets. The justfile delegates here, so both behave the same.
[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [ValidateSet('check', 'check-crate', 'verify', 'docs-check', 'deny', 'build', 'bump', 'push',
        'ship', 'ship-push', 'ship-dry', 'reset-flow', 'prompt-worker', 'prompt-audit', 'release')]
    [string]$Target = 'verify',

    # Crate name for check/check-crate, version for bump, channel for release.
    [Parameter(Position = 1)]
    [string]$Argument,

    # Version for release.
    [Parameter(Position = 2)]
    [string]$Version,

    # Release only: validate without changing anything.
    [switch]$DryRun
)

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot

function Invoke-Step {
    param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string[]]$Arguments)

    Write-Host "> $Exe $($Arguments -join ' ')" -ForegroundColor Cyan
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "'$Exe $($Arguments -join ' ')' failed with exit code $LASTEXITCODE"
    }
}

function Invoke-CheckCrate {
    param([string]$Name)

    if (-not $Name) { throw 'Usage: dev.ps1 check <crate>' }
    Invoke-Step cargo @('fmt', '--package', $Name, '--check')
    Invoke-Step cargo @('clippy', '--package', $Name, '--all-targets', '--', '-D', 'warnings')
    Invoke-Step cargo @('test', '--package', $Name)
}

function Invoke-DocsCheck {
    Invoke-Step cargo @('run', '--quiet', '--package', 'lapis-docs-check', '--', $Root)
}

function Invoke-Deny {
    Invoke-Step cargo @('deny', '--all-features', 'check', 'licenses')
}

function Invoke-Verify {
    Invoke-Step cargo @('fmt', '--all', '--check')
    Invoke-Step cargo @('clippy', '--workspace', '--all-targets', '--', '-D', 'warnings')
    Invoke-Step cargo @('test', '--workspace')
    Invoke-Deny
    # Blocking; already built by the steps above, so it only parses the sources.
    Invoke-DocsCheck
}

function Set-WorkspaceVersion {
    param([string]$Version)

    if ($Version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$') {
        throw "Usage: dev.ps1 bump <major.minor.patch> (got '$Version')"
    }

    $manifest = Join-Path $Root 'Cargo.toml'
    $text = Get-Content -Raw -LiteralPath $manifest
    # Only the version inside [workspace.package]; dependency versions stay as they are.
    $pattern = '(?ms)(^\[workspace\.package\][^\[]*?^version\s*=\s*")[^"]*(")'
    if ($text -notmatch $pattern) { throw 'No version found in [workspace.package]' }

    $updated = [regex]::Replace($text, $pattern, { param($m) $m.Groups[1].Value + $Version + $m.Groups[2].Value })
    Set-Content -LiteralPath $manifest -Value $updated -NoNewline
    Invoke-Step cargo @('update', '--workspace')
    Write-Host "Workspace version is now $Version"
}

Push-Location $Root
try {
    switch ($Target) {
        { $_ -in 'check', 'check-crate' } { Invoke-CheckCrate $Argument }
        'verify' { Invoke-Verify }
        # Also the last step of verify.
        'docs-check' { Invoke-DocsCheck }
        'deny' { Invoke-Deny }
        'build' { Invoke-Step cargo @('build', '--workspace', '--release') }
        'bump' { Set-WorkspaceVersion $Argument }
        'push' {
            Invoke-Verify
            Invoke-Step git @('push')
        }
        'ship' { & "$PSScriptRoot/ship.ps1" }
        'ship-push' { & "$PSScriptRoot/ship.ps1" -Push }
        'ship-dry' { & "$PSScriptRoot/ship.ps1" -DryRun }
        'reset-flow' { & "$PSScriptRoot/reset-flow.ps1" }
        'prompt-worker' { & "$PSScriptRoot/handoff.ps1" -Role worker }
        'prompt-audit' { & "$PSScriptRoot/handoff.ps1" -Role audit }
        'release' { & "$PSScriptRoot/release.ps1" -Channel $Argument -Version $Version -DryRun:$DryRun }
    }
}
catch {
    # One line per failure instead of a PowerShell stack view.
    Write-Host "error: $($_.Exception.Message)" -ForegroundColor Red
    exit 1
}
finally {
    Pop-Location
}
