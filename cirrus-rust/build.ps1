# Cirrus (Rust) — 一键构建脚本
#
# 用法：
#   .\build.ps1                 # release 构建，并把可运行目录铺到 out\release
#   .\build.ps1 -Debug          # dev 构建，输出到 out\debug
#   .\build.ps1 -Silent         # 不编译 rodio 后端（无声卡环境也能跑通界面）
#   .\build.ps1 -Run            # 构建完直接启动
#   .\build.ps1 -CoreUiLibDir 'D:\sdk\core-ui\lib'   # 指定 core-ui 的 lib 目录
#
# core-ui 是 C ABI + Direct2D 的原生运行时，需要 core-ui.dll / core-ui.lib。
# 脚本依次在下列位置寻找 lib 目录：
#   1) -CoreUiLibDir 参数
#   2) 环境变量 CORE_UI_LIB_DIR
#   3) vendor\core-ui\lib
#   4) ..\core-ui\build\lib、..\core-ui-main\build\lib
# 找不到就报错退出，避免静默产出一个跑不起来的 exe。

[CmdletBinding()]
param(
    [switch]$Debug,
    [switch]$Silent,
    [switch]$Run,
    [string]$CoreUiLibDir = ''
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Definition
Set-Location $root

function Write-Step($text) { Write-Host "==> $text" -ForegroundColor Cyan }

# ---------------------------------------------------------------- toolchain
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    if (Test-Path "$env:USERPROFILE\.cargo\bin\cargo.exe") {
        $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
    } else {
        throw "未找到 cargo。请先安装 Rust 工具链（https://rustup.rs），或把 %USERPROFILE%\.cargo\bin 加进 PATH。"
    }
}
Write-Step "cargo $((cargo --version) -join ' ')"

# ------------------------------------------------------------ core-ui native
$candidates = @()
if ($CoreUiLibDir)        { $candidates += $CoreUiLibDir }
if ($env:CORE_UI_LIB_DIR) { $candidates += $env:CORE_UI_LIB_DIR }
$candidates += (Join-Path $root 'vendor\core-ui\lib')
$candidates += (Join-Path $root '..\core-ui\build\lib')
$candidates += (Join-Path $root '..\core-ui-main\build\lib')

$libDir = $null
foreach ($dir in $candidates) {
    if ($dir -and (Test-Path (Join-Path $dir 'core-ui.lib'))) { $libDir = (Resolve-Path $dir).Path; break }
}
if (-not $libDir) {
    throw @"
找不到 core-ui.lib。请任选其一：
  * 把 core-ui 的构建产物（core-ui.lib / core-ui.dll）放到 vendor\core-ui\lib\
  * 设置环境变量 CORE_UI_LIB_DIR 指向该目录
  * 传入 -CoreUiLibDir <path>
core-ui 仓库：https://github.com/ghboke/core-ui
"@
}
$env:CORE_UI_LIB_DIR = $libDir
Write-Step "core-ui lib: $libDir"

$dll = Join-Path $libDir 'core-ui.dll'
if (-not (Test-Path $dll)) {
    Write-Warning "目录里没有 core-ui.dll；运行时会因为找不到 DLL 而启动失败。"
}

# ------------------------------------------------------------------- build
$cargoArgs = @('build', '-p', 'cirrus')
if (-not $Debug) { $cargoArgs += '--release' }
if ($Silent)     { $cargoArgs += '--no-default-features' }

Write-Step "cargo $($cargoArgs -join ' ')"
& cargo @cargoArgs
if ($LASTEXITCODE -ne 0) { throw "cargo build 失败（exit $LASTEXITCODE）" }

# --------------------------------------------------------------- lay out out\
$targetDir = if ($Debug) { 'debug' } else { 'release' }
$staging = Join-Path $root "out\$targetDir"
if (Test-Path $staging) { Remove-Item $staging -Recurse -Force }
New-Item -ItemType Directory -Path $staging -Force | Out-Null

Copy-Item (Join-Path $root "target\$targetDir\cirrus.exe") $staging -Force
Copy-Item (Join-Path $root 'crates\cirrus-app\ui') (Join-Path $staging 'ui') -Recurse -Force
if (Test-Path $dll) { Copy-Item $dll $staging -Force }
Write-Step "输出目录：$staging"

if ($Run) {
    Write-Step "启动 cirrus"
    Start-Process (Join-Path $staging 'cirrus.exe') -WorkingDirectory $staging
}
