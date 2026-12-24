# 本机构建与交叉构建诊断

[English](native-build.md) | [Русский](native-build.ru.md) | 简体中文

Mac 托管运行器容量不足期间，常规 CI 在 Linux 上通过 Zig 检查 macOS 目标。交叉检查并不能证明本机 IPC、图形界面或 macOS 执行正确。请在相应架构的真实 Mac 上检出失败的确切提交，使用 Apple Command Line Tools/SDK 和仓库固定的 Rust。Apple Silicon 应使用 arm64 终端，除非专门验证 Rosetta 下的 Intel 目标。不要放宽测试或 lint。

## macOS 本机 Rust 验证

```bash
xcode-select --install # only if the Command Line Tools are missing
channel="$(sed -n 's/^channel = "\([^"]*\)"/\1/p' rust-toolchain.toml)"
rustup toolchain install "$channel" --profile minimal --component rustfmt --component clippy --component llvm-tools
host="$(rustc +"$channel" -vV | sed -n 's/^host: //p')"
case "$host" in
  aarch64-apple-darwin) tag=macos-aarch64 ;;
  x86_64-apple-darwin) tag=macos-x86_64 ;;
  *) echo "Use a native Intel or Apple Silicon Rust toolchain"; exit 1 ;;
esac
rustup target add "$host" --toolchain "$channel"
(cd rust && cargo +"$channel" fmt --all -- --check)
(cd rust && cargo +"$channel" clippy --locked --workspace --all-targets --all-features --target "$host" -- -D warnings)
bash scripts/check-native-workers.sh
```

如没有 Mac，可在有运行器时手动触发 **Native worker release checks**，指定源码 SHA。不会发布。

## 本机运行库与标准 Loader JAR

```bash
(cd rust && cargo +"$channel" build --locked --release --target "$host" -p yog-runtime)
file "rust/target/$host/release/libyog_runtime.dylib"
```

Minecraft、Loader 版本及源码提交必须与原始 JAR 一致。按游戏版本选择 JDK 17/21/25。仅在未签名标准 JAR 的独立副本中替换对应平台的现有运行库，不混用 ABI，不更改其他平台条目，也不将诊断副本作为官方发布。

```bash
set -euo pipefail
original="/absolute/path/to/loader.jar"
patched="/absolute/path/to/loader-local.jar"
entry="natives/$tag/libyog_runtime.dylib"
[[ "$original" != "$patched" && ! -e "$patched" ]]
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
jar --list --file "$original" > "$work/entries.txt"
grep -Fx "$entry" "$work/entries.txt"
if grep -Eiq '^META-INF/([^/]+\.(SF|RSA|DSA|EC)|SIG-[^/]+)$' "$work/entries.txt"; then
  echo "Signed JAR: rebuild and sign through its original release procedure."
  exit 1
fi
mkdir -p "$work/natives/$tag"
cp "rust/target/$host/release/libyog_runtime.dylib" "$work/$entry"
cp "$original" "$patched"
jar --update --file "$patched" -C "$work" "$entry"
jar --list --file "$patched" | grep -Fx "$entry"
```

常规 JAR 构建为 `./build.sh publish fabric --mc 1.21.1`（或相应加载器/游戏版本），需要匹配的 JDK 和本机运行库。诊断 Zig 问题时直接运行上述本机 Cargo 构建。替换后的 JAR 应在独立测试实例中验证。已签名 JAR 必须按原发布方式重新构建、签名。

## 手动构建、安装 CLI 和服务

在同一源码提交上将四个可执行文件安装到独立 Cargo 根目录：

```bash
cd rust
root="$HOME/.local/yog"
for crate in yog-cli yog-script-analyzer yog-script-generator yog-script-compiler; do
  cargo +"$channel" install --locked --path "crates/$crate" --root "$root"
done
export PATH="$root/bin:$PATH"
yog --version
yog-script-analyzer --version
yog-script-generator --version
yog-script-compiler --version
```

当前终端使用此 PATH。如需持久使用可修改 shell 配置。保持 Installer 管理的 SDK 配置独立，不要手动覆盖其安装记录或混用版本。运行上述本机测试才可验证守护进程执行。

报告交叉构建错误时附上提交、`rustc -vV`、目标 triple、`zig version`、首个诊断及相同本机命令的结果。
