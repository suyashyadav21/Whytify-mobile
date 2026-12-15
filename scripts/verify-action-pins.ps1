<#
.SYNOPSIS
  Verifies every `uses:` line in .github\workflows\*.yml is pinned to an exact
  40-hex-char commit SHA matching the tag's peeled commit (`refs/tags/<tag>^{}`)
  or tag commit (`refs/tags/<tag>`) from `git ls-remote`.
#>
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$Root = Resolve-Path (Join-Path $PSScriptRoot '..')
$WorkflowDir = Join-Path $Root '.github\workflows'
$Files = Get-ChildItem -Path $WorkflowDir -Filter '*.yml' | Sort-Object Name
if (-not $Files) {
  throw "No workflow files found in $WorkflowDir"
}

$Cache = @{}
$Checked = 0

foreach ($f in $Files) {
  $lines = Get-Content $f.FullName
  for ($i = 0; $i -lt $lines.Count; $i++) {
    $line = $lines[$i]
    if ($line -notmatch '^\s*(?:-\s*)?uses:\s*(.+)$') { continue }
    $spec = $Matches[1].Trim()
    if ($spec -notmatch '^([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)@([0-9a-fA-F]+)\s+#\s*([A-Za-z0-9_.-]+)\s*$') {
      throw "$($f.Name):$($i + 1): invalid uses pin format '$spec' (expected 'owner/repo@<40-hex> # <tag>')"
    }
    $repo = $Matches[1]
    $sha  = $Matches[2].ToLowerInvariant()
    $tag  = $Matches[3]

    if ($sha.Length -ne 40) {
      throw "$($f.Name):$($i + 1): SHA '$sha' for $repo has length $($sha.Length), expected 40"
    }

    $key = "$repo@$tag"
    if (-not $Cache.ContainsKey($key)) {
      $remote = git ls-remote "https://github.com/$repo.git" "refs/tags/$tag" "refs/tags/$tag^{}" 2>&1
      if ($LASTEXITCODE -ne 0) {
        throw "git ls-remote failed for ${repo} ($tag): $remote"
      }
      $peeled = $null
      $direct = $null
      foreach ($r in $remote) {
        if ($r -match '^([0-9a-f]{40})\s+refs/tags/.+\^\{\}$') { $peeled = $Matches[1] }
        elseif ($r -match '^([0-9a-f]{40})\s+refs/tags/.+$') { $direct = $Matches[1] }
      }
      $expected = if ($peeled) { $peeled } else { $direct }
      if (-not $expected) {
        throw "Could not resolve tag '$tag' for $repo via git ls-remote"
      }
      $Cache[$key] = $expected
    }

    $expectedSha = $Cache[$key]
    if ($sha -ne $expectedSha) {
      throw "$($f.Name):$($i + 1): pin mismatch for $repo ($tag): workflow has $sha, remote resolves to $expectedSha"
    }
    Write-Host "OK  $($f.Name):$($i + 1)  $repo@$sha ($tag)"
    $Checked++
  }
}

Write-Host "Verified $Checked action pin(s)." -ForegroundColor Green
