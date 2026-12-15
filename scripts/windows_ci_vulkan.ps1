# Vulkan for the Windows test job on a machine without a GPU driver (a hosted CI runner).
#
# The GPU tests of openapp-paint create a real Vulkan device and refuse to run without the
# Khronos validation layer (crates/openapp-paint/src/compositor/vulkan.rs checks
# VK_INSTANCE_LAYERS and VK_LAYER_VALIDATE_SYNC). This script installs what they need:
#
#   - the Vulkan SDK: the loader and the validation layers; its installer registers the layers
#   - Mesa lavapipe: a software Vulkan device, the same driver the Linux jobs get from
#     Ubuntu's mesa-vulkan-drivers package
#
# Both downloads are pinned by version and SHA-256. The driver is registered in the registry:
# an elevated process (a CI runner is one) ignores the loader's VK_DRIVER_FILES variable.
# The caller sets VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation and VK_LAYER_VALIDATE_SYNC=1
# for the test run. Needs administrator rights and 7-Zip on PATH. A machine with a GPU driver
# needs only the SDK.
$ErrorActionPreference = 'Stop'

$sdkVersion = '1.4.363.1'
$sdkSha256 = 'c02932bd9a968b22d404536108adaacac908c081cd6b0113f5bfefc523dd0a6a'
$mesaVersion = '26.3.1'
$mesaSha256 = '64e84cf13d67dd354640bf443ed0445e6a83afd06a5729f0750b3744d633b3f1'
$sdkRoot = 'C:\VulkanSDK'
$mesaRoot = 'C:\mesa'
$temp = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { $env:TEMP }

function Get-Pinned([string]$url, [string]$file, [string]$sha256) {
    curl.exe --fail --location --retry 5 --silent --show-error --output $file $url
    if ($LASTEXITCODE -ne 0) { throw "download failed: $url" }
    $got = (Get-FileHash $file -Algorithm SHA256).Hash.ToLower()
    if ($got -ne $sha256) { throw "checksum of $url is $got, expected $sha256" }
}

$sdkInstaller = Join-Path $temp 'vulkansdk.exe'
Get-Pinned "https://sdk.lunarg.com/sdk/download/$sdkVersion/windows/vulkansdk-windows-X64-$sdkVersion.exe" $sdkInstaller $sdkSha256
$install = Start-Process -FilePath $sdkInstaller -Wait -PassThru -ArgumentList `
    '--root', $sdkRoot, '--accept-licenses', '--default-answer', '--confirm-command', 'install'
if ($install.ExitCode -ne 0) { throw "the Vulkan SDK installer returned $($install.ExitCode)" }

$mesaArchive = Join-Path $temp 'mesa.7z'
Get-Pinned "https://github.com/pal1000/mesa-dist-win/releases/download/$mesaVersion/mesa3d-$mesaVersion-release-msvc.7z" $mesaArchive $mesaSha256
7z x $mesaArchive "-o$mesaRoot" -y | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'unpacking the Mesa archive failed' }
$manifest = Join-Path $mesaRoot 'x64\lvp_icd.x86_64.json'
if (-not (Test-Path $manifest)) { throw "the Mesa archive has no $manifest" }
reg add 'HKLM\SOFTWARE\Khronos\Vulkan\Drivers' /v $manifest /t REG_DWORD /d 0 /f | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'registering the lavapipe driver failed' }

# The proof: the loader finds the software device with the validation layer switched on.
$env:VK_INSTANCE_LAYERS = 'VK_LAYER_KHRONOS_validation'
$summary = & (Join-Path $sdkRoot 'Bin\vulkaninfoSDK.exe') --summary 2>&1 | Out-String
if ($LASTEXITCODE -ne 0) { throw "vulkaninfo failed:`n$summary" }
if ($summary -notmatch 'VK_LAYER_KHRONOS_validation' -or $summary -notmatch 'llvmpipe') {
    throw "the validation layer or the lavapipe device is missing:`n$summary"
}
($summary -split "`n" | Select-String -Pattern 'Vulkan Instance Version|deviceName|driverInfo').Line
