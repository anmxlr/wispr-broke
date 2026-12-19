. (Join-Path $PSScriptRoot 'common.ps1')

$manifest = Get-Content -Raw -LiteralPath (Join-Path $RepositoryRoot 'engine/bin/wispr-broke-build.json') | ConvertFrom-Json
$worker = $manifest.files.'wispr-broke-stt-worker.exe'
Assert-FileChecksum -Path (Join-Path $RepositoryRoot 'engine/bin/wispr-broke-stt-worker.exe') -ExpectedHash $worker.sha256 -ExpectedSize $worker.bytes

$default = Get-Content -Raw -LiteralPath (Join-Path $RepositoryRoot 'models/default.json') | ConvertFrom-Json
$catalog = Get-Content -Raw -LiteralPath (Join-Path $RepositoryRoot 'models/dictation-catalog.json') | ConvertFrom-Json
$model = $catalog.models | Where-Object { $_.id -eq $default.id }
$variant = $model.files | Where-Object { $_.filename -eq $default.filename }
if (-not $variant -or $variant.sha256 -ne $default.sha256 -or $variant.size -ne $default.size -or $model.revision -ne $default.revision -or $model.repository -ne $default.repository) { throw 'Default model manifest does not match the pinned catalog.' }
$expectedUrl = 'https://huggingface.co/{0}/resolve/{1}/{2}' -f $model.repository, $model.revision, $variant.filename
if ($default.url -ne $expectedUrl) { throw 'Default model URL is not the pinned catalog artifact.' }

$cargo = Get-Content -Raw -LiteralPath (Join-Path $RepositoryRoot 'Cargo.toml')
$version = [regex]::Match($cargo, '(?m)^version = "([^"]+)"').Groups[1].Value
$ui = Get-Content -Raw -LiteralPath (Join-Path $RepositoryRoot 'ui/package.json') | ConvertFrom-Json
$tauri = Get-Content -Raw -LiteralPath (Join-Path $RepositoryRoot 'tauri.conf.json') | ConvertFrom-Json
if (-not $version -or $version -ne $ui.version -or $version -ne $tauri.version) { throw 'Cargo, frontend, and Tauri versions must match.' }
Write-Output "Verified worker checksum, pinned default model, and version $version."
