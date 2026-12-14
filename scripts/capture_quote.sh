#!/bin/sh
# Evidence capture only; raw report_data must be exactly 64 bytes (hex).
# dstack API compatibility must be tested on selected CVM image.
set -eu
case "${1:-}" in *[!0-9a-fA-F]*|'') echo 'Specify 128 hex characters' >&2; exit 1;; esac
[ "${#1}" -eq 128 ] || { echo 'Expected 64 bytes' >&2; exit 1; }
curl --fail --silent --show-error --unix-socket /var/run/dstack.sock "http://localhost/GetQuote?report_data=0x$1"
