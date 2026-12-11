param([string]$CandidateScripts=$PSScriptRoot,[string]$ReportPath)
$ErrorActionPreference='Stop'
foreach($inertModule in @('Microsoft.PowerShell.Utility','Microsoft.PowerShell.Management')){
 Import-Module ([IO.Path]::Combine($PSHOME,'Modules',$inertModule,$inertModule+'.psd1')) -ErrorAction Stop
}
$inertTempBase=[IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$inertRoot=[IO.Path]::GetFullPath((Join-Path $inertTempBase ('OpenApp-installer-inert-'+[Guid]::NewGuid().ToString('N'))))
if(!$inertRoot.StartsWith($inertTempBase.TrimEnd('\')+'\',[StringComparison]::OrdinalIgnoreCase)){throw 'Fixture path outside intended temp root'}
[void][IO.Directory]::CreateDirectory($inertRoot)
$inertCases=@();$global:OpenAppInstallerMockWixCalls=0;$global:OpenAppInstallerMockSignCalls=0
function Inert-Sha([byte[]]$Bytes) {
 $hash=[Security.Cryptography.SHA256]::Create()
 try {return ([BitConverter]::ToString($hash.ComputeHash($Bytes))).Replace('-','').ToLowerInvariant()}
 finally {$hash.Dispose()}
}
function New-InertStage([string]$Name) {
 $directory=Join-Path $inertRoot $Name;[void][IO.Directory]::CreateDirectory($directory)
 $payload=[Text.Encoding]::UTF8.GetBytes('inert-payload-A')
 $metadata=@{package='hello-window';architecture='x64';binary_sha256=(Inert-Sha $payload)}
 $files=@{'hello-window.exe'=$payload;'LICENSE.txt'=[Text.Encoding]::UTF8.GetBytes('fixture-license');'openapp.ico'=[Text.Encoding]::UTF8.GetBytes('fixture-icon');'package.wxs'=[Text.Encoding]::UTF8.GetBytes('inert-authoring-A');'package-manifest.json'=[Text.Encoding]::UTF8.GetBytes(($metadata|ConvertTo-Json -Compress))}
 $entries=@{}
 foreach($name in $files.Keys){[IO.File]::WriteAllBytes((Join-Path $directory $name),$files[$name]);$entries[$name]=@{sha256=(Inert-Sha $files[$name]);bytes=$files[$name].Length}}
 $receipt=@{schema_version=1;package='hello-window';architecture='x64';installer_source_generated=$true;files=$entries}
 $raw=[Text.Encoding]::UTF8.GetBytes(($receipt|ConvertTo-Json -Depth 6 -Compress));[IO.File]::WriteAllBytes((Join-Path $directory 'stage-review.json'),$raw)
 return @{directory=$directory;receipt_sha256=(Inert-Sha $raw);files=$files}
}
function Invoke-InertWix {
 $ToolArguments=$args
 $global:OpenAppInstallerMockWixCalls++
 $eulaFlags=@($ToolArguments | Where-Object {$_ -ceq '-acceptEula'})
 if($eulaFlags.Count -ne 1 -or $ToolArguments[0] -cne 'build' -or $ToolArguments[1] -cne '-acceptEula' -or $ToolArguments[2] -cne 'wix7'){throw 'Exactly one per-build WiX 7 acceptance flag required'}
 $global:OpenAppInstallerMockWixArguments=@($ToolArguments)
 $source=$ToolArguments[-1]
 if([IO.File]::ReadAllText($source) -cne 'inert-authoring-A'){throw 'Compiler consumed changed authoring'}
 if([IO.File]::ReadAllText((Join-Path ([IO.Path]::GetDirectoryName($source)) 'openapp.ico')) -cne 'fixture-icon'){throw 'Compiler consumed changed icon'}
 # A changed original staging file cannot change the private copied compiler inputs.
 if($global:OpenAppInstallerMockMutateStage){[IO.File]::WriteAllText((Join-Path $global:OpenAppInstallerMockMutateStage 'package.wxs'),'changed-original-staging')}
 $global:LASTEXITCODE=0
}
function Invoke-InertSignTool {
 $ToolArguments=$args
 $global:OpenAppInstallerMockSignCalls++;$global:LASTEXITCODE=0
}
try {
 $global:OpenAppInstallerMockWixCalls=0;$failed=$false
 try {& (Join-Path $CandidateScripts 'build_windows_installer.ps1') -StageDirectory (Join-Path $inertRoot 'nonexistent') -StageReceiptSha256 ('0'*64) -Architecture x64 -OutputMsi (Join-Path $inertRoot 'no-accept.msi') -WixExecutable Invoke-InertWix -WixMajorVersion 7}
 catch {if($_.Exception.Message -cnotlike '*Explicit owner WiX 7 EULA acceptance required*'){throw};$failed=$true}
 if(!$failed -or $global:OpenAppInstallerMockWixCalls -ne 0){throw 'No-acceptance path invoked tool mock'}
 $inertCases+=@{case='no acceptance refuses before any tool or version call';mock_tool_calls=0}
 $failed=$false
 try {& (Join-Path $CandidateScripts 'build_windows_installer.ps1') -StageDirectory (Join-Path $inertRoot 'nonexistent') -StageReceiptSha256 ('0'*64) -Architecture x64 -OutputMsi (Join-Path $inertRoot 'wrong-major.msi') -WixExecutable Invoke-InertWix -AcceptWix7Eula -WixMajorVersion 6}
 catch {if($_.Exception.Message -cnotlike '*supports only the pinned WiX 7 major*'){throw};$failed=$true}
 if(!$failed -or $global:OpenAppInstallerMockWixCalls -ne 0){throw 'Other major reached tool mock'}
 $inertCases+=@{case='wrong configured major refuses before any tool call';mock_tool_calls=0}
 foreach($changedName in @('package.wxs','openapp.ico','package-manifest.json','hello-window.exe','LICENSE.txt','stage-review.json')){
  $fixture=New-InertStage ('changed-'+$changedName.Replace('.','-'))
  [IO.File]::AppendAllText((Join-Path $fixture.directory $changedName),'changed')
  $global:OpenAppInstallerMockWixCalls=0;$failed=$false
  try {& (Join-Path $CandidateScripts 'build_windows_installer.ps1') -StageDirectory $fixture.directory -StageReceiptSha256 $fixture.receipt_sha256 -Architecture x64 -OutputMsi (Join-Path $fixture.directory 'output.msi') -WixExecutable Invoke-InertWix -AcceptWix7Eula -WixMajorVersion 7}
  catch {$failed=$true}
  if(!$failed -or $global:OpenAppInstallerMockWixCalls -ne 0){throw "Changed input reached compiler mock: $changedName"}
  $inertCases+=@{case="changed $changedName refused";mock_compile_calls=0}
 }
 $fixture=New-InertStage 'positive-copy';$global:OpenAppInstallerMockMutateStage=$fixture.directory;$global:OpenAppInstallerMockWixCalls=0
 & (Join-Path $CandidateScripts 'build_windows_installer.ps1') -StageDirectory $fixture.directory -StageReceiptSha256 $fixture.receipt_sha256 -Architecture x64 -OutputMsi (Join-Path $fixture.directory 'output.msi') -WixExecutable Invoke-InertWix -AcceptWix7Eula -WixMajorVersion 7
 if($global:OpenAppInstallerMockWixCalls -ne 1){throw 'Bound compiler input positive mock did not run exactly once'}
 $inertCases+=@{case='private copied inputs remain bound; exactly one -acceptEula wix7 build flag';mock_compile_calls=1;actual_mock_arguments=$global:OpenAppInstallerMockWixArguments}
 $global:OpenAppInstallerMockMutateStage=$null
 $fixture=New-InertStage 'wrong-architecture';$global:OpenAppInstallerMockWixCalls=0;$failed=$false
 try {& (Join-Path $CandidateScripts 'build_windows_installer.ps1') -StageDirectory $fixture.directory -StageReceiptSha256 $fixture.receipt_sha256 -Architecture x86 -OutputMsi (Join-Path $fixture.directory 'output.msi') -WixExecutable Invoke-InertWix -AcceptWix7Eula -WixMajorVersion 7}
 catch {$failed=$true}
 if(!$failed -or $global:OpenAppInstallerMockWixCalls -ne 0){throw 'Wrong architecture reached compiler mock'}
 $inertCases+=@{case='architecture mismatch refused';mock_compile_calls=0}
 # Corrupt the copied output while preserving source A; no real signer or key is touched.
 function Copy-Item {
  param([string]$LiteralPath,[string]$Destination)
  [IO.File]::WriteAllText($Destination,'inert-copy-B')
 }
 $source=Join-Path $inertRoot 'unsigned.exe';[IO.File]::WriteAllText($source,'inert-unsigned-A')
 $sourceHash=(Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash.ToLowerInvariant();$global:OpenAppInstallerMockSignCalls=0;$failed=$false
 try {& (Join-Path $CandidateScripts 'sign_windows_artifact.ps1') -InputArtifact $source -ExpectedSha256 $sourceHash -OutputArtifact (Join-Path $inertRoot 'signed-copy.exe') -CertificateThumbprint ('1'*40) -ExplicitSignRelease -SignToolExecutable Invoke-InertSignTool}
 catch {$failed=$true}
 if(!$failed -or $global:OpenAppInstallerMockSignCalls -ne 0){throw 'Unpinned copied bytes reached signing mock'}
 $inertCases+=@{case='changed copied output refused before signer mock';mock_sign_calls=0}
 Remove-Item -LiteralPath Function:Copy-Item
 $report=@{status='PASS';cases=$inertCases;actual_WiX_calls=0;actual_signing_calls=0;credentials_used=$false;GUI_calls=0;fixture_only=$true}
 if($ReportPath){$report|ConvertTo-Json -Depth 6|Set-Content -LiteralPath $ReportPath -Encoding utf8}
 $report|ConvertTo-Json -Depth 6
} finally {
 $checkedRoot=[IO.Path]::GetFullPath($inertRoot)
 if(!$checkedRoot.StartsWith($inertTempBase.TrimEnd('\')+'\',[StringComparison]::OrdinalIgnoreCase) -or [IO.Path]::GetFileName($checkedRoot) -cnotmatch '^OpenApp-installer-inert-[0-9a-f]{32}$'){throw 'Unsafe fixture cleanup path'}
 if(Test-Path -LiteralPath $checkedRoot){Remove-Item -LiteralPath $checkedRoot -Recurse}
}
