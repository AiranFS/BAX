#Requires -Version 7.2
# 在标准 Portable 输出的唯一顶层文件夹中补齐安装版同路径资源。
param([Parameter(Mandatory)][string]$Version, [Parameter(Mandatory)][string]$Zip)
$ErrorActionPreference = 'Stop'
if ($Version -cnotmatch '^\d+\.\d+\.\d+\z') { throw '版本格式错误' }
$prefix = "BAX_${Version}_x64-portable/"
$runtime = '.local/runtime'
$files = [ordered]@{ 'models/lastseen.onnx' = 'extensions/lastseen/models/lastseen.onnx' }
foreach ($name in @('DirectML.dll','onnxruntime.dll','onnxruntime_providers_shared.dll','ONNXRUNTIME-LICENSE.txt','ONNXRUNTIME-ThirdPartyNotices.txt')) {
    $files[$name] = Join-Path $runtime $name
}
foreach ($source in $files.Values) { if ((Get-Item -LiteralPath $source).Length -lt 1) { throw "空资源 $source" } }
$archive = [IO.Compression.ZipFile]::Open((Resolve-Path -LiteralPath $Zip), 'Update')
try {
    foreach ($name in @('bax-app.exe','bax-game-watch.exe','bax.portable')) {
        if (!$archive.GetEntry($prefix + $name)) { throw "便携包缺少 $name" }
    }
    foreach ($file in $files.GetEnumerator()) {
        $path = $prefix + $file.Key
        if ($archive.GetEntry($path)) { throw "便携资源重名 $path" }
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, (Resolve-Path -LiteralPath $file.Value), $path)
    }
} finally { $archive.Dispose() }
$archive = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $Zip))
try {
    foreach ($file in $files.GetEnumerator()) {
        $stream = $archive.GetEntry($prefix + $file.Key).Open()
        try {
            if ((Get-FileHash -InputStream $stream).Hash -ne (Get-FileHash -LiteralPath $file.Value).Hash) { throw "ZIP 资源不匹配 $($file.Key)" }
        } finally { $stream.Dispose() }
    }
} finally { $archive.Dispose() }
