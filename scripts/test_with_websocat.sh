#!/usr/bin/env bash
#
# Manual testing script for Codeck daemon using websocat.
#
# Prerequisites:
#   - websocat  (cargo install websocat)
#   - jq        (apt install jq / brew install jq / choco install jq)
#   - A running codeck-daemon:  cargo run -p codeck-daemon -- serve
#
# Usage:
#   export TOTP_CODE=123456    # from `codeck-daemon pair --once`
#   bash scripts/test_with_websocat.sh
#
# Environment variables:
#   TOTP_CODE     - Required. 6-digit pairing code from the daemon.
#   DAEMON_URL    - Optional. Default: ws://127.0.0.1:7878
#   DEVICE_NAME   - Optional. Default: "websocat-test"

set -euo pipefail

URL="${DAEMON_URL:-ws://127.0.0.1:7878}"
DEVICE="${DEVICE_NAME:-websocat-test}"
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

pass() { echo -e "${GREEN}[PASS]${NC} $1"; }
fail() { echo -e "${RED}[FAIL]${NC} $1"; exit 1; }
info() { echo -e "${YELLOW}[INFO]${NC} $1"; }

# ── Check prerequisites ─────────────────────────────────────────

command -v websocat >/dev/null 2>&1 || { fail "websocat not found. Install: cargo install websocat"; }
command -v jq >/dev/null 2>&1       || { fail "jq not found. Install: apt/brew/choco install jq"; }

if [ -z "${TOTP_CODE:-}" ]; then
    fail "TOTP_CODE not set. Run: codeck-daemon pair --once"
fi

info "Testing against ${URL}"
info "Using TOTP code: ${TOTP_CODE}"
echo ""

# ── Test 1: Pairing ──────────────────────────────────────────────

info "Test 1: Pair with valid TOTP code"
PAIR_MSG="{\"type\":\"PairRequest\",\"payload\":{\"code\":\"${TOTP_CODE}\",\"device_name\":\"${DEVICE}\"}}"
PAIR_RESPONSE=$(echo "$PAIR_MSG" | websocat -n1 "$URL" 2>/dev/null)

if echo "$PAIR_RESPONSE" | jq -e '.payload.success == true' >/dev/null 2>&1; then
    JWT_TOKEN=$(echo "$PAIR_RESPONSE" | jq -r '.payload.token')
    pass "Pairing succeeded, got JWT token"
else
    echo "  Response: $PAIR_RESPONSE"
    fail "Pairing failed"
fi

echo ""

# ── Test 2: Reject unauthenticated message ───────────────────────

info "Test 2: Unauthenticated Ping should be rejected"
PING_MSG='{"type":"Ping","payload":{"timestamp":42}}'
REJECT_RESPONSE=$(echo "$PING_MSG" | websocat -n1 "$URL" 2>/dev/null)

if echo "$REJECT_RESPONSE" | jq -e '.payload.code == "AUTH_REQUIRED"' >/dev/null 2>&1; then
    pass "Unauthenticated message correctly rejected"
else
    echo "  Response: $REJECT_RESPONSE"
    fail "Expected AUTH_REQUIRED error"
fi

echo ""

# ── Test 3: Authenticate + Ping ─────────────────────────────────

info "Test 3: Authenticate with JWT then Ping"
AUTH_MSG="{\"type\":\"Authenticate\",\"payload\":{\"token\":\"${JWT_TOKEN}\"}}"
PING_MSG='{"type":"Ping","payload":{"timestamp":12345}}'

# Send auth + ping, read up to 3 messages (AuthResult, StatusUpdate, Pong)
RESPONSES=$(printf '%s\n%s\n' "$AUTH_MSG" "$PING_MSG" | websocat --max-messages 3 "$URL" 2>/dev/null)

if echo "$RESPONSES" | grep -q '"AuthResult"'; then
    pass "Authentication accepted"
else
    echo "  Responses: $RESPONSES"
    fail "AuthResult not found in response"
fi

if echo "$RESPONSES" | grep -q '"Pong"'; then
    pass "Pong received after auth"
else
    echo "  Responses: $RESPONSES"
    fail "Pong not found in response"
fi

echo ""

# ── Test 4: Authenticate + ListProjects ──────────────────────────

info "Test 4: Authenticate then ListProjects"
LIST_MSG='{"type":"ListProjects"}'

RESPONSES=$(printf '%s\n%s\n' "$AUTH_MSG" "$LIST_MSG" | websocat --max-messages 3 "$URL" 2>/dev/null)

if echo "$RESPONSES" | grep -q '"ProjectList"'; then
    pass "ProjectList received"
else
    echo "  Responses: $RESPONSES"
    fail "ProjectList not found in response"
fi

echo ""

# ── Test 5: Authenticate + GetHistory ────────────────────────────

info "Test 5: Authenticate then GetHistory"
HISTORY_MSG='{"type":"GetHistory","payload":{"limit":10}}'

RESPONSES=$(printf '%s\n%s\n' "$AUTH_MSG" "$HISTORY_MSG" | websocat --max-messages 3 "$URL" 2>/dev/null)

if echo "$RESPONSES" | grep -q '"History"'; then
    pass "History received"
else
    echo "  Responses: $RESPONSES"
    fail "History not found in response"
fi

echo ""

# ── Summary ──────────────────────────────────────────────────────

echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
pass "All automated tests passed!"
echo "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━"
echo ""

# ── Interactive prompt test (manual) ─────────────────────────────

info "To test SendPrompt interactively, run:"
echo ""
echo "  websocat ${URL}"
echo ""
echo "  Then paste these messages one at a time:"
echo ""
echo "  ${AUTH_MSG}"
echo ""
echo "  (wait for AuthResult + StatusUpdate)"
echo ""
echo '  {"type":"SendPrompt","payload":{"id":"00000000-0000-0000-0000-000000000001","prompt":"Say hello","project_path":null,"context_files":[],"auto_approve":false}}'
echo ""
echo "  (watch OutputChunks stream in. If a PermissionRequest appears, respond with:)"
echo '  {"type":"PermissionResponse","payload":{"request_id":"<UUID_FROM_REQUEST>","approved":true}}'
echo ""
