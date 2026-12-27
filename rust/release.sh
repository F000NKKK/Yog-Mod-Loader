#!/usr/bin/env bash
# release.sh — prepare one or all crate versions and their dependency references.
# Publication is exclusively the reviewed publish-crates.yml workflow (OIDC).
# Usage: ./release.sh <crate-name> [<crate-name> ...] --patch|--minor|--major [--dry-run] [--no-cascade]
#        ./release.sh --all --minor|--major [--dry-run]
# --no-publish is accepted explicitly for the documented preparation command.
# Minor/major changes cascade to dependent crates; patch bumps only references.
# The resulting working-tree changes and lockfile must be reviewed before CI.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WS="$SCRIPT_DIR"
cd "$WS"

# ── Цвета ─────────────────────────────────────────────────────────────────────
RED='\033[0;31m'; GREEN='\033[0;32m'; YELLOW='\033[1;33m'
CYAN='\033[0;36m'; BOLD='\033[1m'; RESET='\033[0m'

info()    { echo -e "${CYAN}[release]${RESET} $*"; }
ok()      { echo -e "${GREEN}[ok]${RESET} $*"; }
warn()    { echo -e "${YELLOW}[warn]${RESET} $*"; }
die()     { echo -e "${RED}[error]${RESET} $*" >&2; exit 1; }
dryrun()  { echo -e "${YELLOW}[dry-run]${RESET} $*"; }

# ── Аргументы ─────────────────────────────────────────────────────────────────
usage() {
    echo -e "${BOLD}Использование:${RESET} $0 <crate-name> [<crate-name> ...] --patch|--minor|--major [--dry-run] [--no-publish] [--no-cascade]"
    echo ""
    echo "  --patch          0.9.3 → 0.9.4  (ссылки пинятся новой версией, каскада нет)"
    echo "  --minor          0.9.3 → 0.10.0 (обновит ссылки и каскадно сбампит зависимые крейты)"
    echo "  --major          0.9.3 → 1.0.0  (аналогично)"
    echo "  --dry-run        только показать, что изменится"
    echo "  --no-publish     явно указать подготовку (публикация только через OIDC)"
    echo "  --no-cascade     не трогать зависимые крейты (как раньше)"
    echo "  Публикация: GitHub Actions → Publish Rust crates (см. PUBLISHING.md)"
    echo "  --all            вместо списка крейтов — все публикуемые крейты воркспейса"
    exit 1
}

declare -a ROOTS=()
declare -A ROOT_SET=()
BUMP=""
DRY_RUN=false
CASCADE=true
ALL=false

for arg in "$@"; do
    case "$arg" in
        --patch|--minor|--major) BUMP="$arg" ;;
        --dry-run)      DRY_RUN=true ;;
        --no-publish)   : ;;
        --publish-only) die "Публикация перенесена в GitHub Actions Trusted Publishing; см. PUBLISHING.md" ;;
        --no-cascade)   CASCADE=false ;;
        --all)          ALL=true ;;
        --*) die "Неизвестный флаг: $arg"; ;;
        *)
            [[ "$arg" =~ ^yog-[a-z0-9_-]+$ ]] || die "Некорректное имя крейта: $arg"
            if [[ ! -v ROOT_SET[$arg] ]]; then
                ROOTS+=("$arg")
                ROOT_SET[$arg]=1
            fi
            ;;
    esac
done

