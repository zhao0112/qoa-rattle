#!/usr/bin/env bash
# Fetches the pinned upstream implementations used by bench_eval/ into third_party/.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p third_party

fetch() {
  local name="$1" url="$2" sha="$3"
  if [ -d "third_party/$name/.git" ]; then
    echo "third_party/$name already present"
    return
  fi
  git init -q "third_party/$name"
  git -C "third_party/$name" remote add origin "$url"
  git -C "third_party/$name" fetch -q --depth 1 origin "$sha"
  git -C "third_party/$name" checkout -q FETCH_HEAD
  echo "fetched $name @ $sha"
}

fetch qoa     https://github.com/phoboslab/qoa.git       e01e0657aa2759c920c13515b98aec67c712168a
fetch qoaudio https://github.com/rafaelcaricio/qoaudio.git c9abb17969d89b9ca328968dc4772432e6d4bb70
