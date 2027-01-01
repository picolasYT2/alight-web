#!/usr/bin/env bash
# Compila Vaivén a WebAssembly y deja el sitio listo en dist/.
# Uso: scripts/build.sh [--dev]
set -euo pipefail
cd "$(dirname "$0")/.."
PROFILE=release; FLAGS=(--release)
if [[ "${1:-}" == "--dev" ]]; then PROFILE=debug; FLAGS=(); fi
if ! command -v cargo >/dev/null; then
  curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
  export PATH="$HOME/.cargo/bin:$PATH"
fi
export PATH="$HOME/.cargo/bin:$PATH"
rustup target list --installed 2>/dev/null | grep -q wasm32-unknown-unknown || rustup target add wasm32-unknown-unknown
# wasm-bindgen debe coincidir exactamente con la versión de Cargo.lock.
VER=$(grep -A1 'name = "wasm-bindgen"' Cargo.lock | tail -1 | cut -d'"' -f2)
if [[ "$(wasm-bindgen --version 2>/dev/null | cut -d' ' -f2)" != "$VER" ]]; then
  ARCH=$(uname -m); mkdir -p "$HOME/.cargo/bin"
  URL="https://github.com/wasm-bindgen/wasm-bindgen/releases/download/$VER/wasm-bindgen-$VER-$ARCH-unknown-linux-musl.tar.gz"
  curl -fsSL "$URL" | tar xz --strip-components=1 -C "$HOME/.cargo/bin" --wildcards '*/wasm-bindgen' \
    || cargo install wasm-bindgen-cli --version "$VER" --locked
fi
cargo build -p vaiven-app --target wasm32-unknown-unknown "${FLAGS[@]}"
rm -rf dist; cp -r web dist; mkdir -p dist/pkg
wasm-bindgen "target/wasm32-unknown-unknown/$PROFILE/vaiven_app.wasm" --target web --out-dir dist/pkg --out-name vaiven --no-typescript
if [[ $PROFILE == release ]] && command -v npx >/dev/null; then
  npx --yes -p binaryen@130 wasm-opt dist/pkg/vaiven_bg.wasm -O3 --enable-simd --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals --enable-reference-types --enable-multivalue -o dist/pkg/opt.wasm \
    && mv dist/pkg/opt.wasm dist/pkg/vaiven_bg.wasm || { echo "aviso: wasm-opt no disponible, se usa el binario sin optimizar"; rm -f dist/pkg/opt.wasm; }
fi
BUILD=$(git rev-parse --short HEAD 2>/dev/null || date +%s)
sed -i.bak "s/__BUILD__/$BUILD-$(date +%s)/" dist/sw.js && rm dist/sw.js.bak
du -h dist/pkg/vaiven_bg.wasm
