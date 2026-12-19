param([switch] $SkipInstall)
. (Join-Path $PSScriptRoot 'common.ps1')
if (-not $SkipInstall) { & (Join-Path $PSScriptRoot 'install-security-tools.ps1') }
$tools = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'security-tools.json') | ConvertFrom-Json
$deny = Join-Path $RepositoryRoot ('.artifacts/audit-tools/' + $tools.'cargo-deny'.executable)
$gitleaks = Join-Path $RepositoryRoot ('.artifacts/audit-tools/' + $tools.gitleaks.executable)
Push-Location $RepositoryRoot
try {
    foreach ($manifest in @('Cargo.toml', 'engine/Cargo.toml')) {
        Invoke-CheckedCommand $deny @('--manifest-path', $manifest, '--locked', '--config', 'deny.toml', 'check', 'advisories', 'licenses', 'sources')
    }
    Invoke-CheckedCommand 'npm.cmd' @('--prefix', 'ui', 'audit', '--audit-level=high')
    Invoke-CheckedCommand $gitleaks @('git', '--redact', '--no-banner', '--log-opts=--all', '.')
    Invoke-CheckedCommand $gitleaks @('dir', '--redact', '--no-banner', '--config', '.gitleaks.toml', '.')
} finally { Pop-Location }
