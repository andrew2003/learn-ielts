#!/usr/bin/env bash
# Run one command with your keys loaded, e.g. scripts/with_env.sh cargo run -p ai-media
set -euo pipefail
secrets="${LEARN_IELTS_SECRETS:-$HOME/.config/learn-ielts/secrets.env}"
if [[ ! -f "$secrets" ]]; then
  echo "No keys yet. Create $secrets (names: .env.example)" >&2
  exit 1
fi
set -a
# shellcheck disable=SC1090
source "$secrets"
set +a
exec "$@"
