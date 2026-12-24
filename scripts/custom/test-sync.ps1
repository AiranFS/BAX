#Requires -Version 7.2
# 所有历史、远端、临时对象与身份均为测试专用。允许重复运行，失败时保留现场。
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$root = Join-Path $repo ('.local/sync-test/' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $root | Out-Null
$env:GIT_CONFIG_GLOBAL = Join-Path $root 'gitconfig'
$env:GIT_CONFIG_NOSYSTEM = '1'
$env:GIT_ALLOW_PROTOCOL = 'file'
$env:GIT_TERMINAL_PROMPT = '0'
$env:GIT_AUTHOR_NAME = $env:GIT_COMMITTER_NAME = 'fixture'
$env:GIT_AUTHOR_EMAIL = $env:GIT_COMMITTER_EMAIL = 'fixture' + '@' + 'example.invalid'
function Git-Fixture {
    $text = & git @args
    if ($LASTEXITCODE) { throw "fixture git $args" }
    $text
}
function Check($condition, $label) {
    if (!$condition) { throw "断言失败 $label" }
    Write-Host "PASS $label"
}
function Snapshot([string]$message) {
    # 测试只在临时仓库使用底层对象命令。
    foreach ($path in (Git-Fixture ls-files --modified --others --exclude-standard)) {
        $blob = Git-Fixture hash-object -w -- $path
        Git-Fixture update-index --add --cacheinfo "100644,$blob,$path"
    }
    $parents = @()
    $old = git rev-parse --verify --quiet HEAD
    if ($LASTEXITCODE -eq 0) { $parents = @('-p',$old) }
    $sha = Git-Fixture commit-tree (Git-Fixture write-tree) @parents -m $message
    Git-Fixture update-ref HEAD $sha
    $sha
}
function Expect-Block($pattern) {
    $before = Git-Fixture rev-parse HEAD
    $errorText = ''
    try { & ./scripts/sync-upstream.ps1 -Push | Out-Null } catch { $errorText = $_.Exception.Message }
    Check ($errorText -match $pattern -and (Git-Fixture rev-parse HEAD) -eq $before) "拦截 $pattern ($errorText)"
}
Push-Location $root
try {
    Git-Fixture init -q --bare -b main fork.git
    Git-Fixture init -q -b main source
    Set-Location source
    New-Item -ItemType Directory src-tauri | Out-Null
    @('[workspace.package]','version = "1.0.1"') | Set-Content Cargo.toml
    @('[[package]]','name = "bax-app"','version = "1.0.1"','','[[package]]','name = "dep"','version = "0.1.0"','source = "registry+fixture"') | Set-Content Cargo.lock
    @{version='1.0.1'} | ConvertTo-Json | Set-Content package.json
    @{version='1.0.1';plugins=@{updater=@{pubkey='fixture'}}} | ConvertTo-Json -Depth 5 | Set-Content src-tauri/tauri.conf.json
    [ordered]@{version='1.0.1';packages=@{''=@{version='1.0.1'}}} | ConvertTo-Json -Depth 5 | Set-Content package-lock.json
    'base' | Set-Content shared.txt
    $base = Snapshot 'base'
    Git-Fixture tag -a v1.0.1 -m base
    Git-Fixture tag v8.0.0-beta
    Git-Fixture push -q ../fork.git main
    Set-Location ..
    Git-Fixture clone -q source local
    Set-Location local
    Git-Fixture remote rename origin upstream
    Git-Fixture remote add origin (Join-Path $root 'fork.git')
    Git-Fixture switch -qc custom/main
    New-Item -ItemType Directory scripts | Out-Null
    Copy-Item (Join-Path $repo 'scripts/sync-upstream.ps1') scripts/
    Add-Content Cargo.lock @('','[[package]]','name = "lastseen"','version = "1.0.1"')
    'custom' | Set-Content shared.txt
    $first = Snapshot 'custom'
    Git-Fixture push -q origin custom/main
    Git-Fixture update-ref -d refs/heads/main $base
    $a = & ./scripts/sync-upstream.ps1 -Push | Select-Object -Last 1
    Check ((Git-Fixture rev-parse refs/heads/main) -eq $base) '新克隆首次创建本地 main'
    Check ($a.Version -eq '1.0.1' -and $a.ReleaseSha -eq $first) '首次无历史包，忽略预发布标签'
    Check ((Git-Fixture rev-parse 'v1.0.1^{commit}') -eq $base) '保留附注上游标签'
    Git-Fixture tag custom-v1.0.1 $first
    Git-Fixture push -q origin custom-v1.0.1
    $b = & ./scripts/sync-upstream.ps1 -Push | Select-Object -Last 1
    Check ($a.Custom -eq $b.Custom -and $b.ReleaseSha -eq $first) '重复运行无新提交'
    Set-Location ../source
    'new' | Set-Content change.txt
    $next = Snapshot 'next'
    Git-Fixture tag v1.0.2
    Set-Location ../local
    & ./scripts/sync-upstream.ps1 -Preview | Out-Null
    Check ((Git-Fixture rev-parse HEAD) -eq $first -and (Git-Fixture rev-parse main) -eq $base) '预检保留分支'
    $c = & ./scripts/sync-upstream.ps1 -Push | Select-Object -Last 1
    Check ($c.Main -eq $next -and $c.Custom -ne $next -and $c.Version -eq '1.0.2') 'main 快进，定制分支合并与版本对齐'
    Check ((Git-Fixture --git-dir=../fork.git rev-parse refs/heads/custom/main) -eq $c.ReleaseSha) 'Fork 分支指向精确 SHA'
    Check (@(Git-Fixture show HEAD:Cargo.lock | Where-Object { $_ -eq 'version = "1.0.2"' }).Count -eq 2 -and
        (Git-Fixture show HEAD:Cargo.lock) -contains 'version = "0.1.0"') '工作区包与锁定的外部依赖'
    Check (!(Git-Fixture --git-dir=../fork.git tag --list v1.0.2)) '本地推送只更新分支'
    # 匹配云端地址但强制 Git 仅允许 file 协议，全部 I/O 落在 fixture。
    $sourceDir = (Resolve-Path ../source).Path.Replace('\','/')
    $forkDir = (Resolve-Path ../fork.git).Path.Replace('\','/')
    Git-Fixture config "url.$sourceDir.insteadOf" https://github.com/JohnJinHM/BAX.git
    Git-Fixture config "url.$forkDir.insteadOf" https://github.com/AiranFS/BAX.git
    Git-Fixture remote set-url origin https://github.com/AiranFS/BAX.git
    $env:GITHUB_REPOSITORY = 'AiranFS/BAX'
    $env:GITHUB_REF = 'refs/heads/custom/main'
    $env:GITHUB_EVENT_NAME = 'workflow_dispatch'
    $env:GITHUB_SHA = $c.Custom
    $env:RUNNER_TEMP = $root
    $env:GITHUB_OUTPUT = Join-Path $root 'outputs.txt'
    & ./scripts/sync-upstream.ps1 -Cloud | Out-Null
    $outputs = Get-Content $env:GITHUB_OUTPUT
    Check ($outputs -contains 'version=1.0.2' -and $outputs -contains "sha=$($c.Custom)") '云端复用工作流输入'
    Check ((Git-Fixture --git-dir=../fork.git rev-parse refs/tags/v1.0.2) -eq $next) '云端镜像上游版本引用'
    Git-Fixture tag custom-v1.0.2 $first
    Expect-Block '定制标签'
    Git-Fixture tag -d custom-v1.0.2 | Out-Null
    Git-Fixture update-ref refs/heads/main $first
    Expect-Block 'main 无法快进'
    Git-Fixture update-ref refs/heads/main $next
    'dirty' | Set-Content pending.txt
    Expect-Block '干净'
    Remove-Item -LiteralPath (Join-Path $root 'local/pending.txt')
    Set-Location ../source
    $conf = Get-Content src-tauri/tauri.conf.json -Raw
    $conf.Replace('fixture','other') | Set-Content src-tauri/tauri.conf.json -NoNewline
    New-Item -ItemType Directory scripts | Out-Null
    'throw "fixture"' | Set-Content scripts/release-step.ps1
    $null = Snapshot 'sensitive'
    Set-Location ../local
    Expect-Block '(?s)release-step.ps1.*tauri.conf.json'
    Set-Location ../source
    'upstream' | Set-Content shared.txt
    $bad = Snapshot 'conflict'
    Set-Location ../local
    Expect-Block 'shared.txt'
    $denied = $false
    try { & ./scripts/sync-upstream.ps1 -Cloud | Out-Null } catch { $denied = $_.Exception.Message -match '合并冲突' }
    Check ($denied -and (Get-Content $env:GITHUB_OUTPUT) -contains 'blocked=true' -and
        (Get-Content (Join-Path $root 'sync-conflict.txt') -Raw) -match 'shared.txt') '云端冲突通知带文件清单'
    Set-Location ../source
    New-Item -ItemType Directory .github/workflows -Force | Out-Null
    'unsafe' | Set-Content .github/workflows/changed.yml
    $null = Snapshot 'workflow'
    Set-Location ../local
    Expect-Block '(?s)changed.yml.*shared.txt'
    Set-Location ../source
    Git-Fixture tag -f v1.0.2 $bad | Out-Null
    Set-Location ../local
    Expect-Block '标签发生重写'
    Check ((Git-Fixture --git-dir=../fork.git rev-parse refs/heads/main) -eq $next) '失败后 Fork 引用保持原样'
    Write-Host "测试目录 $root"
} finally { Pop-Location }
