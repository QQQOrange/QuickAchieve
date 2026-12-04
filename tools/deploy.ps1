# Quick Achieve 部署到本机运行目录（v3.0.3 新增）
#
# 用法：
#   pwsh tools/deploy.ps1                          # 部署当前构建产物到 D:\software\myself
#   pwsh tools/deploy.ps1 -Target 'D:\其它目录'     # 换一个目标目录
#   pwsh tools/deploy.ps1 -WhatIf                  # 只打印将要做什么，不动文件
#
# 为什么要有这个脚本
# v3.0.3 之前本机部署是**手工复制**，于是：
#   · 旧 exe 随手改成 `QuickAchieve.exe.old-3.0.0` / `.old-3.0.1` 之类，
#     而 `update::sweep_leftovers()` 只认精确名 `.old` / `.new` —— 那些副本
#     **永远清不掉**，一份 7.8MB 地无限累积（实测目录里就躺着两份）；
#   · 复制失败（目标 exe 正被运行中的进程占着）时没有回滚，目录里可能留下半截文件。
#
# 现在：
#   · 回退副本统一命名 `<exe>.old-<版本>`，由 `sweep_leftovers()` 按 mtime
#     保留最近 2 份、自动清更旧的（见 src/update.rs）；
#   · 先写临时文件再原子改名，失败不留半截；
#   · 目标 exe 被占用时**明确报错**，而不是静默留一个坏文件。

param(
    [string]$Target = 'D:\software\myself',
    [switch]$WhatIf
)

$ErrorActionPreference = 'Continue'
# 输出编码两边都设：只设 Console.OutputEncoding（管解码）的话，本脚本打印的
# 中文在 PowerShell 5.1 的控制台里是乱码（实测过）。
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
$OutputEncoding = New-Object System.Text.UTF8Encoding $false

$Repo = Split-Path -Parent $PSScriptRoot
$Src = Join-Path $Repo 'target\release\QuickAchieve.exe'

function Step($m) { Write-Host "=== $m ===" -ForegroundColor Cyan }
function Ok($m) { Write-Host "[OK] $m" -ForegroundColor Green }
function Fail($m) { Write-Host "[FAIL] $m" -ForegroundColor Red; exit 1 }

# ---- 1. 前置检查 ----
Step '1/5 前置检查'

if (-not (Test-Path $Src)) {
    Fail "找不到构建产物 $Src —— 先跑 cargo build --release"
}
$srcInfo = Get-Item $Src
Ok "构建产物：$($srcInfo.Length) 字节，$($srcInfo.LastWriteTime)"

if (-not (Test-Path $Target)) {
    if ($WhatIf) {
        Write-Host "[WhatIf] 会创建目录 $Target"
    } else {
        New-Item -ItemType Directory -Path $Target -Force | Out-Null
        Ok "已创建目录 $Target"
    }
}

$Dst = Join-Path $Target 'QuickAchieve.exe'

# 版本号取自构建产物所在仓库的 Cargo.toml —— 与发版脚本同一个来源，
# 避免"部署的是 A 版本、回退副本却标着 B 版本"。
$ver = 'unknown'
$toml = Join-Path $Repo 'Cargo.toml'
if (Test-Path $toml) {
    # ⚠ 不用正则：正则里那个方括号加双引号的字符组，会被 PowerShell 5.1 的
    #    解析器当成类型字面量（报缺少类型名称），整个脚本解析失败 ——
    #    而且注释里的引号在 GBK 解码下还会连带把后面的行搞乱。
    #    改成按行找 + 字符串切分，没有转义负担。
    $verLine = Get-Content $toml -Encoding UTF8 |
        Where-Object { $_.TrimStart().StartsWith('version') } |
        Select-Object -First 1
    if ($verLine -and $verLine -match '"') {
        $parts = $verLine -split '"'
        if ($parts.Count -ge 2) { $ver = $parts[1] }
    }
}
Ok "版本号：$ver"

# ---- 2. 目标是否被占用 ----
Step '2/5 检查目标占用'

