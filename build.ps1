param([switch]$Offline)
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    $previousPath = $env:Path
    $previousCargo = $env:CARGO_HOME
    $previousRustup = $env:RUSTUP_HOME
    $previousFlags = $env:RUSTFLAGS
    if ((Test-Path .tools\cargo\bin\cargo.exe) -and (Test-Path .tools\bin\ld.lld.exe)) {
        $env:CARGO_HOME = "$PWD\.tools\cargo"
        $env:RUSTUP_HOME = "$PWD\.tools\rustup"
        $env:Path = "$PWD\.tools\bin;$env:CARGO_HOME\bin;$env:Path"
        $env:RUSTFLAGS = '-C linker=ld.lld.exe -C linker-flavor=ld.lld -C link-self-contained=yes'
    }
    $options = @('--locked')
    if ($Offline) { $options += '--offline' }
    cargo test @options
    if ($LASTEXITCODE) { throw 'Tests failed' }
    cargo build --release @options
    if ($LASTEXITCODE) { throw 'Release build failed' }
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
    New-Item -ItemType Directory -Path .\dist -Force | Out-Null
    Copy-Item -LiteralPath "$target\release\crabdock.exe" -Destination .\dist\CrabDock.exe -Force
    Copy-Item -LiteralPath .\THIRD-PARTY-NOTICES.txt,.\config.example.json,.\README.md -Destination .\dist -Force
    $file = Get-Item .\dist\CrabDock.exe
    '{0}  {1:N0} bytes ({2:N2} MiB)' -f $file.FullName, $file.Length, ($file.Length/1MB)
    Get-FileHash -Algorithm SHA256 -LiteralPath $file.FullName
    Compress-Archive -LiteralPath .\dist\CrabDock.exe,.\dist\THIRD-PARTY-NOTICES.txt,.\dist\config.example.json,.\dist\README.md -DestinationPath .\dist\CrabDock-Windows-x64.zip -Force
} finally {
    $env:Path = $previousPath
    $env:CARGO_HOME = $previousCargo
    $env:RUSTUP_HOME = $previousRustup
    $env:RUSTFLAGS = $previousFlags
    Pop-Location
}
