#!/bin/sh
set -eu

SCRIPT_DIR=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
REPO_ROOT=$(CDPATH='' cd -- "$SCRIPT_DIR/.." && pwd)
ENV_FILE="$REPO_ROOT/.env.op"

if [ "$#" -eq 0 ]; then
  printf 'usage: %s <command> [args...]\n' "$0" >&2
  exit 2
fi

if ! command -v op >/dev/null 2>&1; then
  printf 'error: 1Password CLI (`op`) not found on PATH.\n' >&2
  printf 'Install 1Password CLI, then copy .env.op.example to .env.op and replace <vault>.\n' >&2
  exit 1
fi

if [ ! -f "$ENV_FILE" ]; then
  printf 'error: missing %s.\n' "$ENV_FILE" >&2
  printf 'Copy .env.op.example to .env.op (gitignored) and replace <vault> with your 1Password vault.\n' >&2
  exit 1
fi

exec op run --env-file="$ENV_FILE" -- "$@"
