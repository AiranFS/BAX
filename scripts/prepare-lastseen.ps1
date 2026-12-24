<#
.SYNOPSIS
  准备 lastseen 扩展所需的 Windows x64 ONNX Runtime DirectML 运行库到 .local/runtime。
.DESCRIPTION
  从 PyPI 官方固定 URL 下载 onnxruntime-directml==1.22.0 (win_amd64)，强校验 SHA256，
  提取 DirectML.dll、onnxruntime.dll、onnxruntime_providers_shared.dll 及许可证文本到 .local/runtime。
  已存在完整 DLL 时幂等跳过，不重复联网。
#>
param(
  [string]$OutDir = '',
  [switch]$Force
)

$ErrorActionPreference = 'Stop'
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if ([string]::IsNullOrWhiteSpace($OutDir)) {
  $OutDir = Join-Path $RepoRoot '.local\runtime'
}
$WheelDir = Join-Path $RepoRoot '.local\wheels'
$WheelName = 'onnxruntime_directml-1.22.0-cp313-cp313-win_amd64.whl'
$WheelUrl = 'https://files.pythonhosted.org/packages/c5/98/373529d796b7ff02f1c1536c6e182460a0d0a1c4979a438434f95d63f8ee/onnxruntime_directml-1.22.0-cp313-cp313-win_amd64.whl'
$ExpectedSha256 = '35CDE5043450CAB642AC71A1EC7BDED58E5ED5DCC867930A179CC48A501AF235'

$Expected = @{
  'onnxruntime.dll' = '3E4CFDF9C0ACE66E52748A70B3DAE8336CCD319B11053D4E15B38992ECA667CD'
  'DirectML.dll' = '9608F6CA31BBB76B28688FC2D552FA3187ACC19BC1BC62848275111DE5B25F6E'
  'onnxruntime_providers_shared.dll' = '104F52D7FB37A7F47031FEFAEFCCBE3438597009A2A1E3A4F419FEC7AE3D231D'
  'ONNXRUNTIME-LICENSE.txt' = 'C250D6278F0B47A6439FB7592B08B58A55EB9F535AA49A1DB63211C3F982B674'
  'ONNXRUNTIME-ThirdPartyNotices.txt' = 'E00F828E0A33DE591A355AE6606D2625F5758DA7D2C844DB7821C9DD3E3647B6'
}
$RequiredFiles = $Expected.Keys
function Test-RuntimeFile([string]$Name) {
  $dest = Join-Path $OutDir $Name
  (Test-Path -LiteralPath $dest -PathType Leaf) -and ((Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash -eq $Expected[$Name])
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
New-Item -ItemType Directory -Force -Path $WheelDir | Out-Null

$allPresent = $true
foreach ($f in $RequiredFiles) {
  if (-not (Test-RuntimeFile $f)) {
    $allPresent = $false
    break
  }
}

if ($allPresent -and -not $Force) {
  Write-Host "[prepare-lastseen] 运行库已就绪: $OutDir"
  exit 0
}

$WheelPath = Join-Path $WheelDir $WheelName
$needDownload = $true
if ((Test-Path $WheelPath) -and -not $Force) {
  $existingHash = (Get-FileHash -Path $WheelPath -Algorithm SHA256).Hash.ToUpperInvariant()
  if ($existingHash -eq $ExpectedSha256) {
    $needDownload = $false
  } else {
    Write-Warning "[prepare-lastseen] 本地缓存哈希不匹配，重新下载"
    Remove-Item -Force $WheelPath
  }
}

if ($needDownload) {
  Write-Host "[prepare-lastseen] 下载 $WheelName ..."
  $tmpPath = "$WheelPath.tmp"
  if (Test-Path $tmpPath) { Remove-Item -Force $tmpPath }
  $ProgressPreference = 'SilentlyContinue'
  Invoke-WebRequest -Uri $WheelUrl -OutFile $tmpPath -UseBasicParsing
  $actualHash = (Get-FileHash -Path $tmpPath -Algorithm SHA256).Hash.ToUpperInvariant()
  if ($actualHash -ne $ExpectedSha256) {
    Remove-Item -Force $tmpPath -ErrorAction SilentlyContinue
    throw "[prepare-lastseen] SHA256 校验失败: 期望 $ExpectedSha256 实际 $actualHash"
  }
  Move-Item -Force $tmpPath $WheelPath
}

Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::OpenRead($WheelPath)
try {
  foreach ($entry in $zip.Entries) {
    $destName = $null
    if ($entry.FullName -match '^onnxruntime/capi/[^/]+\.dll$') {
      $destName = [System.IO.Path]::GetFileName($entry.FullName)
    } elseif ($entry.FullName -eq 'onnxruntime/LICENSE') {
      $destName = 'ONNXRUNTIME-LICENSE.txt'
    } elseif ($entry.FullName -eq 'onnxruntime/ThirdPartyNotices.txt') {
      $destName = 'ONNXRUNTIME-ThirdPartyNotices.txt'
    }
    if ($null -ne $destName -and $Expected.ContainsKey($destName)) {
      $destPath = Join-Path $OutDir $destName
      [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $destPath, $true)
    }
  }
} finally {
  $zip.Dispose()
}

foreach ($f in $RequiredFiles) {
  $p = Join-Path $OutDir $f
  if (-not (Test-RuntimeFile $f)) {
    throw "[prepare-lastseen] 运行库缺失或校验失败: $p"
  }
}

Write-Host "[prepare-lastseen] 提取完成: $OutDir"
