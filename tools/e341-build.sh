#!/usr/bin/env bash
set -euo pipefail
TARGET=${1:?usage: tools/e341-build.sh native|wasm OUT.tar.gz COMBO... (COMBO: lto:cgu:opt:simd, lto false thin fat, cgu 16 1, opt 3 s, simd 0 1)}
mkdir -p "$(dirname "$2")"
OUT=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
shift 2
TC=${E341_TOOLCHAIN:-$(rustup toolchain list | grep -o '^1\.99[^ -]*' | head -1)}
SRC=/tmp/pvsrc
ART=/tmp/e341-art
FEATS="--enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals --enable-multivalue --enable-reference-types"
mkdir -p "$SRC" "$ART"
tar -cf - --exclude=./target --exclude=./out . | tar -xf - -C "$SRC"
cd "$SRC"
case $TARGET in
  native) TRIPLE=; WT= ;;
  wasm) TRIPLE=wasm32-wasip1; WT="--target wasm32-wasip1"
    export RUSTUP_HOME=/tmp/rustup-e341
    TC=${E341_TOOLCHAIN:-1.99.1}
    rustup toolchain install "$TC" --profile minimal --target wasm32-wasip1 --target wasm32-unknown-unknown >/dev/null 2>&1
    BV=version_123
    BT=binaryen-$BV-x86_64-linux.tar.gz
    curl -fsSL "https://github.com/WebAssembly/binaryen/releases/download/$BV/$BT" -o "/tmp/$BT"
    echo "e959f2170af4c20c552e9de3a0253704d6a9d2766e8fdb88e4d6ac4bae9388fe  /tmp/$BT" | sha256sum -c - >/dev/null
    tar -xzf "/tmp/$BT" -C /tmp
    export PATH=/tmp/binaryen-$BV/bin:$PATH
    wasm-opt --version > "$ART/wasm-opt.version"
    NV=node-v24.24.0-linux-arm64.tar.xz
    curl -fsSL "https://nodejs.org/dist/v24.24.0/$NV" -o "/tmp/$NV"
    echo "1d72b6c0f94bed300f455af7a57c373b1b899cf6768c51176b336a200db5de31  /tmp/$NV" | sha256sum -c - >/dev/null
    mkdir -p "$ART/node"
    tar -xJf "/tmp/$NV" -C "$ART/node" --strip-components=2 "${NV%.tar.xz}/bin/node"
    echo "$NV" > "$ART/node.version" ;;
  *) echo "native or wasm" >&2; exit 2 ;;
