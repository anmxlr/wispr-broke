param(
    [string] $DestinationDirectory = (Join-Path $env:LOCALAPPDATA 'WisprBroke/models'),
    [switch] $VerifyOnly
)
$ErrorActionPreference = 'Stop'
$manifest = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot '../models/default.json') | ConvertFrom-Json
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
        Invoke-WebRequest -Uri $manifest.url -OutFile $download -UseBasicParsing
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