if $ALL; then
    (( ${#ROOTS[@]} == 0 )) || die "--all не принимает имя крейта"
    [[ "$BUMP" == "--patch" ]] && die "--all бампит минор или мажор: изменились зависимости"
fi
if ! $ALL && (( ${#ROOTS[@]} == 0 )); then
    echo "Не указано имя крейта."; usage
fi
if [[ -z "$BUMP" ]]; then
    echo "Не указан тип бампа."; usage
fi
# patch-бамп совместим — зависимые пересобирать не нужно
[[ "$BUMP" == "--patch" ]] && CASCADE=false

crate_toml() { echo "$WS/crates/$1/Cargo.toml"; }

crate_version() {
    grep -m1 '^version *= *"' "$(crate_toml "$1")" | sed 's/.*"\([^"]*\)".*/\1/'
}

for root in "${ROOTS[@]}"; do
    [[ -f "$(crate_toml "$root")" ]] || die "Крейт не найден: $(crate_toml "$root")"
done

# ── Ссылки на версию крейта ───────────────────────────────────────────────────
# Версии внутренних крейтов живут в одном месте — корневом
# [workspace.dependencies] (крейты берут их через `{ workspace = true }`).
# Требования пинятся полной версией, поэтому обновляются при любом бампе.
# Внешние приложения ссылаются на те же крейты. Если рабочие копии
# находятся рядом, обновляем их требования; lock-файлы приложений обновляются
# после публикации всей цепочки, когда версии доступны на crates.io.
REF_FILES=("$WS/Cargo.toml" "$WS/../../Yog-IDLE/src-tauri/Cargo.toml" "$WS/../../Yog-Installer/Cargo.toml")

# set_ref <crate> <file> <new>: `crate = "x"` и `crate = { version = "x", ... }`.
set_ref() {
    local dep="$1" file="$2" new="$3"
    sed -i -E \
        -e "s|^(${dep}[[:space:]]*=[[:space:]]*\"[=~^]?)[^\"]*(\")|\1${new}\2|" \
        -e "s|^(${dep}[[:space:]]*=[[:space:]]*\{[^}]*version[[:space:]]*=[[:space:]]*\"[=~^]?)[^\"]*(\")|\1${new}\2|" \
        "$file"
}

# ── Бамп одного крейта + обновление ссылок на него по воркспейсу ──────────────
# bump_crate <crate> <--patch|--minor|--major>; печатает новую версию в stdout.
bump_crate() {
    local crate="$1" bump="$2"
    local toml; toml="$(crate_toml "$crate")"
    local current; current="$(crate_version "$crate")"
    [[ -n "$current" ]] || die "Не удалось прочитать version из $toml"

    local maj min pat
    IFS='.' read -r maj min pat <<< "$current"
    case "$bump" in
        --major) maj=$((maj + 1)); min=0; pat=0 ;;
        --minor) min=$((min + 1)); pat=0 ;;
        --patch) pat=$((pat + 1)) ;;
    esac
    local new_version="$maj.$min.$pat"

    # Статусы — в stderr: stdout этой функции захватывается как результат.
    if $DRY_RUN; then
        dryrun "$crate: $current → $new_version" >&2
    else
        awk -v old="$current" -v new="$new_version" '
            /^\[/{in_pkg=0}
            /^\[package\]/{in_pkg=1}
            in_pkg && /^version *=/ && !done {
                sub(old, new); done=1
            }
            {print}
        ' "$toml" > "$toml.tmp" && mv "$toml.tmp" "$toml"
        ok "$crate: $current → $new_version" >&2
    fi

    local t
    for t in "${REF_FILES[@]}"; do
        [[ -f "$t" ]] || continue
        grep -qE "^${crate}[[:space:]]*=.*\"" "$t" || continue
        if $DRY_RUN; then
            dryrun "  $(realpath --relative-to="$WS" "$t") : $crate → $new_version" >&2
        else
            set_ref "$crate" "$t" "$new_version"
            ok "  ссылка: $(realpath --relative-to="$WS" "$t")" >&2
        fi
    done

    echo "$new_version"
}

# ── Каскад: зависимые крейты в порядке публикации ─────────────────────────────
# Печатает "<crate> <crate> ..." — все корни + транзитивные зависимые,
# топологически (зависимости раньше зависящих).
cascade_order() {
    python3 - "$WS" "$ALL" "$CASCADE" "${ROOTS[@]}" <<'PY'
import sys, re, glob, os
ws, all_flag, cascade = sys.argv[1:4]
roots = set(sys.argv[4:])
deps = {}
publishable = {}
for toml in glob.glob(os.path.join(ws, "crates", "*", "Cargo.toml")):
    text = open(toml).read()
    m = re.search(r'^name *= *"([^"]+)"', text, re.M)
    if not m:
        continue
    name = m.group(1)
    ds = set(re.findall(r'^(yog-[a-z0-9_-]+) *=', text, re.M)) - {name}
    deps[name] = ds
    publishable[name] = not re.search(r'^publish *= *false', text, re.M)
# The CLI embeds an SDK minor for offline builds, even though it does
# not link yog-api. Treat that semantic dependency as a release edge.
if "yog-cli" in deps and "yog-api" in deps:
    deps["yog-cli"].add("yog-api")
if missing := roots - deps.keys():
    sys.exit(f"crates not found in workspace: {sorted(missing)}")
sel = set(roots)
if all_flag == "true":
    sel = {c for c, t in publishable.items() if t}
elif cascade == "true":
    # Union of all transitive dependents: every selected crate appears once.
    changed = True
    while changed:
        expanded = sel | {c for c, ds in deps.items() if ds & sel}
        changed = expanded != sel
        sel = expanded
# Топологический порядок внутри выбранного множества
order, placed = [], set()
while len(order) < len(sel):
    progressed = False
    for c in sorted(sel - placed):
        if (deps[c] & sel) <= placed:
            order.append(c)
            placed.add(c)
            progressed = True
            break
    if not progressed:  # цикл в графе — публикуем как есть
        order.extend(sorted(sel - placed))
        break
print(" ".join(order))
PY
}

# ── Составляем план ───────────────────────────────────────────────────────────
PLAN="$(cascade_order)" || die "не удалось построить каскад"

echo ""
echo -e "${BOLD}Крейты:${RESET}    ${ROOTS[*]:---all} ($BUMP)"
echo -e "${BOLD}План:${RESET}      $PLAN"
if $CASCADE; then
    echo -e "          (зависимые бампятся минором; каждый крейт один раз)"
fi
echo ""

# ── Шаг 1: бампы + обновление ссылок, в порядке зависимостей ──────────────────
declare -A NEW_VERSIONS
for c in $PLAN; do
    if $ALL || [[ -v ROOT_SET[$c] ]]; then
        NEW_VERSIONS[$c]="$(bump_crate "$c" "$BUMP" | tail -1)"
    else
        NEW_VERSIONS[$c]="$(bump_crate "$c" --minor | tail -1)"
    fi
done

# Keep documentation examples and the offline API fallback aligned with the manifests.
if $DRY_RUN; then
    dryrun "python3 scripts/sync-release-docs.py"
else
    python3 scripts/sync-release-docs.py
    python3 scripts/sync-release-docs.py --check
fi

# ── Шаг 2: один общий check по воркспейсу ────────────────────────────────────
echo ""
info "cargo check, fmt и Clippy всех крейтов ..."
if $DRY_RUN; then
    dryrun "cargo check --workspace; cargo fmt --all -- --check; cargo clippy --locked --workspace --all-targets --all-features -- -D warnings (пропущено)"
else
    cargo check --offline --workspace 2>&1 | tail -3
    cargo fmt --all -- --check
    cargo clippy --offline --locked --workspace --all-targets --all-features -- -D warnings
    ok "check, fmt и Clippy пройдены"
fi

# The script does not create commits, tags, or upload crates. Review the
# working tree, commit it, and wait for CI before requesting OIDC publication.

# ── Итог ──────────────────────────────────────────────────────────────────────
echo ""
if $DRY_RUN; then
    echo -e "${YELLOW}[dry-run]${RESET} Ничего не изменено. Убери --dry-run для реального запуска."
else
    echo -e "${GREEN}${BOLD}Версии подготовлены. Публикация только после CI: см. PUBLISHING.md.${RESET}"
    for c in $PLAN; do
        echo -e "  $c → ${NEW_VERSIONS[$c]}  https://crates.io/crates/$c/${NEW_VERSIONS[$c]}"
    done
fi
echo ""
