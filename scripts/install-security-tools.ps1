. (Join-Path $PSScriptRoot 'common.ps1')
$ProgressPreference = 'SilentlyContinue'
$tools = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'security-tools.json') | ConvertFrom-Json
$destination = Join-Path $RepositoryRoot '.artifacts/audit-tools'
[void][IO.Directory]::CreateDirectory($destination)
foreach ($tool in $tools.PSObject.Properties) {
    $settings = $tool.Value
    $archive = Join-Path $destination ([IO.Path]::GetFileName(([uri]$settings.url).AbsolutePath))
    if (-not (Test-Path -LiteralPath $archive)) { Invoke-WebRequest -Uri $settings.url -OutFile $archive -UseBasicParsing }
    Assert-FileChecksum -Path $archive -ExpectedHash $settings.sha256
    if ($settings.archive -eq 'zip') {
        Expand-Archive -LiteralPath $archive -DestinationPath (Join-Path $destination $tool.Name) -Force
    } else { Invoke-CheckedCommand 'tar.exe' @('-xf', $archive, '-C', $destination) }
    if (-not (Test-Path -LiteralPath (Join-Path $destination $settings.executable) -PathType Leaf)) { throw "Missing executable for $($tool.Name)." }
}
Write-Output "Verified security tools installed under $destination."
