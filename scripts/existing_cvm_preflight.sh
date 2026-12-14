#!/usr/bin/env bash
# Run on the existing CVM as an authorized operator. No container or volume changes.
set -euo pipefail
if [[ $# != 1 ]]; then echo "Usage: $0 <current-router-container-name>" >&2; exit 2; fi
name="$1"
[[ "$name" =~ ^[a-zA-Z0-9][a-zA-Z0-9_.-]*$ ]] || exit 2
command -v docker >/dev/null
printf 'Docker: '; docker version --format '{{.Server.Version}}'
printf 'Architecture: '; uname -m
printf 'dstack socket present: '; if [[ -S /var/run/dstack.sock ]]; then echo yes; else echo no; fi
printf 'Existing router (only selected non-secret fields):\n'
docker inspect --type container --format 'Name={{.Name}} ImageID={{.Image}} Status={{.State.Status}} Project={{index .Config.Labels "com.docker.compose.project"}}' "$name"
printf 'Mounts (volume names and destination; no environment variables):\n'
docker inspect --type container --format '{{range .Mounts}}{{printf "%s %s %s\n" .Type .Name .Destination}}{{end}}' "$name"
printf 'No changes made. Check the schema/migration history locally before any cutover.\n'
