#Requires -Version 7.2
<#
  本地在干净的 custom/main 执行 ./scripts/sync-upstream.ps1，默认只更新本地。
  -Preview 只抓取并预检；-Push 同时推送 Fork；-Cloud 仅供同步工作流。
  所有合并在 Git 对象库完成，写凭据所在的任务始终运行旧的受信脚本。
#>
[CmdletBinding()]
param([switch]$Preview, [switch]$Push, [switch]$Cloud)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$stable = '(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)'
$versionFiles = @('Cargo.toml','package.json','package-lock.json','src-tauri/tauri.conf.json','Cargo.lock')

function GitLine {
    $result = & git -c core.quotepath=false -c core.hooksPath=/dev/null @args
    if ($LASTEXITCODE) { throw "Git 操作失败 ($LASTEXITCODE): $($args[0])" }
    $result
}
function Test-Ancestor($older, $newer) {
    & git merge-base --is-ancestor $older $newer
    if ($LASTEXITCODE -gt 1) { throw '祖先关系检查失败' }
    $LASTEXITCODE -eq 0
}
function Read-TreeFile($tree, $file) {
    (GitLine show "$($tree):$file") -join [Environment]::NewLine
}
function Get-ReleaseVersion($tree) {
    $package = (Read-TreeFile $tree 'package.json' | ConvertFrom-Json -AsHashtable).version
    $config = (Read-TreeFile $tree 'src-tauri/tauri.conf.json' | ConvertFrom-Json -AsHashtable).version
    $cargo = Read-TreeFile $tree 'Cargo.toml'
    if ($package -isnot [string] -or $package -cnotmatch "^$stable\z" -or $config -cne $package -or
        $cargo -cnotmatch '(?ms)^\[workspace\.package\]\s*(?:(?!^\[).)*?^version\s*=\s*"([^"]+)"\s*$' -or
        $Matches[1] -cne $package) { throw 'Cargo、Tauri、npm 版本必须一致且为纯 X.Y.Z' }
    $package
}
function Stop-Sync([string]$message, [string[]]$files) {
    $names = @($files | Sort-Object -Unique | ForEach-Object { '    ' + ($_ -replace '[\x00-\x1f\x7f]', '?') })
    $body = (@($message, "upstream/main = $upstream", "custom/main = $custom", '') + $names) -join [Environment]::NewLine
    if ($Cloud) {
        $notice = Join-Path $env:RUNNER_TEMP 'sync-conflict.txt'
        $body.Substring(0,[Math]::Min(60000,$body.Length)) | Set-Content -LiteralPath $notice -Encoding utf8
        'blocked=true' >> $env:GITHUB_OUTPUT
        throw $message
    }
    throw $body
}
function Get-TagMap($prefix) {
    $map = [Collections.Generic.Dictionary[string,string]]::new([StringComparer]::Ordinal)
    foreach ($ref in (GitLine for-each-ref '--format=%(objectname) %(refname)' $prefix)) {
        $sha, $name = $ref.Split(' ', 2)
        $name = $name.Substring($prefix.Length)
        if ($name -cmatch "^(?:custom-)?v$stable\z") { $map[$name] = $sha }
    }
    $map
}
function Get-SensitiveChanges($base, $tip) {
    # 禁止重命名隐藏删除或大小写替换。变动后必须在 custom/main 人工审核并合并。
    $sensitive = @()
    foreach ($path in (GitLine diff --no-renames --name-only $base $tip --)) {
        if ($path -in @('package.json','src-tauri/tauri.conf.json')) {
            try {
                $a = Read-TreeFile $base $path | ConvertFrom-Json -AsHashtable
                $b = Read-TreeFile $tip $path | ConvertFrom-Json -AsHashtable
                $a.Remove('version'); $b.Remove('version')
                if (($a | ConvertTo-Json -Depth 100 -Compress) -ceq ($b | ConvertTo-Json -Depth 100 -Compress)) { continue }
            } catch {
                # 删除、替换为符号链接或无效 JSON 也必须进入人工审核清单。
                $sensitive += $path
                continue
            }
        }
        if ($path -match '^"|^(?:\.github|\.cargo|scripts|extensions/lastseen)/|^(?:package\.json|\.npmrc|\.gitattributes|\.gitmodules|rust-toolchain.*)$|(?:^|/)build\.rs$|^src-tauri/(?:tauri.*\.json|examples/verify-|src/updater(?:/|\.rs))|\.(?:ps1|cmd|bat|sh|nsh|nsi|psm1)$') {
            $sensitive += $path
        }
    }
    $sensitive
}
function Align-Version($tree, $target) {
    # 只更新根版本、锁文件根包与本地 Rust 包；不运行上游的 npm/cargo 脚本。
    $old = Get-ReleaseVersion $tree
    if ([version]$old -gt [version]$target) { throw '拒绝回退版本' }
    $dir = Join-Path (GitLine rev-parse --absolute-git-dir) ('sync-' + [guid]::NewGuid().ToString('N'))
    $previous = $env:GIT_INDEX_FILE
    New-Item -ItemType Directory $dir | Out-Null
    try {
        $env:GIT_INDEX_FILE = Join-Path $dir 'index'
        GitLine read-tree $tree
        foreach ($path in $versionFiles) {
            $original = (GitLine show "$($tree):$path") -join "`n"
            $text = $original
            if ($path -eq 'Cargo.lock') {
                $text = [regex]::Replace($text, '(?ms)^\[\[package\]\].*?(?=^\[\[package\]\]|\z)', {
                    param($part)
                    if ($part.Value -cmatch '(?m)^source = ') { return $part.Value }
                    return $part.Value -creplace '(?m)^version = "[^"]+"$', ('version = "' + $target + '"')
                })
            } elseif ($path -eq 'Cargo.toml') {
                $text = [regex]::Replace($text, '(?ms)(^\[workspace\.package\]\s*(?:(?!^\[).)*?^version\s*=\s*")[^"]+"', ('${1}' + $target + '"'))
            } else {
                $root = $text | ConvertFrom-Json -AsHashtable
                $count = if ($path -eq 'package-lock.json') { 2 } else { 1 }
                if ($count -eq 2 -and (!$root.packages.Contains('') -or !$root.packages[''].version)) { throw 'npm lock 缺少根包版本' }
                $text = ([regex]'(?m)^(\s*"version"\s*:\s*")[^"]+"').Replace($text, ('${1}' + $target + '"'), $count)
                $checked = $text | ConvertFrom-Json -AsHashtable
                if ($checked.version -cne $target -or ($count -eq 2 -and $checked.packages[''].version -cne $target)) { throw '版本字段顺序异常' }
            }
            if ($text -cne $original) {
                $tmp = Join-Path $dir 'data'
                [IO.File]::WriteAllText($tmp, $text + "`n")
                $blob = GitLine hash-object -w -- $tmp
                GitLine update-index --cacheinfo "100644,$blob,$path"
            }
        }
        GitLine write-tree
    } finally {
        $env:GIT_INDEX_FILE = $previous
        Remove-Item -LiteralPath $dir -Recurse -Force
    }
}

Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    if ($Cloud) {
        if ($env:GITHUB_REPOSITORY -cne 'AiranFS/BAX' -or $env:GITHUB_REF -cne 'refs/heads/custom/main' -or
            $env:GITHUB_EVENT_NAME -notin @('schedule','workflow_dispatch') -or !$env:GITHUB_OUTPUT) { throw '异常的同步上下文' }
        $Push = $true
    } elseif ((GitLine branch --show-current) -cne 'custom/main' -or (GitLine status --porcelain)) {
        throw '请先切到干净的 custom/main，保留全部本地改动后再同步'
    }
    $head = GitLine rev-parse HEAD
    $custom = $head
    $source = if ($Cloud) { 'https://github.com/JohnJinHM/BAX.git' } else { 'upstream' }
    $auth = if ($Cloud) { @('-c','credential.helper=','-c','credential.helper=!gh auth git-credential') } else { @() }
    GitLine fetch --atomic --no-tags --prune $source '+refs/heads/main:refs/bax/source/main' '+refs/tags/v*:refs/bax/upstream/v*'
    $upstream = GitLine rev-parse refs/bax/source/main
    $main = $null
    if (!$Cloud) {
        $main = git rev-parse --verify --quiet refs/heads/main
        if ($LASTEXITCODE -gt 1) { throw '读取本地 main 失败' }
        if (GitLine worktree list --porcelain | Where-Object { $_ -ceq 'branch refs/heads/main' }) { throw 'main 正在另一工作树使用' }
    }
    if ($Cloud -or $Push) {
        if ($Cloud -and (GitLine config --get remote.origin.url) -cnotin @('https://github.com/AiranFS/BAX','https://github.com/AiranFS/BAX.git')) { throw '异常的 Fork 地址' }
        GitLine @auth fetch --atomic --no-tags --prune origin '+refs/heads/*:refs/bax/origin/*' '+refs/tags/*:refs/bax/tags/*'
        $remoteCustom = GitLine rev-parse 'refs/bax/origin/custom/main'
        if ($Cloud -and ($remoteCustom -cne $head -or $env:GITHUB_SHA -cne $head)) { throw 'custom/main 已移动，请重跑' }
        if (!(Test-Ancestor $remoteCustom $head)) { throw '本地 custom/main 落后或分叉，请先同步 Fork' }
        $remoteMain = GitLine rev-parse 'refs/bax/origin/main'
        if (!(Test-Ancestor $remoteMain $upstream)) { Stop-Sync 'Fork main 无法快进' @('refs/heads/main') }
        $remoteTags = Get-TagMap 'refs/bax/tags/'
    } else { $remoteTags = @{} }
    if ($main -and !(Test-Ancestor $main $upstream)) { Stop-Sync '本地 main 无法快进' @('refs/heads/main') }
    $localTags = Get-TagMap 'refs/tags/'
    $tags = Get-TagMap 'refs/bax/upstream/'
    $versions = @($tags.Keys | Where-Object { $_ -cmatch "^v$stable\z" } | Sort-Object { [version]$_.Substring(1) } -Descending)
    $refspecs = @()
    foreach ($tag in $versions) {
        foreach ($existing in @($localTags,$remoteTags)) {
            if ($existing[$tag] -and $existing[$tag] -cne $tags[$tag]) { Stop-Sync '上游标签发生重写' @("refs/tags/$tag") }
        }
        # 本地用户凭据推送 v* 会触发上游标签自带的历史工作流，仅允许默认 Actions token 镜像标签。
        if ($Cloud -and !$remoteTags[$tag]) { $refspecs += "refs/bax/upstream/$($tag):refs/tags/$tag" }
    }
    $base = GitLine merge-base $custom $upstream
    $sensitive = @(Get-SensitiveChanges $base $upstream)
    $merge = @(git -c core.quotepath=false merge-tree --write-tree --name-only --no-messages $custom $upstream)
    if ($LASTEXITCODE -eq 1) {
        Stop-Sync '合并冲突，请手动处理并审核敏感路径' (@($merge | Select-Object -Skip 1) + $sensitive)
    }
    if ($LASTEXITCODE) { throw 'git merge-tree 失败' }
    if ($sensitive.Count) { Stop-Sync '需人工审核的构建、签名或工作流变更' $sensitive }
    $tree = $merge[0]
    $old = Get-ReleaseVersion $custom
    $merged = Get-ReleaseVersion $tree
    if ([version]$merged -lt [version]$old) { Stop-Sync '同步会回退定制版本' $versionFiles }
    $version = ''
    if ($versions.Count) {
        $tag = $versions[0]
        $latest = $tag.Substring(1)
        $tagged = GitLine rev-parse "refs/bax/upstream/$tag^{commit}"
        if (!(Test-Ancestor $tagged $upstream)) { Stop-Sync '稳定标签未合入 upstream/main' @("refs/tags/$tag") }
        if ([version]$latest -ge [version]$merged) {
            if ($latest -cne $merged -and $tagged -cne $upstream) { Stop-Sync '标签版本与上游主线存在歧义' $versionFiles }
            $version = $latest
        }
    }
    $target = if ($version) { $version } else { $merged }
    $tree = Align-Version $tree $target
    if ((Get-ReleaseVersion $tree) -cne $target) { throw '候选树版本校验失败' }
    $parents = @('-p',$custom)
    if ($base -cne $upstream) { $parents += @('-p',$upstream) }
    if ($parents.Count -gt 2 -or (GitLine rev-parse "$custom^{tree}") -cne $tree) {
        $custom = GitLine commit-tree $tree @parents -m "chore(sync): 合并上游并对齐 $target"
    }
    $release = $custom
    if ($version) {
        $personal = "custom-v$version"
        if ($localTags[$personal] -and $remoteTags[$personal] -and $localTags[$personal] -cne $remoteTags[$personal]) {
            Stop-Sync '本地与 Fork 定制标签对象冲突' @("refs/tags/$personal")
        }
        foreach ($existing in @($localTags,$remoteTags)) {
            if (!$existing[$personal]) { continue }
            $bound = GitLine rev-parse "$($existing[$personal])^{commit}"
            if (!(Test-Ancestor $bound $custom) -or !(Test-Ancestor $tagged $bound) -or (Get-ReleaseVersion $bound) -cne $version) {
                Stop-Sync '定制标签与候选版本冲突' @("refs/tags/$personal")
            }
            $release = $bound
        }
    }
    if (!$Preview) {
        if ($Push) { GitLine @auth push --atomic origin "$($upstream):refs/heads/main" "$($custom):refs/heads/custom/main" @refspecs }
        if (!$Cloud) {
            if (!$main) { $main = '0' * 40 }
            GitLine update-ref refs/heads/main $upstream $main
            foreach ($tag in $versions) {
                if (!$localTags[$tag]) { GitLine update-ref "refs/tags/$tag" $tags[$tag] ('0' * 40) }
            }
            GitLine merge --ff-only $custom
        }
    }
    if ($Cloud -and !$Preview -and $version) {
        "version=$version" >> $env:GITHUB_OUTPUT
        "sha=$release" >> $env:GITHUB_OUTPUT
    }
    [pscustomobject]@{ Main=$upstream; Custom=$custom; Version=$version; ReleaseSha=$release; Preview=[bool]$Preview }
} finally { Pop-Location }
