param([switch]$Test)
$ErrorActionPreference = 'Stop'
$previousPath = $env:Path
$previousFlags = $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $target = 'x86_64-pc-windows-msvc'
    $output = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
    if (!(Get-Command rc.exe -ErrorAction SilentlyContinue)) {
        $sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\rc.exe" |
            Sort-Object FullName -Descending | Select-Object -First 1
        if (!$sdk) { throw 'Install the Windows SDK with Visual Studio C++ Build Tools.' }
        $env:Path = "$($sdk.DirectoryName);$env:Path"
    }
    # A clean Windows machine should not need a Visual C++ redistributable.
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = "$previousFlags -C target-feature=+crt-static"
    cargo build --release --locked --target $target
    if ($LASTEXITCODE) { throw 'Windows build failed' }
    New-Item -ItemType Directory -Force build | Out-Null
    Copy-Item "$output/$target/release/folio.exe" build/Folio-Windows-x64.exe -Force
    if ($Test) {
        cargo test --release --locked --target $target
        if ($LASTEXITCODE) { throw 'Windows editor tests failed' }
        node windows/test.mjs build/Folio-Windows-x64.exe
        if ($LASTEXITCODE) { throw 'Windows application tests failed' }
    }
} finally {
    $env:Path = $previousPath
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = $previousFlags
    Pop-Location
}
