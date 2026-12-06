# Prepara o target para rodar o app sem empacotar: o `tauri dev` não copia as DLLs do motor
# (src-tauri/transcribe-libs) nem os resources (sons, ícones, silero) para ao lado do .exe.
# Uso (depois de `cargo build`): powershell -File scripts/preparar-dev.ps1 [-Target D:\build\target] [-Perfil debug]
# O cargo gera `lalia.exe` (nome do crate); só o instalador renomeia para `lalia.exe` (`mainBinaryName`).
param(
    [string]$Target = $env:CARGO_TARGET_DIR,
    [string]$Perfil = "debug"
)
$ErrorActionPreference = "Stop"
if (-not $Target) { throw "Informe -Target ou defina CARGO_TARGET_DIR." }
$raiz = Split-Path -Parent $PSScriptRoot
$saida = Join-Path $Target $Perfil
if (-not (Test-Path $saida)) { throw "Não existe $saida. Rode o cargo build antes." }

$libs = Join-Path $raiz "src-tauri\transcribe-libs"
if (Test-Path $libs) {
    Copy-Item -Path (Join-Path $libs "*") -Destination $saida -Force
} else {
    Write-Warning "src-tauri\transcribe-libs não existe: o build.rs a cria no cargo build."
}

$res = Join-Path $raiz "src-tauri\resources"
Copy-Item -Path $res -Destination $saida -Recurse -Force

Write-Host "Pronto: $saida"
Write-Host "Rode: $saida\lalia.exe   (LOCALAPPDATA fora do AppData virtualizado, se o CMake reclamar)"
