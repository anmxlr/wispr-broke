. (Join-Path $PSScriptRoot 'common.ps1')
Push-Location $RepositoryRoot
try {
    & git diff --quiet HEAD --
    if ($LASTEXITCODE -ne 0) { throw 'Commit tracked changes before exporting the reviewed source tree.' }
    Invoke-CheckedCommand 'node' @('scripts/check-source.mjs')
    $tree = git rev-parse 'HEAD^{tree}'
    if ($LASTEXITCODE -ne 0 -or $tree -notmatch '^[0-9a-f]{40,64}$') { throw 'Cannot resolve source tree.' }
    $version = (Get-Content -Raw -LiteralPath tauri.conf.json | ConvertFrom-Json).version
    if ($version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+[-+.a-zA-Z0-9]*$') { throw 'Invalid release version.' }
    $name = "wispr-broke-$version-source"
    [void][IO.Directory]::CreateDirectory((Join-Path $RepositoryRoot 'dist'))
    $archive = Join-Path $RepositoryRoot "dist/$name.zip"
    # Archive the tree directly to omit the commit ID and all history.
    Invoke-CheckedCommand 'git' @('archive', '--format=zip', "--prefix=$name/", "--output=$archive", $tree)
    $hash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText("$archive.sha256", "$hash  $name.zip`n", [Text.UTF8Encoding]::new($false))
    Write-Output $archive
} finally { Pop-Location }
