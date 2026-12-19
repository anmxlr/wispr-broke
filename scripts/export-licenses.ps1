. (Join-Path $PSScriptRoot 'common.ps1')
Invoke-CheckedCommand 'node' @((Join-Path $PSScriptRoot 'export-licenses.mjs'))
