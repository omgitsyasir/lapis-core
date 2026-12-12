# Helpers shared by the flow scripts. Dot-source it; it does nothing on its own.

$Root = Split-Path -Parent $PSScriptRoot
$Flow = Join-Path $Root '.lapis'

function Read-FlowJson {
    param([Parameter(Mandatory)][string]$Name)

    $path = Join-Path $Flow $Name
    if (-not (Test-Path -LiteralPath $path)) { throw ".lapis/$Name is missing. Run: just reset-flow" }
    try { $json = Get-Content -Raw -LiteralPath $path | ConvertFrom-Json -NoEnumerate }
    catch { throw ".lapis/$Name is not valid JSON: $($_.Exception.Message)" }
    if ($json -isnot [pscustomobject]) { throw ".lapis/$Name must be a JSON object" }
    return $json
}

function Invoke-Step {
    param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string[]]$Arguments)

    Write-Host "> $Exe $($Arguments -join ' ')" -ForegroundColor Cyan
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "'$Exe $($Arguments -join ' ')' failed with exit code $LASTEXITCODE"
    }
}

function Get-CurrentBranch {
    $branch = git branch --show-current
    if ($LASTEXITCODE -ne 0) { throw 'git branch failed' }
    if (-not $branch) { throw 'Detached HEAD: switch to a branch first' }
    return $branch
}

# `just <recipe>`, or the matching dev.ps1 target when just is not installed.
function Invoke-Dev {
    param([Parameter(Mandatory)][string[]]$Arguments)

    if (Get-Command just -ErrorAction SilentlyContinue) {
        Invoke-Step just $Arguments
    }
    else {
        $dev = Join-Path $PSScriptRoot 'dev.ps1'
        Invoke-Step pwsh (@('-NoLogo', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $dev) + $Arguments)
    }
}
