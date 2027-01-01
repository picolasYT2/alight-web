#!/usr/bin/env bash
# Ejecuta en paralelo las pruebas indicadas y muestra un resumen.
cd "$(dirname "$0")/.."; mkdir -p tests/out; pids=(); rc=0
for t in "$@"; do n=${t//[ :]/_}; (timeout 150 node tests/e2e/${t%%:*}.mjs $( [[ $t == *:* ]] && echo --${t#*:} ) > "tests/out/$n.log" 2>&1) & pids+=($!); done
for p in "${pids[@]}"; do wait "$p" || rc=1; done
for t in "$@"; do n=${t//[ :]/_}; echo "== $t ($(grep -c '^  ok' "tests/out/$n.log") correctas)"; grep -vE '^  ok' "tests/out/$n.log" | cut -c1-420 | head -${LINES_MAX:-25}; done
exit $rc
