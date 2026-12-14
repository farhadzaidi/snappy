# shellcheck shell=bash
# Sourced by the container suites that package stand-ins for Snappy's programs: nfpm, which
# the release workflow builds the Linux packages with from packaging/linux/nfpm.yaml, taken
# from its image for this machine's architecture.

# The version ship's package-linux pins.
nfpm_image=goreleaser/nfpm:v2.49.0

# Copies nfpm to $1, once.
fetch_nfpm() {
    local target="$1" container
    [[ -x "$target" ]] && return 0
    mkdir -p "$(dirname "$target")"
    container="$(docker create "$nfpm_image")"
    docker cp "$container:/usr/bin/nfpm" "$target" >/dev/null
    docker rm "$container" >/dev/null
}
