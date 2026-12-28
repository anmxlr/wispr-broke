param(
    [switch] $SkipBuild, [switch] $RebuildWorker, [switch] $Vulkan,
    [string] $OutputDirectory,
    [ValidatePattern('^[0-9a-fA-F]{40}$')][string] $SigningThumbprint,
    [string] $SignTool = 'signtool.exe',
    [string] $TimestampUrl = 'https://timestamp.digicert.com'
)
. (Join-Path $PSScriptRoot 'windows-signing.ps1')
. (Join-Path $PSScriptRoot 'common.ps1')
if (-not $SkipBuild) { & (Join-Path $PSScriptRoot 'build.ps1') -RebuildWorker:$RebuildWorker }
& (Join-Path $PSScriptRoot 'verify-artifacts.ps1')
$version = (Get-Content -Raw -LiteralPath (Join-Path $RepositoryRoot 'tauri.conf.json') | ConvertFrom-Json).version
$name = "wispr-broke-$version-windows-x64"
$output = if ($OutputDirectory) { $OutputDirectory } else { Join-Path $RepositoryRoot 'dist' }
[void][IO.Directory]::CreateDirectory($output)
$staging = Join-Path $RepositoryRoot ('.artifacts/package-' + [guid]::NewGuid().ToString('N'))
$package = Join-Path $staging $name
[void][IO.Directory]::CreateDirectory($package)
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $RepositoryRoot 'target' }
Copy-Item -LiteralPath (Join-Path $target 'release/wispr-broke.exe') -Destination $package
Copy-Item -LiteralPath (Join-Path $RepositoryRoot 'engine/bin/wispr-broke-stt-worker.exe') -Destination $package
Copy-Item -LiteralPath (Join-Path $RepositoryRoot 'icons/icon.ico') -Destination (Join-Path $package 'wispr-broke.ico')
foreach ($file in @('LICENSE','THIRD_PARTY_NOTICES.md','README.md','CHANGELOG.md','CONTRIBUTING.md','CODE_OF_CONDUCT.md','SECURITY.md')) {
    Copy-Item -LiteralPath (Join-Path $RepositoryRoot $file) -Destination $package
}
Copy-Item -LiteralPath (Join-Path $RepositoryRoot 'docs/PORTABLE.md') -Destination (Join-Path $package 'START-HERE.md')
# Only ship reviewed files. Never recursively copy a contributor's working folders.
Invoke-CheckedCommand 'node' @((Join-Path $PSScriptRoot 'check-source.mjs'))
$tracked = git -C $RepositoryRoot ls-files -- docs third-party engine/licenses engine/LICENSE-HANDY ui/src/assets/brand/logo-dark.svg ui/src/assets/brand/logo-light.svg
if ($LASTEXITCODE -ne 0 -or !$tracked) { throw 'Packaging requires a Git checkout.' }
foreach ($relative in $tracked) {
    $destination = Join-Path $package $relative
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($destination))
    Copy-Item -LiteralPath (Join-Path $RepositoryRoot $relative) -Destination $destination
}
[void][IO.Directory]::CreateDirectory((Join-Path $package 'models'))
foreach ($manifest in @('default.json','dictation-catalog.json','cleanup-catalog.json','hindi.json')) {
    Copy-Item -LiteralPath (Join-Path $RepositoryRoot "models/$manifest") -Destination (Join-Path $package 'models')
}
Copy-Item -LiteralPath (Join-Path $RepositoryRoot 'engine/bin/wispr-broke-build.json') -Destination $package
$workers = @('wispr-broke-stt-worker.exe')
if ($Vulkan) {
    # Build from this checkout rather than picking up a stale development binary.
    $gpuName = 'wispr-broke-stt-worker-vulkan.exe'
    & (Join-Path $PSScriptRoot 'build-worker.ps1') -Vulkan -BuildOnly
    Copy-Item -LiteralPath (Join-Path $RepositoryRoot 'engine/target/release/wispr-broke-stt-worker.exe') -Destination (Join-Path $package $gpuName)
    $workers += $gpuName
}
if ($SigningThumbprint) {
    Add-WindowsSignature (Join-Path $package 'wispr-broke.exe') $SigningThumbprint $SignTool $TimestampUrl
}
$buildPath = Join-Path $package 'wispr-broke-build.json'
$build = Get-Content -Raw -LiteralPath $buildPath | ConvertFrom-Json
if ($Vulkan) { $build.engine = 'transcribe-cpp (static, Vulkan and CPU, AVX2 floor)' }
foreach ($binary in $workers) {
    $worker = Join-Path $package $binary
    if ($SigningThumbprint) { Add-WindowsSignature $worker $SigningThumbprint $SignTool $TimestampUrl }
    $entry = @{ bytes = (Get-Item -LiteralPath $worker).Length; sha256 = (Get-FileHash -LiteralPath $worker).Hash.ToLowerInvariant() }
    $build.files | Add-Member -NotePropertyName $binary -NotePropertyValue $entry -Force
}
[IO.File]::WriteAllText($buildPath, ($build | ConvertTo-Json -Depth 8), [Text.UTF8Encoding]::new($false))
$dependencyLicenses = Join-Path $RepositoryRoot '.artifacts/dependency-licenses'
if (-not (Test-Path -LiteralPath (Join-Path $dependencyLicenses 'inventory.json'))) { throw 'Generate dependency notices with scripts/export-licenses.ps1 before packaging.' }
$inventory = Get-Content -Raw -LiteralPath (Join-Path $dependencyLicenses 'inventory.json') | ConvertFrom-Json
foreach ($dependency in $inventory) {
    if ($dependency.files.Count -eq 0) { throw "Missing license for $($dependency.name)." }
    foreach ($file in $dependency.files) {
        $resolved = [IO.Path]::GetFullPath((Join-Path $dependencyLicenses $file))
        if (-not $resolved.StartsWith($dependencyLicenses + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase) -or -not (Test-Path -LiteralPath $resolved -PathType Leaf)) { throw 'Invalid dependency notice inventory.' }
    }
}
$notices = Join-Path $package 'dependency-licenses'
foreach ($relative in @('inventory.json','MPL-SOURCES.txt','README.txt') + @($inventory | ForEach-Object { $_.files })) {
    $destination = Join-Path $notices $relative
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($destination))
    Copy-Item -LiteralPath (Join-Path $dependencyLicenses $relative) -Destination $destination
}
$checksums = Get-ChildItem -LiteralPath $package -File -Recurse | Sort-Object FullName | ForEach-Object {
    '{0}  {1}' -f (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant(), $_.FullName.Substring($package.Length + 1).Replace('\','/')
}
[IO.File]::WriteAllLines((Join-Path $package 'SHA256SUMS.txt'), [string[]]$checksums, [Text.UTF8Encoding]::new($false))
$archive = Join-Path $output "$name.zip"
# Some registry license files carry a 1970 timestamp, outside ZIP's 1980+ range.
# Normalize only staged copies; source files and license bytes are unchanged.
Get-ChildItem -LiteralPath $package -Recurse | ForEach-Object { $_.LastWriteTimeUtc = [datetime]::new(2000, 1, 1, 0, 0, 0, [DateTimeKind]::Utc) }
# Include the root directory and read staged files with shared read access.
Add-Type -AssemblyName System.IO.Compression.FileSystem
$stagedArchive = Join-Path $staging "$name.zip"
[IO.Compression.ZipFile]::CreateFromDirectory($package, $stagedArchive, [IO.Compression.CompressionLevel]::Optimal, $true)
Copy-Item -LiteralPath $stagedArchive -Destination $archive -Force
$archiveHash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
[IO.File]::WriteAllText((Join-Path $output "$name.zip.sha256"), "$archiveHash  $name.zip`n", [Text.UTF8Encoding]::new($false))
Write-Output $archive
