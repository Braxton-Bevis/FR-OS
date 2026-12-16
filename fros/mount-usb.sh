#!/bin/bash
set -eu
[[ "${1:-}" =~ ^[a-z]$ ]] || exit 1
folder="/mnt/$1"
[[ ! -L "$folder" ]] || exit 1
if mountpoint -q "$folder"; then
    test -r "$folder"
    exit
fi
mkdir -p "$folder"
[[ -z "$(ls -A "$folder")" ]] || exit 1
mount -t drvfs "${1^^}:" "$folder" -o ro
