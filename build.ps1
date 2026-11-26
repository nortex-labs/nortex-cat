# Сборка Nortex Cat: .\build.ps1 [аргументы cargo], по умолчанию build --release.
# На этом ПК vcvars не находит Windows SDK сам, поэтому пути задаются вручную.

$msvc = Get-ChildItem "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Tools\MSVC" -Directory |
    Sort-Object Name -Descending | Select-Object -First 1
$sdkLib = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\Lib" -Directory |
    Sort-Object Name -Descending | Select-Object -First 1

$sdkBin = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin" -Directory |
    Where-Object { Test-Path "$($_.FullName)\x64\rc.exe" } |
    Sort-Object Name -Descending | Select-Object -First 1

# rc.exe из SDK нужен линковщику, чтобы встроить манифест в exe.
$env:PATH = "$($msvc.FullName)\bin\Hostx64\x64;$($sdkBin.FullName)\x64;$env:PATH"
# cmake из Build Tools нужен, чтобы собрать whisper.cpp (голосовой ввод).
$cmake = "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin"
if (Test-Path $cmake) { $env:PATH = "$cmake;$env:PATH" }
# whisper-rs строит привязки к whisper.cpp через libclang. Готовые в крейте — от Linux и на Windows
# не сходятся, поэтому libclang кладём в target\tools (pip-пакет, только для сборки, в систему не ставится).
$clang = Join-Path $PSScriptRoot "target\tools\libclang"
$clangDll = Get-ChildItem $clang -Recurse -Filter libclang.dll -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $clangDll) {
    python -m pip install --disable-pip-version-check --quiet libclang --target $clang
    $clangDll = Get-ChildItem $clang -Recurse -Filter libclang.dll -ErrorAction SilentlyContinue | Select-Object -First 1
}
if ($clangDll) { $env:LIBCLANG_PATH = $clangDll.DirectoryName }
# сборка не только под этот процессор (AVX2 и новее)
$env:GGML_NATIVE = "OFF"
# крейт cmake сам угадывает «Visual Studio 18 2026», которого этот cmake не знает, а генератор
# Visual Studio здесь не находит компилятор. Ninja берёт cl.exe из PATH, как и cargo.
$ninja = "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\Ninja"
if (Test-Path $ninja) { $env:PATH = "$ninja;$env:PATH" }
$env:CMAKE_GENERATOR = "Ninja"
$env:CC = "cl.exe"
$env:CXX = "cl.exe"
# whisper.cpp собирается cmake'ом и ищет компилятор сам — подскажем ему INCLUDE.
$sdkInc = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\Include" -Directory | Sort-Object Name -Descending | Select-Object -First 1
$env:INCLUDE = @(
    "$($msvc.FullName)\include",
    "$($sdkInc.FullName)\ucrt",
    "$($sdkInc.FullName)\um",
    "$($sdkInc.FullName)\shared"
) -join ";"
$env:LIB = @(
    "$($msvc.FullName)\lib\x64",
    "$($sdkLib.FullName)\ucrt\x64",
    "$($sdkLib.FullName)\um\x64"
) -join ";"

Set-Location $PSScriptRoot
$cargoArgs = if ($args.Count -gt 0) { $args } else { @("build", "--release") }
& cargo @cargoArgs
exit $LASTEXITCODE
