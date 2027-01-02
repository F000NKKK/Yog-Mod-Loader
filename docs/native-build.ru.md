# Нативная сборка и диагностика кросс-сборки

[English](native-build.md) | Русский | [简体中文](native-build.zh-CN.md)

Во время нехватки Mac-раннеров обычный CI проверяет цели macOS на Linux через Zig. Кросс-проверка не доказывает работу IPC, графики или исполнение программы на Mac. Для диагностики возьмите точный проблемный коммит на настоящем Mac соответствующей архитектуры. Используйте штатные Apple Command Line Tools/SDK и закреплённый Rust. На Apple Silicon запускайте терминал arm64, если намеренно не проверяете Intel через Rosetta. Не ослабляйте тесты и предупреждения.

## Нативная проверка Rust на macOS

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

Если Mac недоступен, workflow **Native worker release checks** можно вручную запустить для выбранной ветки или тега при появлении раннера. Публикация при этом не выполняется.

## Нативная библиотека и обычный JAR загрузчика

```bash
(cd rust && cargo +"$channel" build --locked --release --target "$host" -p yog-runtime)
file "rust/target/$host/release/libyog_runtime.dylib"
```

Используйте ту же версию Minecraft, загрузчика и исходный коммит, что у исходного JAR. Нужен JDK 17/21/25 согласно версии игры. В отдельной копии обычного неподписанного JAR заменяйте только существующую библиотеку выбранной платформы. Не смешивайте несовместимые ABI, не изменяйте остальные платформы и не выдавайте диагностический архив за официальный релиз.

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

Обычная сборка JAR: `./build.sh publish fabric --mc 1.21.1` (или соответствующий загрузчик/версия игры), с нужным JDK и нативными библиотеками. Для диагностики ошибки Zig используйте прямую нативную сборку Cargo выше. Проверьте исправленную копию JAR в отдельном тестовом экземпляре игры. Подписанные JAR нужно пересобрать и подписать штатным способом.

## Ручная сборка и установка CLI и сервисов

Установите четыре бинарника из одного коммита в отдельный Cargo root:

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

Этот PATH действует в текущем терминале; при необходимости добавьте его в конфигурацию оболочки. Не перезаписывайте вручную реестр SDK установщика, сохраняйте единый набор совместимых версий. Успешная сборка компилятора не доказывает запуск демонов: прогоните нативные тесты выше.

При сообщении об ошибке кросс-сборки приложите коммит, `rustc -vV`, целевой triple, `zig version`, первую ошибку и результат той же нативной команды.
