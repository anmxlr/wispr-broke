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
