# The native Windows half of the same release profile as build.sh runtime.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Join-Path $PSScriptRoot '..')
$toolchainLine = Get-Content rust-toolchain.toml | Select-String '^channel = "([^"]+)"$'
if ($toolchainLine.Count -ne 1) { throw 'Expected one pinned Rust toolchain' }
$channel = $toolchainLine.Matches[0].Groups[1].Value
$target = 'x86_64-pc-windows-gnu'
$toolchain = "$channel-$target"
rustup toolchain install $toolchain --profile minimal --component llvm-tools
rustup target add $target --toolchain $toolchain
$rustInfo = rustc "+$toolchain" -vV
if ($rustInfo -notcontains "host: $target") { throw 'Expected native Windows GNU rustc' }

# Build without dev/hot-reload, with exactly the release debug and strip flags
# used in build.sh. The DLL is explicitly stripped after preserving symbols.
$env:CARGO_PROFILE_RELEASE_DEBUG = 'true'
$env:CARGO_PROFILE_RELEASE_STRIP = 'none'
cargo "+$toolchain" build --locked --release --target $target -p yog-runtime --manifest-path rust/Cargo.toml
$sysroot = rustc "+$toolchain" --print sysroot
$objcopy = Join-Path $sysroot "lib/rustlib/$target/bin/rust-objcopy.exe"
if (!(Test-Path -LiteralPath $objcopy -PathType Leaf)) { throw "Missing $objcopy" }
$env:PATH = (Join-Path $sysroot 'bin') + ';' + (Join-Path $sysroot 'lib') + ';' + $env:PATH
& $objcopy --version
$original = "rust/target/$target/release/yog_runtime.dll"
if (!(Test-Path -LiteralPath $original -PathType Leaf)) { throw "Missing $original" }
if (Test-Path runtime-part) { throw 'Refusing to overwrite runtime-part' }
New-Item -ItemType Directory -Path runtime-part/natives/windows-x86_64, runtime-part/symbols/windows-x86_64 | Out-Null
& $objcopy --only-keep-debug $original runtime-part/symbols/windows-x86_64/yog_runtime.dll.debug
& $objcopy --strip-debug $original runtime-part/natives/windows-x86_64/yog_runtime.dll
$objdump = Join-Path $sysroot "lib/rustlib/$target/bin/rust-objdump.exe"
if (!(Test-Path -LiteralPath $objdump -PathType Leaf)) { throw "Missing $objdump" }
$exports = & $objdump -p runtime-part/natives/windows-x86_64/yog_runtime.dll
if (($exports -join "`n") -notmatch '\bJava_dev_yog_NativeBridge_nativeInit\b') {
    throw 'Missing runtime JNI export in the stripped DLL'
}
git rev-parse HEAD | Set-Content -Encoding ascii runtime-part/source-sha
