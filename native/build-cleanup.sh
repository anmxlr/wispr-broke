#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
source_dir="$PWD/native/target/llama"
revision=06a0bf6714f1b4192af5a0e7e777dbedd699f95b
git init -q "$source_dir"
git -C "$source_dir" fetch --depth 1 https://github.com/ggml-org/llama.cpp.git "$revision"
git -C "$source_dir" checkout -q --detach "$revision"
cmake -S native/cleanup -B native/target/cleanup -DCMAKE_BUILD_TYPE=Release -DLLAMA_SRC="$source_dir"
cmake --build native/target/cleanup --target wispr-cleanup --parallel 3
