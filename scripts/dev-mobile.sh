#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CERT_DIR="${ROOT_DIR}/.certs"
CERT_FILE="${CERT_DIR}/dev.crt"
KEY_FILE="${CERT_DIR}/dev.key"
PORT="${PORT:-5173}"
USE_HTTPS=0

for arg in "$@"; do
  case "$arg" in
    --https)
      USE_HTTPS=1
      ;;
  esac
done

LAN_IP=""
if command -v ipconfig >/dev/null 2>&1; then
  LAN_IP="$(ipconfig getifaddr en0 2>/dev/null || ipconfig getifaddr en1 2>/dev/null || true)"
fi
if [ -z "${LAN_IP}" ]; then
  LAN_IP="127.0.0.1"
fi

# Ensure .certs/ is ignored in git
GITIGNORE="${ROOT_DIR}/.gitignore"
if [ -f "${GITIGNORE}" ]; then
  if ! grep -qxF ".certs/" "${GITIGNORE}"; then
    printf "\n.certs/\n" >> "${GITIGNORE}"
  fi
fi

export PATH="/usr/local/bin:/opt/homebrew/bin:${PATH}"

if [ "${USE_HTTPS}" -eq 1 ]; then
  mkdir -p "${CERT_DIR}"
  if [ ! -f "${CERT_FILE}" ] || [ ! -f "${KEY_FILE}" ]; then
    echo "==> Generating local self-signed HTTPS certificate for localhost & ${LAN_IP}..."
    /usr/bin/openssl req -x509 -newkey rsa:2048 -nodes \
      -keyout "${KEY_FILE}" \
      -out "${CERT_FILE}" \
      -days 365 \
      -subj "/CN=MinoScan Local Dev" \
      -addext "subjectAltName=DNS:localhost,IP:127.0.0.1,IP:${LAN_IP}"
  fi
  export VITE_HTTPS=1
  SCHEME="https"
else
  unset VITE_HTTPS || true
  SCHEME="http"
fi

echo ""
echo "============================================================"
echo "  MinoScan PWA Dev Server (Mobile LAN Ready)"
echo "  Local:  ${SCHEME}://localhost:${PORT}"
echo "  Mobile: ${SCHEME}://${LAN_IP}:${PORT}"
if [ "${USE_HTTPS}" -eq 0 ]; then
  echo "  Tip:    Use './scripts/dev-mobile.sh --https' for HTTPS"
else
  echo "  Note:   Accept the self-signed cert warning once on mobile"
fi
echo "============================================================"
echo ""

exec pnpm --dir "${ROOT_DIR}/apps/web" dev --host 0.0.0.0 --port "${PORT}"
