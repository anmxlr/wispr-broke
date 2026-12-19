param(
    [ValidateSet('Debug', 'Release')] [string] $Profile = 'Release',
    [switch] $RebuildWorker,
    [switch] $SkipNpmInstall,
    [switch] $Offline
)
. (Join-Path $PSScriptRoot 'common.ps1')
Push-Location $RepositoryRoot
try {
    # Cargo reuses unchanged artifacts. Refresh the installed worker after engine edits.
    & (Join-Path $PSScriptRoot 'build-worker.ps1') -Offline:$Offline -ForceInstall:$RebuildWorker
    & (Join-Path $PSScriptRoot 'verify-artifacts.ps1')
    if (-not $SkipNpmInstall) {
        $npmArguments = @('--prefix', 'ui', 'ci')
        if ($Offline) { $npmArguments += '--offline' }
        Invoke-CheckedCommand 'npm.cmd' $npmArguments
    }
    Invoke-CheckedCommand 'npm.cmd' @('--prefix', 'ui', 'run', 'build')
    $cargoArguments = @('build', '--locked')
    if ($Profile -eq 'Release') { $cargoArguments += '--release' }
    if ($Offline) { $cargoArguments += '--offline' }
    Invoke-CheckedCommand 'cargo' $cargoArguments
    Write-Output (Join-Path $RepositoryRoot ('target/{0}/wispr-broke.exe' -f $Profile.ToLowerInvariant()))
} finally { Pop-Location }
