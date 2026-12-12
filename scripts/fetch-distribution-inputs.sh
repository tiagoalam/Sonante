#!/usr/bin/env bash
set -euo pipefail

output=$1
asset_id=${INPUT_ASSET_ID:-}
public_url=${INPUT_URL:-}
digest=${INPUT_SHA:-}
max_size=1073741824
options=(--fail --silent --proto '=https' --max-time 900 --max-filesize "$max_size" --output "$output")

if [[ ! "$digest" =~ ^[0-9a-f]{64}$ ]]; then
    echo "Expected a reviewed SHA-256 digest" >&2
    exit 1
fi

if [[ -n "$asset_id" ]]; then
    if [[ -n "$public_url" || ! "$asset_id" =~ ^[1-9][0-9]{0,19}$ ||
          ! "${GITHUB_REPOSITORY:-}" =~ ^[a-zA-Z0-9_-]+/[a-zA-Z0-9_.-]+$ ||
          "${GITHUB_REPOSITORY##*/}" == . || "${GITHUB_REPOSITORY##*/}" == .. ||
          -z "${GH_TOKEN:-}" || "${GH_TOKEN}" =~ [[:cntrl:][:space:]] ]]; then
        echo "Invalid repository asset selection" >&2
        exit 1
    fi
    api="https://api.github.com/repos/$GITHUB_REPOSITORY/releases/assets/$asset_id"
    # Do not follow redirects on the authenticated request.
    response=$(printf 'Authorization: Bearer %s\n' "$GH_TOKEN" |
        env -u GH_TOKEN curl -q "${options[@]}" --header @- --header 'Accept: application/octet-stream' \
            --write-out '%{http_code}\n%{redirect_url}' -- "$api")
    status=${response%%$'\n'*}
    if [[ $status == 302 ]]; then
        redirect=${response#*$'\n'}
        if [[ ! "$redirect" =~ ^https://(release-assets|objects)\.githubusercontent\.com/[^[:space:]]+$ ]]; then
            echo "Unapproved GitHub asset download destination" >&2
            exit 1
        fi
        # Only the signed asset URL is necessary here. Do not forward credentials.
        status=$(env -u GH_TOKEN curl -q "${options[@]}" --write-out '%{http_code}' -- "$redirect")
    fi
    if [[ $status != 200 ]]; then
        echo "Unexpected GitHub asset response" >&2
        exit 1
    fi
else
    if [[ ! "$public_url" =~ ^https://[a-zA-Z0-9.-]+(:[0-9]+)?(/[^[:space:]]*)?$ ]]; then
        echo "Expected a public HTTPS archive or repository asset ID" >&2
        exit 1
    fi
    env -u GH_TOKEN curl -q "${options[@]}" --location --proto-redir '=https' -- "$public_url"
fi

[[ $(stat -c %s -- "$output") -le "$max_size" ]]
printf '%s  %s\n' "$digest" "$output" | sha256sum -c
