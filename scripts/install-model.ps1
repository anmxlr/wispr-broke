param(
    [string] $DestinationDirectory,
    [switch] $Cleanup,
    [switch] $VerifyOnly
)
. (Join-Path $PSScriptRoot 'common.ps1')
if (!$DestinationDirectory) {
    $folder = if ($Cleanup) { 'cleanup-models' } else { 'models' }
    $DestinationDirectory = Join-Path $env:LOCALAPPDATA "WisprBroke/$folder"
}
$manifest = Get-PackageModel -Cleanup:$Cleanup
if ([IO.Path]::GetFileName($manifest.filename) -ne $manifest.filename -or $manifest.filename -notlike '*.gguf') { throw 'Invalid model filename.' }
if ($manifest.sha256 -notmatch '^[a-fA-F0-9]{64}$' -or $manifest.size -le 0) { throw 'Invalid model checksum or size.' }
if ($manifest.url -notlike 'https://huggingface.co/*/resolve/*' -or $manifest.revision -notmatch '^[a-fA-F0-9]{40}$') { throw 'Model download must use a pinned Hugging Face revision.' }
$folder = [IO.Path]::GetFullPath($DestinationDirectory)
[void][IO.Directory]::CreateDirectory($folder)
$modelFile = Join-Path $folder $manifest.filename
function Test-Model([string] $Path) {
    return ((Test-Path -LiteralPath $Path -PathType Leaf) -and
        (Get-Item -LiteralPath $Path).Length -eq $manifest.size -and
        (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -ieq $manifest.sha256)
}
if (-not (Test-Model $modelFile)) {
    if ($VerifyOnly) { throw 'The default model is missing or does not match its checksum.' }
    $download = $modelFile + '.' + [guid]::NewGuid().ToString('N') + '.part'
    try {
        Invoke-CheckedCommand 'curl.exe' @('-fsSL', '--retry', '3', '--retry-all-errors', '--speed-limit', '1024', '--speed-time', '60', '-o', $download, "$($manifest.url)?download=true")
        if (-not (Test-Model $download)) { throw 'Model size or SHA-256 does not match the manifest.' }
        if (Test-Path -LiteralPath $modelFile) {
            [IO.File]::Replace($download, $modelFile, $null)
        } else {
            [IO.File]::Move($download, $modelFile)
        }
    } finally {
        if (Test-Path -LiteralPath $download) { Remove-Item -LiteralPath $download }
    }
}
Write-Output $modelFile
