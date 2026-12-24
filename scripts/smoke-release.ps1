param([Parameter(Mandatory)][string] $ArchivePath, [switch] $PassThru, [string] $SigningThumbprint)
. (Join-Path $PSScriptRoot 'common.ps1')
$archive = (Resolve-Path -LiteralPath $ArchivePath).Path
$expected = (Get-Content -Raw -LiteralPath ($archive + '.sha256')).Trim()
if ($expected -notmatch '^([a-f0-9]{64})  (.+)$' -or $Matches[2] -ne [IO.Path]::GetFileName($archive)) { throw 'Invalid ZIP checksum file.' }
Assert-FileChecksum $archive $Matches[1]
$staging = Join-Path $RepositoryRoot ('.artifacts/smoke-' + [guid]::NewGuid().ToString('N'))
Expand-Archive -LiteralPath $archive -DestinationPath $staging
$packages = @(Get-ChildItem -LiteralPath $staging -Directory)
if ($packages.Count -ne 1) { throw 'Expected one package directory.' }
$package = $packages[0].FullName
$verified = @{}
foreach ($line in Get-Content -LiteralPath (Join-Path $package 'SHA256SUMS.txt')) {
    if ($line -notmatch '^([a-f0-9]{64})  (.+)$') { throw 'Invalid package checksum entry.' }
    $hash = $Matches[1]
    $file = [IO.Path]::GetFullPath((Join-Path $package $Matches[2]))
    if (-not $file.StartsWith($package + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'Checksum path escapes package.' }
    Assert-FileChecksum $file $hash
    $verified[$file] = $true
}
$allowed = @{}
foreach ($folder in @('models','cleanup-models')) {
    $model = Get-PackageModel -Cleanup:($folder -eq 'cleanup-models')
    $path = Join-Path $package "$folder/$($model.filename)"
    Assert-FileChecksum $path $model.sha256 $model.size
    $allowed[[IO.Path]::GetFullPath($path)] = $true
}
foreach ($file in Get-ChildItem -LiteralPath $package -File -Recurse) {
    if ($file.Name -eq 'SHA256SUMS.txt') { continue }
    if (-not $verified.ContainsKey($file.FullName)) { throw "Unlisted package file: $($file.Name)" }
    if ($allowed.ContainsKey($file.FullName)) { continue }
    if ($file.Extension -in @('.gguf','.wav','.pcm','.log') -or $file.Name -like '.env*' -or $file.Name -in @('settings.json','history.json')) { throw 'Private data or weights found in package.' }
}
foreach ($required in @('LICENSE','third-party/LFM-Open-License.txt','third-party/Gabarito-OFL.txt','engine/LICENSE-HANDY',
    'dependency-licenses/inventory.json','wispr-broke.ico','wispr-broke-build.json',
    'ui/src/assets/brand/logo-dark.svg','ui/src/assets/brand/logo-light.svg')) {
    if (!(Test-Path -LiteralPath (Join-Path $package $required) -PathType Leaf)) {
        throw "Missing required package file: $required"
    }
}
$manifest = Get-Content -Raw -LiteralPath (Join-Path $package 'wispr-broke-build.json') | ConvertFrom-Json
$worker = $manifest.files.'wispr-broke-stt-worker.exe'
Assert-FileChecksum (Join-Path $package 'wispr-broke-stt-worker.exe') $worker.sha256 $worker.bytes
if ($SigningThumbprint) {
    . (Join-Path $PSScriptRoot 'windows-signing.ps1')
    foreach ($binary in 'wispr-broke.exe','wispr-broke-stt-worker.exe') {
        Assert-WindowsSignature (Join-Path $package $binary) $SigningThumbprint
    }
}
$previousData = $env:LOCALAPPDATA
try {
    $env:LOCALAPPDATA = Join-Path $staging 'isolated-profile'
    [void][IO.Directory]::CreateDirectory($env:LOCALAPPDATA)
    foreach ($check in @('check-worker','check-settings')) {
        $stdout = Join-Path $staging "$check.stdout.txt"
        $stderr = Join-Path $staging "$check.stderr.txt"
        $process = Start-Process -FilePath (Join-Path $package 'wispr-broke.exe') -ArgumentList "--$check" -WorkingDirectory $package -WindowStyle Hidden -PassThru -RedirectStandardOutput $stdout -RedirectStandardError $stderr
        # Retain the native handle so Windows PowerShell can read fast-exit codes.
        $null = $process.Handle
        if (-not $process.WaitForExit(30000)) {
            $process.Kill()
            throw "$check timed out. Diagnostics: $staging"
        }
        $process.WaitForExit()
        $message = Get-Content -Raw -LiteralPath $stdout
        Write-Output $message
        if ($process.ExitCode -ne 0) {
            Get-Content -LiteralPath $stderr
            throw "$check failed ($($process.ExitCode)). Diagnostics: $staging"
        }
        $marker = if ($check -eq 'check-worker') { 'Speech worker handshake passed.' } else { 'Embedded Settings and Rust IPC check passed.' }
        if (-not $message -or -not $message.Contains($marker)) { throw "$check did not report readiness. Diagnostics: $staging" }
    }
} finally {
    $env:LOCALAPPDATA = $previousData
}
Write-Output 'Extracted ZIP checksums, worker handshake, and embedded Settings checks passed.'
if ($PassThru) { Get-Item -LiteralPath $package }
