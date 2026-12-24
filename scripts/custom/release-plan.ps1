#Requires -Version 7.2
# $Releases 是 gh api --paginate --slurp 的分页 JSON，由 workflow 完成只读查询。
param([Parameter(Mandatory)][string]$Releases, [string]$Version, [Parameter(Mandatory)][string]$Sha)
$ErrorActionPreference = 'Stop'
$stable = '(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)'
if ($Sha -cnotmatch '^[a-f0-9]{40}\z') { throw '无效的发布 SHA' }
$pkg = Get-Content -LiteralPath package.json -Raw | ConvertFrom-Json
if (!$Version) { $Version = $pkg.version }
if ($Version -cnotmatch "^$stable\z" -or $pkg.version -cne $Version) { throw '版本必须是匹配清单的 X.Y.Z' }
if ((git rev-parse HEAD) -cne $Sha -or $LASTEXITCODE) { throw '发布提交与检出内容不符' }
$tag = "custom-v$Version"
$previous = ''
$published = $false
$pages = Get-Content -LiteralPath $Releases -Raw | ConvertFrom-Json -NoEnumerate
if ($pages -isnot [array]) { throw 'Release 列表格式错误' }
foreach ($page in $pages) {
    if ($page -isnot [array]) { throw 'Release 分页格式错误' }
    foreach ($row in $page) {
        if ($row.tag_name -cnotmatch "^custom-v($stable)\z") { continue }
        $v = $Matches[1]
        if ($row.tag_name -ceq $tag) {
            if ($row.draft -or $row.prerelease) { throw '同名草稿或预发布占用了定制版本' }
            $published = $true
        }
        if ($row.draft -or $row.prerelease) { continue }
        if ([version]$v -gt [version]$Version) { throw '检测到已发布的更高版本' }
        if ([version]$v -lt [version]$Version -and (!$previous -or [version]$v -gt [version]$previous)) { $previous = $v }
    }
}
$bound = git rev-parse --verify --quiet "refs/tags/$tag^{commit}"
if ($LASTEXITCODE -gt 1 -or ($bound -and $bound -cne $Sha) -or ($published -and !$bound)) { throw '定制标签的提交冲突' }
git merge-base --is-ancestor "refs/tags/v$Version^{commit}" $Sha
if ($LASTEXITCODE) { throw '未包含该版本的上游提交' }
if (!$published -and ((git rev-parse refs/remotes/origin/custom/main) -cne $Sha -or $LASTEXITCODE)) { throw '待发布 SHA 必须为当前 Fork 定制分支尖端' }
$cfg = Get-Content -LiteralPath src-tauri/tauri.conf.json -Raw | ConvertFrom-Json
$feed = "https://github.com/$env:GITHUB_REPOSITORY/releases/latest/download/latest.json"
if ($cfg.version -cne $Version -or !$cfg.plugins.updater.pubkey -or @($cfg.plugins.updater.endpoints).Count -ne 1 -or
    $cfg.plugins.updater.endpoints[0] -cne $feed) { throw '更新源、公钥或 Tauri 版本与定制发布不符' }
[pscustomobject]@{ Publish=!$published; Version=$Version; Previous=$previous; Tag=$tag; Sha=$Sha }
