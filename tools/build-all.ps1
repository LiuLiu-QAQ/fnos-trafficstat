# 一键构建：前端（Vue）→ 后端（Rust 双架构）→ 写入版本号 → 可选打包 fpk。
#
# 版本号规则：三段式 主.次.修订，从 1.0.0 起。
# 每次构建默认把「修订」位 +1（1.0.0 → 1.0.1 → 1.0.2 …）；
# 需要进位时用 -Version 明确指定，例如 -Version 1.1.0。
#
# 用法：
#   powershell -File tools/build-all.ps1               # 构建并递增修订号
#   powershell -File tools/build-all.ps1 -NoBump       # 构建但不改版本号
#   powershell -File tools/build-all.ps1 -Version 1.1.0
#   powershell -File tools/build-all.ps1 -Pack         # 构建后用 fnpack 打包
[CmdletBinding()]
param(
    [string]$Version,
    [switch]$NoBump,
    [switch]$Pack
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$traffic = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$manifestPath = Join-Path $traffic 'fpk\manifest'
$cargoPath = Join-Path $traffic 'backend\Cargo.toml'
$packagePath = Join-Path $traffic 'frontend\package.json'

function Read-TextUtf8 {
    param([string]$Path)
    return [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::UTF8)
}

function Write-TextUtf8 {
    param([string]$Path, [string]$Text)
    $encoding = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($Path, $Text, $encoding)
}

function Get-ManifestVersion {
    param([string]$Path)
    $line = (Read-TextUtf8 -Path $Path) -split "`n" | Where-Object { $_ -match '^version\s*=' } | Select-Object -First 1
    if (-not $line) { throw "manifest 里找不到 version：$Path" }
    return ($line -split '=', 2)[1].Trim()
}

function Set-ManifestVersion {
    param([string]$Path, [string]$Value)
    $lines = (Read-TextUtf8 -Path $Path) -split "`n"
    $out = New-Object 'System.Collections.Generic.List[string]'
    foreach ($line in $lines) {
        if ($line -match '^version\s*=') {
            $out.Add("version               = $Value")
        } else {
            $out.Add($line)
        }
    }
    Write-TextUtf8 -Path $Path -Text ($out -join "`n")
}

function Set-CargoVersion {
    param([string]$Path, [string]$Value)
    $lines = (Read-TextUtf8 -Path $Path) -split "`n"
    $out = New-Object 'System.Collections.Generic.List[string]'
    $inPackage = $false
    $done = $false
    foreach ($line in $lines) {
        if ($line -match '^\[package\]') {
            $inPackage = $true
            $out.Add($line)
            continue
        }
        if ($line -match '^\[') {
            $inPackage = $false
            $out.Add($line)
            continue
        }
        if ($inPackage -and -not $done -and $line -match '^version\s*=') {
            $done = $true
            $out.Add("version = `"$Value`"")
            continue
        }
        $out.Add($line)
    }
    Write-TextUtf8 -Path $Path -Text ($out -join "`n")
}

function Set-PackageVersion {
    param([string]$Path, [string]$Value)
    # 只替换顶层 version 行，避免 ConvertTo-Json 打乱格式或转义中文/依赖版本号写法。
    $lines = (Read-TextUtf8 -Path $Path) -split "`n"
    $out = New-Object 'System.Collections.Generic.List[string]'
    $done = $false
    foreach ($line in $lines) {
        if (-not $done -and $line -match '^\s*"version"\s*:') {
            $done = $true
            $indent = $line.Substring(0, $line.IndexOf('"'))
            $out.Add("${indent}`"version`": `"$Value`",")
        } else {
            $out.Add($line)
        }
    }
    Write-TextUtf8 -Path $Path -Text ($out -join "`n")
}

function Step-Version {
    param([string]$Current, [string]$Explicit)
    if ($Explicit) {
        if ($Explicit -notmatch '^\d+\.\d+\.\d+$') {
            throw "版本号必须是三段式 主.次.修订，例如 1.0.0：$Explicit"
        }
        return $Explicit
    }
    if ($Current -notmatch '^(\d+)\.(\d+)\.(\d+)$') {
        throw "当前版本号不是三段式，无法自动递增：$Current"
    }
    $major = [int]$Matches[1]; $minor = [int]$Matches[2]; $patch = [int]$Matches[3] + 1
    return "$major.$minor.$patch"
}

$current = Get-ManifestVersion -Path $manifestPath
$target = if ($NoBump) { $current } else { Step-Version -Current $current -Explicit $Version }
Write-Output "构建版本：$current -> $target"

Set-ManifestVersion -Path $manifestPath -Value $target
Set-CargoVersion -Path $cargoPath -Value $target
Set-PackageVersion -Path $packagePath -Value $target

& (Join-Path $PSScriptRoot 'build-frontend.ps1')
& (Join-Path $PSScriptRoot 'build-backend.ps1')

Write-Output "源码构建完成，版本号 $target（已写入 manifest / Cargo.toml / package.json）。"

if ($Pack) {
    $fnpack = Join-Path $PSScriptRoot 'bin\fnpack.exe'
    if (-not (Test-Path -LiteralPath $fnpack)) {
        throw "找不到 fnpack：$fnpack"
    }
    Push-Location -LiteralPath (Join-Path $traffic 'fpk')
    try {
        & $fnpack build
        if ($LASTEXITCODE -ne 0) { throw "fnpack 打包失败，退出码：$LASTEXITCODE" }
    } finally {
        Pop-Location
    }
    Get-ChildItem -LiteralPath (Join-Path $traffic 'fpk') -Filter '*.fpk' -File |
        Select-Object FullName, Length, LastWriteTime
    Write-Output "已生成安装包（版本 $target）。"
} else {
    Write-Output '未打包 fpk（如需打包请加 -Pack）。安装包与 NAS 部署状态需单独确认。'
}
