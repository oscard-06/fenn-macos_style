# Builds bin\macos-style.exe. Needs Rust and the Visual C++ build tools.
# Close or switch off any plugin that runs from this folder first: Windows locks its .exe.
$ErrorActionPreference = 'Stop'

$env:CARGO_ENCODED_RUSTFLAGS = @(
    '-Ctarget-feature=+crt-static'                  # no Visual C++ runtime needed to run it
    "--remap-path-prefix=$env:USERPROFILE=home"     # keeps your user name out of the .exe
) -join [char]0x1f

# Built outside this folder, which may be synchronised or watched by Fenn.
cargo install --path $PSScriptRoot --root $PSScriptRoot --target-dir "$env:TEMP\macos-style-build" --locked --force --no-track
exit $LASTEXITCODE
