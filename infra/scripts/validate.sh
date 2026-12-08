#!/usr/bin/env bash
# Offline Terraform checks in Docker (no AWS credentials, no state): fmt -check, init -backend=false,
# validate, and `terraform test` (plans with MOCK providers, envs/<env>/tests/) where a tests/ folder exists —
# for every infra/envs/ dir. Provider plugins are cached in the Docker volume
# dxhr-devops-tfcache so repeated runs are fast. Usage (repo root): bash infra/scripts/validate.sh
set -euo pipefail

image="hashicorp/terraform:1.13"
infra="$(cd "$(dirname "$0")/.." && pwd)"
case "$infra" in /[a-zA-Z]/*) infra="/${infra}";; esac   # Git Bash on Windows: /c/... -> //c/...

docker run --rm --name dxhr-devops-tf-fmt -v "$infra://infra" -w //infra "$image" fmt -recursive -check -diff
echo "fmt: ok"

for env_dir in "$(dirname "$0")"/../envs/*/; do
  env="$(basename "$env_dir")"
  # Env vars are set INSIDE the sh -c string: Git Bash rewrites "-e X=/tmp/..." into a Windows path,
  # which made Terraform write its data dir into the repo (infra/envs/<env>/C/...).
  docker run --rm --name "dxhr-devops-tf-validate-$env" \
    -v dxhr-devops-tfcache:/cache -v "$infra://infra" -w "//infra/envs/$env" \
    --entrypoint sh "$image" -c "export TF_DATA_DIR=/tmp/tfdata TF_PLUGIN_CACHE_DIR=/cache; terraform init -backend=false -input=false -no-color >/dev/null && terraform validate -no-color && if [ -d tests ]; then terraform test -no-color; fi"
  echo "validate + test $env: ok"
done