if (Test-Path $Dst) {
    try {
        $fs = [System.IO.File]::Open($Dst, 'Open', 'ReadWrite', 'None')
        $fs.Close()
        Ok '目标 exe 未被占用'
    } catch {
        Fail "目标 exe 正被占用（QuickAchieve 还在运行？先退出它）—— $($_.Exception.Message)"
    }
} else {
    Ok '目标 exe 不存在（首次部署）'
}

# ---- 3. 回退当前版本 ----
Step '3/5 回退当前版本'

if (Test-Path $Dst) {
    # 回退副本的名字要跟**被换下来的那个 exe** 的版本，不是仓库里的新版本 ——
    # 否则 3.0.2 的回退副本会被标成 `.old-3.0.3`：名字骗人，而且下次同版本再部署时
    # 下面那句 Remove-Item 会把真正的 3.0.2 回退副本删掉（它以为是"同版本重复部署"）。
    # 不用正则：版本资源里偶尔带尾巴（"3.0.2 (build ...)"），按空格切一刀就够。
    $oldVer = (Get-Item $Dst).VersionInfo.FileVersion
    if ($oldVer) { $oldVer = $oldVer.Trim().Split(' ')[0] } else { $oldVer = 'unknown' }
    $rollback = Join-Path $Target "QuickAchieve.exe.old-$oldVer"
    if ($WhatIf) {
        Write-Host "[WhatIf] 会把 $Dst 改名为 $rollback"
    } else {
        # 同版本号已存在回退副本时先删掉，否则 Move-Item 会失败
        if (Test-Path $rollback) { Remove-Item $rollback -Force }
        Move-Item -Path $Dst -Destination $rollback -Force
        Ok "旧版已留作 $rollback"
    }
} else {
    Ok '没有旧版需要回退'
}

# ---- 4. 部署新版 ----
Step '4/5 部署新版'

if ($WhatIf) {
    Write-Host "[WhatIf] 会把 $Src 复制到 $Dst"
} else {
    # 先写临时文件再原子改名 —— 复制中途失败不会在目标目录留下半截 exe
    $tmp = Join-Path $Target 'QuickAchieve.exe.deploying'
    try {
        Copy-Item -Path $Src -Destination $tmp -Force
        Move-Item -Path $tmp -Destination $Dst -Force
    } catch {
        if (Test-Path $tmp) { Remove-Item $tmp -Force -ErrorAction SilentlyContinue }
        Fail "部署失败：$($_.Exception.Message)"
    }
    $dstInfo = Get-Item $Dst
    if ($dstInfo.Length -ne $srcInfo.Length) {
        Fail "大小对不上：源 $($srcInfo.Length) ≠ 目标 $($dstInfo.Length)"
    }
    Ok "已部署 $($dstInfo.Length) 字节 → $Dst"
}

# ---- 5. 清理旧回退副本 ----
Step '5/5 清理旧回退副本'

# 只清 `QuickAchieve.exe.old-*`，保留最近 2 份（与 src/update.rs 的
# KEEP_ROLLBACK 同一个口径 —— 两边不一致的话，程序启动时还会再清一遍，
# 留着更旧的那份只是白占磁盘）。
$Keep = 2
$olds = @()
if (Test-Path $Target) {
    $olds = Get-ChildItem -Path $Target -File -Filter 'QuickAchieve.exe.old-*' -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending
}
if ($olds.Count -le $Keep) {
    Ok "回退副本 $($olds.Count) 份，未超过保留上限 $Keep"
} else {
    $toDelete = $olds | Select-Object -Skip $Keep
    foreach ($f in $toDelete) {
        $mb = [math]::Round($f.Length / 1MB, 2)
        if ($WhatIf) {
            Write-Host "[WhatIf] 会删除 $($f.Name)  ${mb} MB"
        } else {
            Remove-Item $f.FullName -Force -ErrorAction SilentlyContinue
            Write-Host "  已删除 $($f.Name)  ${mb} MB"
        }
    }
    $left = (Get-ChildItem -Path $Target -File -Filter 'QuickAchieve.exe.old-*' -ErrorAction SilentlyContinue).Count
    Ok "保留最近 $Keep 份，现存 $left 份"
}

Write-Host "部署完成。" -ForegroundColor Green
if (-not $WhatIf) {
    Write-Host "回退副本由程序启动时的 sweep_leftovers 自动维护，保留最近 $Keep 份。"
}
