#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
if [[ "$(uname -s)" != Darwin ]]; then
  echo 'Эта сборка запускается на macOS.' >&2
  exit 1
fi
arch="$(uname -m)"
case "$arch" in
  arm64) hash=ff6e17d4874b76d272212b908cc020d6e815fba5a6c7eaaa06add725840307fd ;;
  x86_64) arch=x64; hash=977614af0504c81045e7fd85596dbca0e5f951b96681516dadafedcca8c447f7 ;;
  *) echo "Unsupported CPU $arch" >&2; exit 1 ;;
esac
echo "Сборка W22NDC для Mac ($arch)"
name="node-v24.22.3-darwin-$arch"
export PATH="$PWD/.cache/$name/bin:$PATH"
if ! node -e "process.exit(process.arch === '$arch' && Number(process.versions.node.split('.')[0])>=24 ? 0 : 1)" >/dev/null 2>&1; then
  mkdir -p .cache
  curl -fsSL --retry 3 "https://nodejs.org/dist/v24.22.3/$name.tar.gz" -o ".cache/$name.tar.gz"
  echo "$hash  .cache/$name.tar.gz" | shasum -a 256 -c -
  tar -xzf ".cache/$name.tar.gz" -C .cache
fi
node tools/bootstrap.mjs
if [[ -z "${CI:-}" && -z "${W22NDC_NO_OPEN:-}" ]]; then open "$PWD/out"; fi
