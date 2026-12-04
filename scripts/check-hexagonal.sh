#!/usr/bin/env bash
# El dominio no depende de puertos, adaptadores, app ni de I/O. Los puertos no dependen de adaptadores.
set -euo pipefail
fail=0
if grep -rnE 'crate::(adapters|app|ports)|std::(fs|net|io|process|thread|time|env)|serde_json' src/domain; then
  echo "::error::src/domain importa capas externas o I/O"; fail=1
fi
if grep -rnE 'crate::(adapters|app)' src/ports; then
  echo "::error::src/ports importa adaptadores o app"; fail=1
fi
[ $fail -eq 0 ] && echo "hexagonal OK"
exit $fail
