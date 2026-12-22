param([switch] $Offline, [switch] $BuildOnly, [switch] $ForceInstall, [switch] $Vulkan)
$ErrorActionPreference = 'Stop'
$engine = Join-Path $PSScriptRoot '../engine'
$previousLib = $env:LIB
$previousCmakeArgs = $env:TRANSCRIBE_CMAKE_ARGS
$env:TRANSCRIBE_CMAKE_ARGS = '-DGGML_NATIVE=OFF -DGGML_SSE42=ON -DGGML_AVX=ON -DGGML_AVX2=ON -DGGML_FMA=ON -DGGML_F16C=ON -DGGML_BMI2=ON -DGGML_AVX512=OFF'
$targetDir = Join-Path $engine 'target'
$buildArgs = @('build', '--release', '--locked', '--target-dir', $targetDir, '--manifest-path', (Join-Path $engine 'Cargo.toml'))
if ($Vulkan) { $buildArgs += @('--features', 'vulkan') }
if ($Offline) { $buildArgs += '--offline' }
try {
    if ($Vulkan -and $env:VULKAN_SDK) {
        $env:LIB = "$(Join-Path $env:VULKAN_SDK 'Lib');$previousLib"
    }
    & cargo @buildArgs
    if ($LASTEXITCODE -ne 0) { throw "Worker build failed ($LASTEXITCODE)." }
    $worker = Join-Path $targetDir 'release/wispr-broke-stt-worker.exe'
    if ($Vulkan) {
        if (-not $BuildOnly) {
            $installed = Join-Path $engine 'bin/wispr-broke-stt-worker-vulkan.exe'
            Copy-Item -LiteralPath $worker -Destination $installed -Force
            if ((Get-FileHash -LiteralPath $installed).Hash -ne (Get-FileHash -LiteralPath $worker).Hash) {
                throw 'Installed Vulkan worker differs from the build output.'
            }
            Write-Output $installed
        } else {
            Write-Output $worker
        }
        return
    }
    if (-not $BuildOnly) {
        $installed = Join-Path $engine 'bin/wispr-broke-stt-worker.exe'
        $builtHash = (Get-FileHash -LiteralPath $worker -Algorithm SHA256).Hash
        if ($ForceInstall -or !(Test-Path -LiteralPath $installed) -or
            (Get-FileHash -LiteralPath $installed -Algorithm SHA256).Hash -ne $builtHash) {
            Copy-Item -LiteralPath $worker -Destination $installed -Force -ErrorAction Stop
        }
        $manifestPath = Join-Path $engine 'bin/wispr-broke-build.json'
        if ((Get-FileHash -LiteralPath $installed -Algorithm SHA256).Hash -ne $builtHash) {
            throw 'Installed worker differs from the build output.'
        }
        $manifest = [ordered]@{
            source = 'engine'
            engine = 'transcribe-cpp (static, CPU, AVX2 floor)'
            license = 'MIT'
            platform = 'win32-x64'
            files = @{
                'wispr-broke-stt-worker.exe' = @{
                    sha256 = $builtHash.ToLowerInvariant()
                    bytes = (Get-Item -LiteralPath $installed).Length
                }
            }
        }
        $json = $manifest | ConvertTo-Json -Depth 10
        [IO.File]::WriteAllText($manifestPath, $json + [Environment]::NewLine, [Text.UTF8Encoding]::new($false))
    }
    Write-Output $worker
} finally {
    $env:LIB = $previousLib
    $env:TRANSCRIBE_CMAKE_ARGS = $previousCmakeArgs
}
