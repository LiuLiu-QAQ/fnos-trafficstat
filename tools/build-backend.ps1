# 交叉编译 Rust 后端，产出 aarch64 与 x86_64 两个 musl 静态二进制，
# 分别放到 fpk/app/bin/<arch>/trafficstat。
# 依赖：rustup + 两个 musl target + cargo-zigbuild + zig。
# 只做编译；不打包 fpk、不启动服务、不部署 NAS。
[CmdletBinding()]
param([switch]$Build)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$backend = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\backend'))
$binOut = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\fpk\app\bin'))

if (-not (Test-Path -LiteralPath (Join-Path $backend 'Cargo.toml'))) {
    throw "找不到后端工程：$backend"
}

$targets = @(
    @{ Rust = 'aarch64-unknown-linux-musl'; Dir = 'aarch64' },
    @{ Rust = 'x86_64-unknown-linux-musl';  Dir = 'x86_64' }
)

foreach ($target in $targets) {
    Push-Location -LiteralPath $backend
    try {
        & cargo zigbuild --release --target $target.Rust
        if ($LASTEXITCODE -ne 0) {
            throw "交叉编译失败（$($target.Rust)），退出码：$LASTEXITCODE"
        }
    } finally {
        Pop-Location
    }

    $produced = Join-Path $backend "target\$($target.Rust)\release\trafficstat"
    if (-not (Test-Path -LiteralPath $produced)) {
        throw "交叉编译产物缺失：$produced"
    }
    $destDir = Join-Path $binOut $target.Dir
    New-Item -ItemType Directory -Force -Path $destDir | Out-Null
    Copy-Item -LiteralPath $produced -Destination (Join-Path $destDir 'trafficstat') -Force
    $size = (Get-Item -LiteralPath (Join-Path $destDir 'trafficstat')).Length
    Write-Output "已生成 $($target.Dir)：$destDir\trafficstat（$size 字节）"
}

Write-Output "后端交叉编译完成：$binOut"
