#Requires -Version 7.2
# 对所有自定义 Rust 与 Cargo.toml 做原始禁用 API 审计（覆盖全部 20+ 项内存/注入/钩子/隐藏捕获词条）。
$ErrorActionPreference = 'Stop'
$words = @(
  'OpenProcess', 'ReadProcessMemory', 'WriteProcessMemory', 'CreateRemoteThread', 'VirtualAllocEx',
  'NtReadVirtualMemory', 'NtOpenProcess', 'ZwReadVirtualMemory', 'hudhook', 'retour',
  'minhook', 'detours', 'SetWindowsHookEx', 'SendInput', 'mouse_event',
  'keybd_event', 'SetWindowDisplayAffinity', 'WDA_EXCLUDEFROMCAPTURE', 'graphicsCaptureWithoutBorder',
  'NtWriteVirtualMemory', 'ZwWriteVirtualMemory', 'CreateRemoteThreadEx', 'QueueUserAPC', 'NtCreateThreadEx'
)
Set-Location -LiteralPath (Resolve-Path (Join-Path $PSScriptRoot '../..'))
$roots = @('extensions/lastseen', 'src-tauri/src/ext_lastseen.rs', 'src-tauri/src/app.rs',
           'src-tauri/src/updater.rs', 'src-tauri/Cargo.toml', 'Cargo.toml')
$files = @()
foreach ($r in $roots) {
  if (!(Test-Path -LiteralPath $r)) { throw "缺少审计目标 $r" }
  if (Test-Path -LiteralPath $r -PathType Leaf) { $files += Get-Item -LiteralPath $r }
  elseif (Test-Path -LiteralPath $r -PathType Container) {
    $files += Get-ChildItem -LiteralPath $r -Recurse -File | Where-Object { $_.Extension -eq '.rs' -or $_.Name -eq 'Cargo.toml' }
  }
}
$hits = @()
foreach ($f in $files) {
  $lines = [IO.File]::ReadAllLines($f.FullName)
  for ($i = 0; $i -lt $lines.Count; $i++) {
    foreach ($w in $words) {
      if ($lines[$i].IndexOf($w, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
        $hits += [pscustomobject]@{ file = $f.FullName; line = $i + 1; token = $w; text = $lines[$i].Trim() }
      }
    }
  }
}
$result = [pscustomobject]@{
  scanned_files = $files.Count
  files = @($files | ForEach-Object { [IO.Path]::GetRelativePath($PWD.Path, $_.FullName).Replace('\','/') } | Sort-Object)
  tokens = $words
  token_count = $words.Count
  raw_hits = $hits.Count
  effective_hits = $hits.Count
  hits = $hits
}
$result | ConvertTo-Json -Depth 4
if ($hits.Count) { exit 1 }
