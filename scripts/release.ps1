#!/usr/bin/env pwsh
# Cuts a beta (tag on dev) or stable (dev merged into main, tag on main) release and pushes it.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('beta', 'stable')][string]$Channel,
    [Parameter(Mandatory)][string]$Version,
    [switch]$DryRun
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'flow-common.ps1')

$Tag = "v$Version"

function Test-Ancestor {
    param([string]$Ancestor, [string]$Descendant)

    git merge-base --is-ancestor $Ancestor $Descendant
    if ($LASTEXITCODE -gt 1) { throw "git merge-base failed for $Ancestor and $Descendant" }
    return $LASTEXITCODE -eq 0
}

function Assert-Version {
    $number = '(0|[1-9]\d*)'
    $core = "$number\.$number\.$number"
    $pattern = if ($Channel -eq 'beta') { "^$core-beta\.$number$" } else { "^$core$" }
    if ($Version -cnotmatch $pattern) {
        $example = if ($Channel -eq 'beta') { '0.2.0-beta.1' } else { '0.2.0' }
        throw "Version '$Version' is not valid for $Channel (expected like $example)"
    }
}

# Everything that could make the release fail halfway is checked before anything changes.
function Assert-Ready {
    $dirty = git status --porcelain --untracked-files=all
    if ($LASTEXITCODE -ne 0) { throw 'git status failed' }
    if ($dirty) { throw 'Git tree is not clean. Commit or stash first.' }

    if (Test-Path -LiteralPath (Join-Path $Flow 'plan.json')) {
        $id = "$((Read-FlowJson 'plan.json').id)"
        if (-not [string]::IsNullOrWhiteSpace($id)) { throw "Plan '$id' is still open in .lapis/plan.json" }
    }

    $branch = Get-CurrentBranch
    if ($branch -cne 'dev') { throw "Releases are cut from dev (on '$branch')" }

    Invoke-Step git @('fetch', 'origin')

    git rev-parse --quiet --verify "refs/tags/$Tag" | Out-Null
    if ($LASTEXITCODE -eq 0) { throw "Tag $Tag already exists" }
    $remoteTag = git ls-remote --tags origin "refs/tags/$Tag"
    if ($LASTEXITCODE -ne 0) { throw 'git ls-remote failed' }
    if ($remoteTag) { throw "Tag $Tag already exists on origin" }

    if (-not (Test-Ancestor 'origin/dev' 'dev')) { throw 'dev is behind origin/dev. Pull first.' }
    if ($Channel -eq 'stable') {
        git rev-parse --quiet --verify refs/heads/main | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'No local main branch' }
        if (-not (Test-Ancestor 'main' 'origin/main') -and -not (Test-Ancestor 'origin/main' 'main')) {
            throw 'main and origin/main have diverged'
        }
    }
}

function New-ReleaseCommit {
    try {
        Invoke-Dev @('verify')
        Invoke-Dev @('bump', $Version)
        Invoke-Step git @('add', '--update')
        # --allow-empty: the workspace may already carry this version.
        Invoke-Step git @('commit', '--allow-empty', '--message', "chore(release): $Tag")
    }
    catch {
        # The tree was clean before, so this only undoes the bump.
        git restore --staged --worktree .
        throw
    }
}

function Merge-IntoMain {
    Invoke-Step git @('switch', 'main')
    try {
        Invoke-Step git @('merge', '--ff-only', 'origin/main')
        try { Invoke-Step git @('merge', '--no-ff', 'dev', '--message', "chore(release): merge $Tag into main") }
        catch {
            git merge --abort
            throw
        }
        Invoke-Step git @('tag', '--annotate', $Tag, '--message', $Tag)
    }
    finally {
        Invoke-Step git @('switch', 'dev')
    }
}

Push-Location $Root
try {
    Assert-Version
    Assert-Ready

    $refs = @('dev')
    if ($Channel -eq 'stable') { $refs += 'main' }
    $refs += "refs/tags/$Tag"

    if ($DryRun) {
        Write-Host "Dry run OK. $Channel release $Tag would:"
        Write-Host '  verify, bump, commit "chore(release): ' -NoNewline
        Write-Host "$Tag`" on dev"
        if ($Channel -eq 'stable') { Write-Host '  merge dev into main' }
        Write-Host "  create annotated tag $Tag and push $($refs -join ' ')"
        return
    }

    New-ReleaseCommit
    if ($Channel -eq 'stable') { Merge-IntoMain }
    else { Invoke-Step git @('tag', '--annotate', $Tag, '--message', $Tag) }
    Invoke-Step git (@('push', '--atomic', 'origin') + $refs)
}
finally {
    Pop-Location
}
