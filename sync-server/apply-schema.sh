#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
database_id=${1:?D1 database ID required}
query() {
    ./node_modules/.bin/cf d1 query "$database_id" --sql "$1"
}
query "$(cat schema.sql)" >/dev/null
columns=$(query 'PRAGMA table_info(progress)')
if [[ "$columns" != *watch_month_ms* ]]; then
    query "$(cat migrations/0001_watch_periods.sql)" >/dev/null
fi
query 'SELECT watch_month_ms, watch_year_ms FROM progress LIMIT 0' >/dev/null
