#!/bin/sh
# One-line installer for Rook (macOS arm64 and Linux x86_64) with SHA-256 verification.
# Usage: curl -fsSL https://raw.githubusercontent.com/liongpu/rook/main/scripts/install.sh | sh
set -eu

VERSION="${ROOK_VERSION:-1.0.0}"
INSTALL_DIR="${ROOK_INSTALL_DIR:-$HOME/.local/bin}"

OS="$(uname -s)"
ARCH="$(uname -m)"

case "${OS}-${ARCH}" in
    Darwin-arm64)
        ASSET="rook-${VERSION}-macos-arm64.tar.gz"
        ;;
    Linux-x86_64|Linux-amd64)
        ASSET="rook-${VERSION}-linux-x86_64.tar.gz"
        ;;
    *)
        echo "Unsupported platform ${OS}-${ARCH}. See https://github.com/liongpu/rook#build-from-source" >&2
        exit 1
        ;;
esac

BASE_URL="https://github.com/liongpu/rook/releases/download/v${VERSION}"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "Downloading Rook v${VERSION} (${ASSET})..."
curl -fsSL "${BASE_URL}/${ASSET}" -o "${TMP_DIR}/${ASSET}"
curl -fsSL "${BASE_URL}/SHA256SUMS.txt" -o "${TMP_DIR}/SHA256SUMS.txt"

EXPECTED="$(grep "${ASSET}" "${TMP_DIR}/SHA256SUMS.txt" | awk '{print $1}')"
if command -v sha256sum >/dev/null 2>&1; then
    ACTUAL="$(sha256sum "${TMP_DIR}/${ASSET}" | awk '{print $1}')"
else
    ACTUAL="$(shasum -a 256 "${TMP_DIR}/${ASSET}" | awk '{print $1}')"
fi

if [ -z "$EXPECTED" ] || [ "$EXPECTED" != "$ACTUAL" ]; then
    echo "SHA-256 verification failed for ${ASSET}!" >&2
    exit 1
fi
echo "SHA-256 verified: ${ACTUAL}"

mkdir -p "$INSTALL_DIR"
tar -xzf "${TMP_DIR}/${ASSET}" --strip-components=1 -C "$TMP_DIR"
cp "${TMP_DIR}/rook" "${TMP_DIR}/rook-worker" "${INSTALL_DIR}/"
chmod 0755 "${INSTALL_DIR}/rook" "${INSTALL_DIR}/rook-worker"

echo "Installed rook and rook-worker to ${INSTALL_DIR}"
echo "Verifying OS kernel sandbox..."
"${INSTALL_DIR}/rook" sandbox-check >/dev/null && echo "OK: rook sandbox-check passed!"

case ":$PATH:" in
    *":${INSTALL_DIR}:"*) ;;
    *) echo "Add ${INSTALL_DIR} to your PATH: export PATH=\"${INSTALL_DIR}:\$PATH\"" ;;
esac
