#!/usr/bin/env bash
set -euo pipefail

ADH_VERSION="${ADH_VERSION:-latest}"
ADH_REPO="${ADH_REPO:-adh-dev/adh}"

have() {
  command -v "$1" >/dev/null 2>&1
}

install_with_brew() {
  if have brew; then
    brew install --cask adh-dev/tap/adh
    return $?
  fi
  return 1
}

install_with_npm() {
  if have npm; then
    npm install -g @adhq/adh
    return $?
  fi
  return 1
}

install_from_github_release() {
  if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "GitHub Release fallback in this scaffold currently targets macOS only." >&2
    return 1
  fi

  if ! have curl; then
    echo "curl is required for GitHub Release fallback." >&2
    return 1
  fi

  local version="$ADH_VERSION"
  if [[ "$version" == "latest" ]]; then
    version="$(curl -fsSL "https://api.github.com/repos/${ADH_REPO}/releases/latest" | sed -n 's/.*"tag_name": *"v\{0,1\}\([^"]*\)".*/\1/p' | head -n1)"
  fi

  if [[ -z "$version" ]]; then
    echo "Could not determine ADH release version." >&2
    return 1
  fi

  local url="https://github.com/${ADH_REPO}/releases/download/v${version}/ADH-${version}-macos-universal.dmg"
  local dmg="${TMPDIR:-/tmp}/ADH-${version}.dmg"

  curl -fL "$url" -o "$dmg"
  hdiutil attach "$dmg" -nobrowse -quiet
  local volume="/Volumes/ADH"
  if [[ ! -d "$volume/ADH.app" ]]; then
    echo "Mounted DMG does not contain ADH.app at $volume/ADH.app" >&2
    hdiutil detach "$volume" -quiet || true
    return 1
  fi

  mkdir -p "$HOME/Applications"
  rm -rf "$HOME/Applications/ADH.app"
  cp -R "$volume/ADH.app" "$HOME/Applications/ADH.app"
  hdiutil detach "$volume" -quiet

  mkdir -p "$HOME/.local/bin"
  ln -sf "$HOME/Applications/ADH.app/Contents/MacOS/adh" "$HOME/.local/bin/adh"

  echo "Installed ADH.app to $HOME/Applications/ADH.app"
  echo "Ensure $HOME/.local/bin is on PATH, then run: adh grant"
}

if install_with_brew; then
  echo "ADH installed with Homebrew."
elif install_with_npm; then
  echo "ADH installed with npm."
else
  install_from_github_release
fi

echo
echo "Next:"
echo "  adh grant"
echo "  adh doctor"
