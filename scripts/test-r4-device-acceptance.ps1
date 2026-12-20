[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Serial,
    [string]$FixtureDirectory
)

$ErrorActionPreference = "Stop"
Write-Warning "This entry point now performs nonblocking preparation only. It never waits for interactive input."
$arguments = @("-Action", "Prepare", "-Serial", $Serial)
if ($FixtureDirectory) { $arguments += @("-FixtureDirectory", $FixtureDirectory) }
& (Join-Path $PSScriptRoot "r4-device-acceptance.ps1") @arguments
exit $LASTEXITCODE
