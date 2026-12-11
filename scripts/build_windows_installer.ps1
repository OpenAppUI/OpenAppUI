param(
 [Parameter(Mandatory=$true)][string]$StageDirectory,
 [Parameter(Mandatory=$true)][ValidatePattern('^[0-9a-f]{64}$')][string]$StageReceiptSha256,
 [Parameter(Mandatory=$true)][ValidateSet('x86','x64','arm64')][string]$Architecture,
 [Parameter(Mandatory=$true)][string]$OutputMsi,
 [string]$WixExecutable='wix',
 [switch]$AcceptWix7Eula,
 [int]$WixMajorVersion=7,
 [string]$CertificateThumbprint,
 [string]$TimestampUrl
)
$ErrorActionPreference='Stop'
# Access/use acceptance must precede any compiler/version/license tool invocation.
if(!$AcceptWix7Eula){throw 'Explicit owner WiX 7 EULA acceptance required; no WiX tool invoked'}
if($WixMajorVersion -ne 7){throw 'This reviewed wrapper supports only the pinned WiX 7 major; no WiX tool invoked'}
$stage=(Resolve-Path -LiteralPath $StageDirectory).Path
function Get-SnapshotSha256([byte[]]$SnapshotBytes) {
 $snapshotDigest=[Security.Cryptography.SHA256]::Create()
 try {return ([BitConverter]::ToString($snapshotDigest.ComputeHash($SnapshotBytes))).Replace('-','').ToLowerInvariant()}
 finally {$snapshotDigest.Dispose()}
}
# Hash and parse the SAME captured review bytes, never re-read mutable metadata.
$stageReceiptBytes=[IO.File]::ReadAllBytes((Join-Path $stage 'stage-review.json'))
if((Get-SnapshotSha256 $stageReceiptBytes) -cne $StageReceiptSha256){throw 'Pinned staging review receipt changed'}
$stageReceipt=[Text.Encoding]::UTF8.GetString($stageReceiptBytes) | ConvertFrom-Json
if($stageReceipt.schema_version -ne 1 -or $stageReceipt.installer_source_generated -ne $true){throw 'Reviewed installer staging schema required'}
if($stageReceipt.package -cnotmatch '^[a-z0-9]+(?:-[a-z0-9]+)*$'){throw 'Unsafe package identity'}
if($stageReceipt.architecture -cne $Architecture){throw 'Installer architecture must match the validated PE machine'}
$requiredNames=@(($stageReceipt.package+'.exe'),'LICENSE.txt','openapp.ico','package-manifest.json','package.wxs') | Sort-Object
$actualNames=@($stageReceipt.files.PSObject.Properties.Name) | Sort-Object
if(($requiredNames -join '|') -cne ($actualNames -join '|')){throw 'Exact constrained installer input set required'}
$snapshots=@{}
foreach($name in $requiredNames){
 $entry=$stageReceipt.files.$name
 $bytes=[IO.File]::ReadAllBytes((Join-Path $stage $name))
 if($entry.sha256 -cnotmatch '^[0-9a-f]{64}$' -or $bytes.Length -ne $entry.bytes -or (Get-SnapshotSha256 $bytes) -cne $entry.sha256){throw "Reviewed installer input changed: $name"}
 $snapshots[$name]=$bytes
}
$metadata=[Text.Encoding]::UTF8.GetString($snapshots['package-manifest.json']) | ConvertFrom-Json
if($metadata.package -cne $stageReceipt.package -or $metadata.architecture -cne $Architecture -or $metadata.binary_sha256 -cne $stageReceipt.files.($stageReceipt.package+'.exe').sha256){throw 'Staged package manifest differs from pinned installer plan'}
if($TimestampUrl -and !$CertificateThumbprint){throw 'Timestamp input requires explicit signing certificate selection'}
$output=[IO.Path]::GetFullPath($OutputMsi)
if([IO.Path]::GetExtension($output) -cne '.msi'){throw 'Output must be a new MSI file'}
if(Test-Path -LiteralPath $output){throw 'Refusing to replace an existing MSI'}
# Materialize only captured, verified bytes in a fresh private compiler input directory.
$compileDirectory=Join-Path ([IO.Path]::GetDirectoryName($output)) ('wix-inputs-'+[Guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($compileDirectory)
foreach($name in $requiredNames){[IO.File]::WriteAllBytes((Join-Path $compileDirectory $name),$snapshots[$name])}
function Assert-CompilerInputs {
 foreach($name in $requiredNames){
  if((Get-FileHash -LiteralPath (Join-Path $compileDirectory $name) -Algorithm SHA256).Hash.ToLowerInvariant() -cne $stageReceipt.files.$name.sha256){throw "Bound compiler input changed: $name"}
 }
}
# WiX compiles installer authoring; this script never invokes Windows Installer.
Push-Location -LiteralPath $compileDirectory
try {
 Assert-CompilerInputs
 & $WixExecutable build -acceptEula wix7 --nologo -arch $Architecture -intermediateFolder (Join-Path $compileDirectory 'wix-intermediates') -o $output (Join-Path $compileDirectory 'package.wxs')
 if($LASTEXITCODE -ne 0){throw "WiX failed with exit $LASTEXITCODE"}
 Assert-CompilerInputs
} finally {Pop-Location}
if($CertificateThumbprint){
 $signed=[IO.Path]::Combine([IO.Path]::GetDirectoryName($output),[IO.Path]::GetFileNameWithoutExtension($output)+'.signed.msi')
 $sha=(Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash.ToLowerInvariant()
 $signingParameters=@{InputArtifact=$output;ExpectedSha256=$sha;OutputArtifact=$signed;CertificateThumbprint=$CertificateThumbprint;ExplicitSignRelease=$true}
 if($TimestampUrl){$signingParameters.TimestampUrl=$TimestampUrl}
 & "$PSScriptRoot/sign_windows_artifact.ps1" @signingParameters
}
