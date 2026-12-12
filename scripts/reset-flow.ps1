#!/usr/bin/env pwsh
# Restores the empty flow files in .lapis/ from the templates and clears .lapis/checks/.
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$Flow = Join-Path (Split-Path -Parent $PSScriptRoot) '.lapis'
$Checks = Join-Path $Flow 'checks'

foreach ($name in 'plan.json', 'audit.json', 'change.json') {
    Copy-Item -LiteralPath (Join-Path $Flow "templates/$name") -Destination (Join-Path $Flow $name) -Force
}

New-Item -ItemType Directory -Path $Checks -Force | Out-Null
Get-ChildItem -LiteralPath $Checks -Force | Remove-Item -Recurse -Force

Write-Host 'Flow reset: .lapis/ holds empty plan, audit and change files.'
