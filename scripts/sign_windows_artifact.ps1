param(
 [Parameter(Mandatory=$true)][string]$InputArtifact,
 [Parameter(Mandatory=$true)][ValidatePattern('^[0-9a-f]{64}$')][string]$ExpectedSha256,
 [Parameter(Mandatory=$true)][string]$OutputArtifact,
 [Parameter(Mandatory=$true)][ValidatePattern('^[0-9a-fA-F]{40}$')][string]$CertificateThumbprint,
 [Parameter(Mandatory=$true)][switch]$ExplicitSignRelease,
 [string]$TimestampUrl,
 [string]$SignToolExecutable='signtool.exe'
)
$ErrorActionPreference='Stop'
if(!$ExplicitSignRelease){throw 'Explicit release signing required; no automatic credential use'}
$inputPath=(Resolve-Path -LiteralPath $InputArtifact).Path
$output=[IO.Path]::GetFullPath($OutputArtifact)
if([IO.Path]::GetExtension($inputPath) -notin @('.exe','.msi')){throw 'Only explicit EXE/MSI release artifacts are supported'}
if([IO.Path]::GetExtension($output) -ne [IO.Path]::GetExtension($inputPath)){throw 'Signed copy must retain the artifact type'}
if(Test-Path -LiteralPath $output){throw 'Refusing to replace any existing output'}
if((Get-FileHash -LiteralPath $inputPath -Algorithm SHA256).Hash.ToLowerInvariant() -cne $ExpectedSha256){throw 'Pinned unsigned artifact changed'}
$parameters=@('sign','/sha1',$CertificateThumbprint,'/fd','SHA256')
if($TimestampUrl){
 $timestamp=[Uri]$TimestampUrl
 if(!$timestamp.IsAbsoluteUri -or $timestamp.Scheme -cne 'https'){throw 'Timestamp endpoint must be an explicit HTTPS URL'}
 $parameters+=@('/tr',$timestamp.AbsoluteUri,'/td','SHA256')
}
# Preserve the immutable build artifact; all signing happens on this new copy.
Copy-Item -LiteralPath $inputPath -Destination $output
if((Get-FileHash -LiteralPath $inputPath -Algorithm SHA256).Hash.ToLowerInvariant() -cne $ExpectedSha256){throw 'Unsigned source changed during copy; no signing credentials used'}
if((Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash.ToLowerInvariant() -cne $ExpectedSha256){throw 'Copied output does not match pinned unsigned bytes; no signing credentials used'}
& $SignToolExecutable @parameters $output
if($LASTEXITCODE -ne 0){throw "Signing failed with exit $LASTEXITCODE; copied artifact is retained for diagnosis"}
& $SignToolExecutable verify /pa /all $output
if($LASTEXITCODE -ne 0){throw "Authenticode verification failed with exit $LASTEXITCODE"}
if((Get-FileHash -LiteralPath $inputPath -Algorithm SHA256).Hash.ToLowerInvariant() -cne $ExpectedSha256){throw 'Unsigned input changed during signing'}
$receipt=@{unsigned_path=$inputPath;unsigned_sha256=$ExpectedSha256;signed_path=$output;signed_sha256=(Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash.ToLowerInvariant();certificate_thumbprint=$CertificateThumbprint;authenticode_verify_exit=0;installed=$false;source_input_preserved=$true}
$receipt | ConvertTo-Json | Set-Content -LiteralPath ($output+'.signing.json') -Encoding utf8
