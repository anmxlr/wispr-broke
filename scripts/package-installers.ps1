param(
    [Parameter(Mandatory)][string] $ArchivePath,
    [string] $Wix = 'wix',
    [string] $MakeNSIS = 'makensis',
    [string] $OutputDir,
    [ValidatePattern('^[0-9a-fA-F]{40}$')][string] $SigningThumbprint,
    [string] $SignTool = 'signtool.exe',
    [string] $TimestampUrl = 'https://timestamp.digicert.com'
)
. (Join-Path $PSScriptRoot 'windows-signing.ps1')
. (Join-Path $PSScriptRoot 'common.ps1')
$version = (Get-Content -Raw -LiteralPath (Join-Path $RepositoryRoot 'tauri.conf.json') | ConvertFrom-Json).version
$name = "wispr-broke-$version-windows-x64"
if ([IO.Path]::GetFileName($ArchivePath) -ne "$name.zip") { throw "Expected $name.zip" }
if (!$OutputDir) { $OutputDir = Join-Path $RepositoryRoot 'dist' }
$output = [IO.Directory]::CreateDirectory($OutputDir).FullName
$work = [IO.Directory]::CreateDirectory((Join-Path $RepositoryRoot ('.artifacts/setup-' + [guid]::NewGuid().ToString('N')))).FullName
$msi = Join-Path $work "$name.msi"
$exe = Join-Path $work "$name-setup.exe"
$package = & (Join-Path $PSScriptRoot 'smoke-release.ps1') -ArchivePath $ArchivePath -SigningThumbprint $SigningThumbprint -PassThru |
    ForEach-Object { if ($_ -is [IO.DirectoryInfo]) { $_ } else { Write-Host $_ } }
if (!$package -or $package.Name -ne $name) { throw 'Unexpected package directory' }
if (!$SigningThumbprint) {
    Write-Warning 'Creating unsigned local installers. Windows may show an unknown publisher warning.'
}
Invoke-CheckedCommand 'node' @((Join-Path $PSScriptRoot 'installer.mjs'), $package.FullName, $work, $version)
Invoke-CheckedCommand $Wix @('build', (Join-Path $work 'product.wxs'), '-arch', 'x64', '-ext', 'WixToolset.UI.wixext', '-pdbtype', 'none', '-o', $msi)
if ($SigningThumbprint) { Add-WindowsSignature $msi $SigningThumbprint $SignTool $TimestampUrl }
& (Join-Path $PSScriptRoot 'test-installer.ps1') -Path $msi
# Administrative extraction exercises Windows Installer without registering the app.
$image = Join-Path $work 'image'
$log = Join-Path $work 'extract.log'
$process = Start-Process -FilePath "$env:WINDIR\System32\msiexec.exe" -WindowStyle Hidden -Wait -PassThru -ArgumentList (
    '/a "{0}" /qn TARGETDIR="{1}" /L*v "{2}"' -f $msi, $image, $log
)
if ($process.ExitCode -ne 0) { throw "MSI extraction failed. See $log" }
$installed = Join-Path $image 'PFiles64/Wispr Broke'
foreach ($file in Get-ChildItem -LiteralPath $package.FullName -File -Recurse) {
    $relative = $file.FullName.Substring($package.FullName.Length + 1)
    Assert-FileChecksum (Join-Path $installed $relative) (Get-FileHash -LiteralPath $file.FullName).Hash $file.Length
}
Write-Output 'MSI payload matches the tested portable files.'
$icon = Join-Path $package.FullName 'wispr-broke.ico'
Invoke-CheckedCommand $MakeNSIS @('/V2', "/DOUTPUT=$exe", "/DMSI=$msi", "/DICON=$icon", "/DVERSION=$version", (Join-Path $PSScriptRoot 'installer.nsi'))
if ($SigningThumbprint) { Add-WindowsSignature $exe $SigningThumbprint $SignTool $TimestampUrl }
# NSIS embeds the compressed MSI unchanged. Verify its exact bytes before publishing files.
Invoke-CheckedCommand 'node' @('-e', "const fs=require('fs');if(!fs.readFileSync(process.argv[1]).includes(fs.readFileSync(process.argv[2])))process.exit(1)", $exe, $msi)
foreach ($file in @($msi, $exe)) {
    $leaf = [IO.Path]::GetFileName($file)
    $destination = Join-Path $output $leaf
    Copy-Item -LiteralPath $file -Destination $destination
    $hash = (Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText("$destination.sha256", "$hash  $leaf`n", [Text.UTF8Encoding]::new($false))
    Write-Output $destination
}
