#!/bin/sh
# The riclib fork's Arch package. Run it from the repository root after
# `cargo build --release --locked -p natizap`, with nfpm on PATH.
#
# Self-update is off: the package says it was installed by hand
# (install-kind `manual`), so natizap only points to the release page and
# never installs upstream's package over this build. The version carries
# the fork's suffix, so `pacman -Q natizap` tells the two apart: taken as
# written (`version_schema: none`), since semver would drop it as build
# metadata, and joined with a period, which pacman orders after the
# upstream release it is built from and before the next.
set -eu
fork=${NATIZAP_FORK:-riclib1}
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
config=$(mktemp)
trap 'rm -f "$config"' EXIT
sed 's/^version: .*/&\nversion_schema: none/' packaging/linux/nfpm.yaml > "$config"
echo manual > target/install-kind
mkdir -p dist
NATIZAP_VERSION="$version.$fork" NATIZAP_ARCH=amd64 \
  nfpm package -f "$config" -p archlinux -t dist/
