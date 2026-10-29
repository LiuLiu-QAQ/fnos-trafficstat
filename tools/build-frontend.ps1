# 构建前端（Vue 3 + Vite），产物直接落到 fpk/app/www。
# 只做前端构建；不打包 fpk、不启动服务、不部署 NAS。
[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$frontend = Join-Path $PSScriptRoot '..\frontend'
$frontend = [System.IO.Path]::GetFullPath($frontend)

if (-not (Test-Path -LiteralPath (Join-Path $frontend 'package.json'))) {
    throw "找不到前端工程：$frontend"
}

Push-Location -LiteralPath $frontend
try {
    if (-not (Test-Path -LiteralPath (Join-Path $frontend 'node_modules'))) {
        Write-Output '首次构建，正在安装前端依赖 ...'
        & npm install
        if ($LASTEXITCODE -ne 0) { throw "npm install 失败，退出码：$LASTEXITCODE" }
    }
    & npm run build
    if ($LASTEXITCODE -ne 0) { throw "前端构建失败，退出码：$LASTEXITCODE" }
} finally {
    Pop-Location
}

$www = Join-Path $PSScriptRoot '..\fpk\app\www'
if (-not (Test-Path -LiteralPath (Join-Path $www 'index.html'))) {
    throw "前端构建产物缺失：$www\index.html"
}
Write-Output "前端构建完成：$www"