esac
for COMBO in "$@"; do
  IFS=: read -r LTO CGU OPT SIMD <<<"$COMBO"
  CELL=$TARGET-lto$LTO-cgu$CGU-o$OPT$([ "$SIMD" = 1 ] && echo -simd || true)
  D=$ART/$CELL
  mkdir -p "$D"
  for P in RELEASE BENCH; do
    export CARGO_PROFILE_${P}_LTO=$LTO CARGO_PROFILE_${P}_CODEGEN_UNITS=$CGU CARGO_PROFILE_${P}_OPT_LEVEL=$OPT
  done
  RF=; [ "$SIMD" = 1 ] && RF="-C target-feature=+simd128"
  export RUSTFLAGS="$RF" CARGO_TARGET_DIR=/tmp/t-$CELL
  START=$(date +%s)
  CODEC=$(cargo +$TC test --release --locked -q -p pvec-testkit --test p4_6_codec_measurement $WT --no-run --message-format=json | grep -o '"executable":"[^"]*"' | tail -1 | cut -d'"' -f4)
  TESS=$(cargo +$TC bench --locked -q -p pvec-bench --bench tess_spline $WT --no-run --message-format=json | grep -o '"executable":"[^"]*"' | tail -1 | cut -d'"' -f4)
  {
    echo "cell=$CELL"; echo "target=${TRIPLE:-$(rustc +$TC -vV | sed -n 's/^host: //p')}"
    echo "lto=$LTO"; echo "codegen_units=$CGU"; echo "opt_level=$OPT"; echo "rustflags=$RF"
    echo "rustc=$(rustc +$TC --version | tr ' ,' '_;')"
    echo "cfg_target_features=$(rustc +$TC --print cfg $WT $RF | sed -n 's/^target_feature="\(.*\)"/\1/p' | tr '\n' ' ')"
    echo "build_s=$(( $(date +%s) - START ))"
  } > "$D/cell.kv"
  XXH=$(ls -d "$CARGO_HOME"/registry/src/*/xxhash-rust-* 2>/dev/null | head -1 || true)
  cargo +$TC tree --locked -p pvec-container -e features $WT | grep -E 'lz4_flex|xxhash-rust|miniz_oxide|simd' | sed 's/^[^a-z]*//' | sort -u > "$D/deps.txt" || true
  [ -z "$XXH" ] || grep -rhoE 'target_feature *= *"[a-z0-9.]+"' "$XXH/src" 2>/dev/null | sort -u | sed 's/^/xxhash-rust has a path for /' >> "$D/deps.txt" || true
  if [ "$TARGET" = native ]; then
    cp "$CODEC" "$D/codec"; cp "$TESS" "$D/tess"
  else
    cp "$CODEC" "$D/codec.wasm"; cp "$TESS" "$D/tess.wasm"
    cargo +$TC build --release --locked -q -p pvec-wasm --lib --target wasm32-unknown-unknown
    cp "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/pvec_wasm.wasm" "$D/pvec_wasm.wasm"
    WF=$FEATS; [ "$SIMD" = 1 ] && WF="$WF --enable-simd"
    LV=-O3; [ "$OPT" = s ] && LV=-Oz
    O=$ART/$CELL-wopt; mkdir -p "$O"
    sed "s/^cell=.*/cell=$CELL-wopt/" "$D/cell.kv" > "$O/cell.kv"; echo "wasm_opt=$LV" >> "$O/cell.kv"; echo "wasm_opt=none" >> "$D/cell.kv"
    cp "$D/deps.txt" "$O/deps.txt"
    for F in codec tess pvec_wasm; do wasm-opt $LV $WF "$D/$F.wasm" -o "$O/$F.wasm"; done
    for X in "$D" "$O"; do
      for F in codec tess pvec_wasm; do echo "${F}_bytes=$(wc -c < "$X/$F.wasm")"; echo "${F}_gz_bytes=$(gzip -9 -c "$X/$F.wasm" | wc -c)"; done >> "$X/cell.kv"
    done
  fi
  rm -rf "$CARGO_TARGET_DIR"
  echo "built $CELL in $(( $(date +%s) - START )) s"
done
if [ "$TARGET" = native ] && [ -n "${E341_ASM:-}" ]; then
  unset RUSTFLAGS; for P in RELEASE BENCH; do unset CARGO_PROFILE_${P}_LTO CARGO_PROFILE_${P}_CODEGEN_UNITS CARGO_PROFILE_${P}_OPT_LEVEL; done
  export CARGO_TARGET_DIR=/tmp/t-asm
  cargo +$TC rustc --locked -q -p pvec-geometry --release --lib -- --emit asm -C codegen-units=1
  S=$(ls /tmp/t-asm/release/deps/pvec_geometry-*.s | head -1)
  awk '/^[_A-Za-z$][^ \t]*:$/{ if (n != "") print n, c, v; n = $0; c = 0; v = 0; next } /^[ \t]+[a-z]/{ if ($1 !~ /^\./) { c++; if ($0 ~ /v[0-9]+\.(2d|4s|2s|16b|8b|8h|4h)/) v++ } } END { print n, c, v }' "$S" | grep -E 'pline|essellat|eval' | sort -k2 -rn | head -40 > "$ART/asm-geometry.txt"
fi
tar -czf "$OUT" -C "$ART" .
echo "wrote $OUT: $(ls "$ART" | tr '\n' ' ')"
