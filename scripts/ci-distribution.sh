#!/usr/bin/env bash
set -euo pipefail
umask 022
phase=$1
target=$2
case "$target" in
    deb-arm64) expected=aarch64; . /etc/os-release; [[ $ID == debian && $VERSION_ID == 13 ]] ;;
    deb-amd64) expected=x86_64; . /etc/os-release; [[ $ID == ubuntu && $VERSION_ID == 22.04 ]] ;;
    rpm-x86_64)
        expected=x86_64
        . /etc/os-release
        if [[ $phase == install-check ]]; then
            [[ $ID == fedora ]]
        else
            [[ $ID == ubuntu && $VERSION_ID == 22.04 ]]
        fi
        ;;
    arch-x86_64) expected=x86_64; . /etc/os-release; [[ $ID == arch ]] ;;
    *) exit 2 ;;
esac
[[ $(uname -m) == "$expected" ]]
runtime=usr/lib/sonante/runtimes/v1

case "$phase" in
    build|preflight-only)
        git config --global --add safe.directory /repo
        features=custom-protocol
        if [[ $target == arch-x86_64 ]]; then features+=,arch-runtime-profile; fi
        if [[ $target == rpm-x86_64 ]]; then features+=,rpm-runtime-profile; fi
        export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 CARGO_TARGET_DIR=/repo/src-tauri/target
        for tool in git cargo rustc node npm pkg-config cc python3 readelf ldd tar; do
            command -v "$tool" >/dev/null
        done
        toolchain() {
            rustc --version
            cargo --version
            node --version
            npm --version
            cc -dumpfullversion
        }
        before=$(toolchain)
        if [[ $target == deb-* ]]; then
            python3 scripts/ci-distribution.py provision-deb "$target" /work/inputs
        elif [[ $target == rpm-x86_64 ]]; then
            python3 scripts/ci-distribution.py provision-deb deb-amd64 ci/images/jammy-amd64
            for tool in rpm rpmbuild bsdtar; do
                command -v "$tool" >/dev/null
            done
        fi
        after=$(toolchain)
        if [[ $before != "$after" ]]; then
            printf 'Toolchain changed after provisioning:\n%s\n->\n%s\n' "$before" "$after" >&2
            exit 1
        fi
        pkg-config --exists openssl
        pkg-config --atleast-version=2.40 webkit2gtk-4.1
        python3 scripts/ci-distribution.py preflight "$target" /work/inputs /work/preflight
        rm -rf /work/preflight
        if [[ $phase == preflight-only ]]; then
            python3 scripts/ci-distribution.py preflight-container-boundary "$RUNNER_UID" "$RUNNER_GID"
            exit 0
        fi
        npm ci
        npm run tauri -- build --no-bundle --features "$features" -- --locked
        cargo build --manifest-path src-tauri/Cargo.toml --release --locked \
            --features "$features" --example runtime_resources_probe
        python3 scripts/ci-distribution.py prepare "$target" /work/inputs /work/candidate \
            src-tauri/target/release/sonante src-tauri/target/release/examples/runtime_resources_probe "$3"
        {
            cat /etc/os-release
            rustc --version
            node --version
            npm --version
            pkg-config --modversion webkit2gtk-4.1 openssl
            df -h .
        } > /work/candidate/environment.txt
        python3 scripts/ci-distribution.py finalize /work/candidate "$4" "$5" \
            /work/candidate.tar "$RUNNER_UID" "$RUNNER_GID"
        ;;
    package)
        git config --global --add safe.directory /repo
        candidate=/work/candidate
        python3 scripts/ci-distribution.py verify "$target" "$candidate" "$3"
        args=()
        if [[ $target != deb-* ]]; then args+=(--baseline "$candidate/baseline"); fi
        python3 scripts/complete-packages.py distribution --target "$target" \
            --runtime "$candidate/layout/$runtime" --output /work/packages \
            --app "$candidate/sonante" --receipt "$candidate/materials/receipt.json" \
            --revision "$4" "${args[@]}"
        ;;
    install-check)
        # Start with the independent destination image, then let its package manager
        # resolve and install dependencies. No graphical session or user library.
        case "$target" in
            deb-*)
                apt-get update
                apt-get install -y --no-install-recommends /work/packages/*.deb
                dpkg-deb -e /work/packages/*.deb /tmp/sonante-control
                fixture=$(mktemp -d)
                mkdir -p "$fixture/usr/lib"
                chmod 0775 "$fixture/usr/lib"
                if DPKG_ROOT="$fixture" /tmp/sonante-control/preinst install 2>/tmp/sonante-preinst.log; then
                    echo 'Preinst accepted a writable ancestor' >&2
                    exit 1
                fi
                grep -F 'unsafe runtime ancestor' /tmp/sonante-preinst.log
                ;;
            rpm-*) dnf -y install /work/packages/*.rpm ;;
            arch-*) pacman -Sy --noconfirm && pacman -U --noconfirm /work/packages/*.pkg.tar.zst ;;
        esac
        mkdir -m 0755 /opt/sonante-ci
        install -m 0755 /work/candidate/probe /opt/sonante-ci/probe
        runuser -u nobody -- /opt/sonante-ci/probe
        original_mode=$(stat -c '%a' /usr/lib)
        trap 'chmod "$original_mode" /usr/lib' EXIT
        chmod g+w /usr/lib
        if runuser -u nobody -- /opt/sonante-ci/probe >/tmp/sonante-probe.log 2>&1; then
            echo 'Release resolver accepted a writable ancestor' >&2
            exit 1
        fi
        grep -F SONANTE_RUNTIME_UNTRUSTED /tmp/sonante-probe.log
        chmod "$original_mode" /usr/lib
        trap - EXIT
        python3 scripts/ci-distribution.py installed "/$runtime"
        ldd /usr/bin/sonante | tee /tmp/sonante-app-ldd
        ! grep -F 'not found' /tmp/sonante-app-ldd
        ;;
    *) exit 2 ;;
esac
