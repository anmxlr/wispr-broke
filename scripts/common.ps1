$ErrorActionPreference = 'Stop'
$script:RepositoryRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))

function Invoke-CheckedCommand {
    param([string] $Command, [string[]] $Arguments)
    & $Command @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Command failed with exit code $LASTEXITCODE." }
}

function Assert-FileChecksum {
    param([string] $Path, [string] $ExpectedHash, [long] $ExpectedSize = -1)
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { throw "Missing file: $Path" }
    if ($ExpectedSize -ge 0 -and (Get-Item -LiteralPath $Path).Length -ne $ExpectedSize) { throw "Incorrect file size: $Path" }
    if ((Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -ine $ExpectedHash) { throw "SHA-256 mismatch: $Path" }
}

function Get-PackageModel {
    param([switch] $Cleanup)
    if (!$Cleanup) {
        return (Get-Content -Raw -LiteralPath (Join-Path $RepositoryRoot 'models/default.json') | ConvertFrom-Json)
    }
    $catalog = Get-Content -Raw -LiteralPath (Join-Path $RepositoryRoot 'models/cleanup-catalog.json') | ConvertFrom-Json
    $model = $catalog.models | Where-Object { $_.id -eq 'lfm2.5-230m-cleanup' }
    $file = $model.files | Where-Object { $_.quant -eq 'Q8_0' }
    $prefix = "https://huggingface.co/$($model.repository)/resolve/$($model.revision)/"
    if (!$file -or !$file.url.StartsWith($prefix)) { throw 'Missing or unpinned cleanup model.' }
    return ($file | Select-Object filename,size,sha256,url,@{Name='revision';Expression={$model.revision}})
}
