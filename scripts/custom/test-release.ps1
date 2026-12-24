#Requires -Version 7.2
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$root = Join-Path $repo ('.local/sync-test/' + [guid]::NewGuid().ToString('N'))
$env:GIT_CONFIG_GLOBAL = Join-Path $root 'gitconfig'
$env:GIT_CONFIG_NOSYSTEM = '1'
$env:GIT_ALLOW_PROTOCOL = 'file'
$env:GIT_AUTHOR_NAME = $env:GIT_COMMITTER_NAME = 'fixture'
$env:GIT_AUTHOR_EMAIL = $env:GIT_COMMITTER_EMAIL = 'fixture' + '@' + 'example.invalid'
$env:GITHUB_REPOSITORY = 'AiranFS/BAX'
New-Item -ItemType Directory $root | Out-Null
function Check($ok, $label) {
    if (!$ok) { throw "检查失败 $label" }
    Write-Host "PASS $label"
}
function Plan([string]$json) {
    $json | Set-Content releases.json
    & "$PSScriptRoot/release-plan.ps1" -Sha $sha -Version 1.0.1 -Releases releases.json
}
function Expect-Error([string]$json, [string]$reason) {
    try { Plan $json | Out-Null } catch { Check ($_.Exception.Message -match $reason) $reason; return }
    throw "未拦截 $reason"
}
Push-Location $root
try {
    git init -q -b custom/main
    if ($LASTEXITCODE) { throw 'git init' }
    $sha = git commit-tree (git write-tree) -m fixture
    git update-ref HEAD $sha
    git update-ref refs/remotes/origin/custom/main $sha
    git tag v1.0.1 $sha
    New-Item -Type Directory src-tauri,.local/runtime,extensions/lastseen/models | Out-Null
    '{"version":"1.0.1"}' | Set-Content package.json
    '{"version":"1.0.1","plugins":{"updater":{"pubkey":"fixture","endpoints":["https://github.com/AiranFS/BAX/releases/latest/download/latest.json"]}}}' | Set-Content src-tauri/tauri.conf.json
    $first = Plan '[[]]'
    Check ($first.Publish -and !$first.Previous -and $first.Tag -ceq 'custom-v1.0.1') '首次 1.0.1 无基线'
    $upgrade = Plan '[[{"tag_name":"custom-v0.9.9"},{"tag_name":"v1.0.1"}],[{"tag_name":"custom-v1.0.0"},{"tag_name":"custom-v1.0.2","prerelease":true}]]'
    Check ($upgrade.Publish -and $upgrade.Previous -ceq '1.0.0') '跨分页选取最高定制稳定版'
    Expect-Error '[[{"tag_name":"custom-v1.0.2"}]]' '更高版本'
    Expect-Error '[[{"tag_name":"custom-v1.0.1","draft":true}]]' '同名草稿'
    Expect-Error '[[{"tag_name":"custom-v1.0.1"}]]' '定制标签'
    git tag custom-v1.0.1 $sha
    $exists = Plan '[[{"tag_name":"custom-v1.0.1"}]]'
    Check (!$exists.Publish) '已有正式 Release 幂等'
    $folder = 'BAX_1.0.1_x64-portable'
    New-Item -Type Directory "fixture/$folder" | Out-Null
    foreach ($file in 'bax-app.exe','bax-game-watch.exe','bax.portable') { 'test' | Set-Content "fixture/$folder/$file" }
    [IO.Compression.ZipFile]::CreateFromDirectory((Resolve-Path fixture), (Join-Path $root 'portable.zip'))
    foreach ($file in 'DirectML.dll','onnxruntime.dll','onnxruntime_providers_shared.dll','ONNXRUNTIME-LICENSE.txt','ONNXRUNTIME-ThirdPartyNotices.txt') { $file | Set-Content ".local/runtime/$file" }
    'fixture-model' | Set-Content 'extensions/lastseen/models/lastseen.onnx'
    & "$PSScriptRoot/portable-resources.ps1" -Version '1.0.1' -Zip portable.zip
    $z = [IO.Compression.ZipFile]::OpenRead((Resolve-Path portable.zip))
    try { Check ($z.Entries.Count -eq 9 -and $z.GetEntry("$folder/models/lastseen.onnx")) 'ZIP 的三项原文件、DLL、许可与模型路径及哈希' }
    finally { $z.Dispose() }
} finally { Pop-Location }
