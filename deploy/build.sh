#!/usr/bin/env bash
# 一键构建：前端(Bun) + 后端(静态 musl 二进制) -> 可部署产物
set -euo pipefail
cd "$(dirname "$0")/.."

echo "==> 构建前端 (Bun)"
cd frontend
bun install
bun run build
cd ..

echo "==> 构建后端 (Rust, musl 静态)"
cargo build --release --target x86_64-unknown-linux-musl --manifest-path backend/Cargo.toml

echo "==> 完成"
ls -lh backend/target/x86_64-unknown-linux-musl/release/asala-cardbox
