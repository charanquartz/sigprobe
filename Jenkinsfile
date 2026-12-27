// Jenkinsfile — SigProbe CI/CD & Linux Artifact Publisher
// PRs run fast lint + test checks; main & tags build, smoke-test, package (.tar.gz + .deb + SHA256SUMS), and archive artifacts.

pipeline {
    agent any

    options {
        buildDiscarder(logRotator(
            daysToKeepStr: '30',
            numToKeepStr: '10',
            artifactDaysToKeepStr: '30',
            artifactNumToKeepStr: '10'
        ))
        timestamps()
        ansiColor('xterm')
        timeout(time: 20, unit: 'MINUTES')
        disableConcurrentBuilds(abortPrevious: true)
    }

    environment {
        CARGO_TERM_COLOR = 'always'
        RUST_BACKTRACE   = '1'
        CARGO_TARGET_DIR = "${env.HOME}/.cache/sigprobe-target"
        DIST_DIR         = 'dist'
    }

    stages {
        stage('Toolchain & Dependency Check') {
            steps {
                sh '''
                    set -euo pipefail
                    export PATH="$HOME/.cargo/bin:$PATH"
                    mkdir -p "${CARGO_TARGET_DIR}"
                    rustc --version
                    cargo --version
                    pkg-config --modversion gtk4 libadwaita-1
                    openocd --version 2>&1 | head -n 1 || echo "openocd optional on build agent"
                    free -h
                '''
            }
        }

        stage('Format & Clippy') {
            steps {
                sh '''
                    set -euo pipefail
                    export PATH="$HOME/.cargo/bin:$PATH"
                    cargo fmt --all -- --check
                    cargo clippy --workspace --all-targets -- -D warnings
                '''
            }
        }

        stage('Unit & Integration Tests') {
            steps {
                sh '''
                    set -euo pipefail
                    export PATH="$HOME/.cargo/bin:$PATH"
                    cargo test --workspace -- --nocapture
                '''
            }
        }

        stage('Build Release Binaries') {
            when {
                anyOf {
                    branch 'main'
                    buildingTag()
                }
            }
            steps {
                sh '''
                    set -euo pipefail
                    export PATH="$HOME/.cargo/bin:$PATH"
                    cargo build --release --workspace
                    ls -lh "${CARGO_TARGET_DIR}/release/sigprobe" "${CARGO_TARGET_DIR}/release/sigprobe-cli"
                '''
            }
        }

        stage('CLI Smoke & Multi-Board Verification') {
            when {
                anyOf {
                    branch 'main'
                    buildingTag()
                }
            }
            steps {
                sh '''
                    set -euo pipefail
                    CLI="${CARGO_TARGET_DIR}/release/sigprobe-cli"
                    "${CLI}" --mode sim-fleet check
                    "${CLI}" --mode sim-fleet soak --cycles 3 --interval-ms 10
                    "${CLI}" --mode sim-nominal spi-xfer "9F 00 00 00"
                    "${CLI}" --mode sim-nominal openocd-cmd "scan_chain"
                    "${CLI}" --mode sim-nominal uart-cmd "bdinfo"
                    "${CLI}" --mode sim-fleet flash generate-sample /tmp/sigprobe-ci.mot --len 4K
                    "${CLI}" --mode sim-fleet flash inspect /tmp/sigprobe-ci.mot
                    "${CLI}" --mode sim-fleet flash write /tmp/sigprobe-ci.mot
                    "${CLI}" --mode sim-fleet flash erase --len 4K
                    rm -f /tmp/sigprobe-ci.mot
                    "${CLI}" --mode sim-fleet report --format csv > /tmp/sigprobe-smoke.csv
                    test "$(wc -l < /tmp/sigprobe-smoke.csv)" -eq 7
                    rm -f /tmp/sigprobe-smoke.csv
                '''
            }
        }

        stage('Package Linux Artifacts (.tar.gz & .deb)') {
            when {
                anyOf {
                    branch 'main'
                    buildingTag()
                }
            }
            steps {
                sh '''
                    set -euo pipefail
                    VERSION="$(awk -F'"' '/^version *=/{print $2; exit}' Cargo.toml)"
                    ARCH="$(dpkg --print-architecture 2>/dev/null || echo amd64)"
                    BUNDLE="sigprobe-${VERSION}-linux-x86_64"
                    REL="${CARGO_TARGET_DIR}/release"

                    rm -rf "${DIST_DIR}"
                    mkdir -p "${DIST_DIR}/${BUNDLE}/assets"

                    install -m 0755 "${REL}/sigprobe" "${DIST_DIR}/${BUNDLE}/sigprobe"
                    install -m 0755 "${REL}/sigprobe-cli" "${DIST_DIR}/${BUNDLE}/sigprobe-cli"
                    install -m 0644 README.md BUILD.md "${DIST_DIR}/${BUNDLE}/"
                    install -m 0644 assets/99-sigprobe.rules "${DIST_DIR}/${BUNDLE}/assets/"
                    install -m 0644 assets/in.cqrtz.SigProbe.desktop "${DIST_DIR}/${BUNDLE}/assets/"
                    install -m 0644 assets/in.cqrtz.SigProbe.svg "${DIST_DIR}/${BUNDLE}/assets/"

                    tar -C "${DIST_DIR}" -czf "${DIST_DIR}/${BUNDLE}.tar.gz" "${BUNDLE}"
                    rm -rf "${DIST_DIR}/${BUNDLE}"

                    if command -v dpkg-deb >/dev/null 2>&1; then
                        DEB_ROOT="${DIST_DIR}/deb-pkg"
                        mkdir -p \
                            "${DEB_ROOT}/DEBIAN" \
                            "${DEB_ROOT}/usr/bin" \
                            "${DEB_ROOT}/usr/share/applications" \
                            "${DEB_ROOT}/usr/share/icons/hicolor/scalable/apps" \
                            "${DEB_ROOT}/usr/lib/udev/rules.d"

                        install -m 0755 "${REL}/sigprobe" "${DEB_ROOT}/usr/bin/sigprobe"
                        install -m 0755 "${REL}/sigprobe-cli" "${DEB_ROOT}/usr/bin/sigprobe-cli"
                        install -m 0644 assets/in.cqrtz.SigProbe.desktop "${DEB_ROOT}/usr/share/applications/"
                        install -m 0644 assets/in.cqrtz.SigProbe.svg "${DEB_ROOT}/usr/share/icons/hicolor/scalable/apps/"
                        install -m 0644 assets/99-sigprobe.rules "${DEB_ROOT}/usr/lib/udev/rules.d/"

                        cat > "${DEB_ROOT}/DEBIAN/control" <<EOF
Package: sigprobe
Version: ${VERSION}
Section: devel
Priority: optional
Architecture: ${ARCH}
Depends: libgtk-4-1, libadwaita-1-0
Recommends: openocd
Maintainer: Charan Velusamy <charan.velusamy@cqrtz.in>
Description: Multi-board Linux hardware debugger for JTAG, Cheetah SPI, and Renesas boards
 Native Rust + GTK4 + Libadwaita desktop workbench and CLI for signal quality,
 TAP chain scanning, SPI bitrate sweeps, UART diagnostics, and soak testing.
EOF

                        printf '%s\\n' '#!/bin/sh' 'udevadm control --reload-rules 2>/dev/null || true' 'udevadm trigger 2>/dev/null || true' 'exit 0' > "${DEB_ROOT}/DEBIAN/postinst"
                        chmod 0755 "${DEB_ROOT}/DEBIAN/postinst"

                        dpkg-deb --build --root-owner-group "${DEB_ROOT}" "${DIST_DIR}/sigprobe_${VERSION}_${ARCH}.deb"
                        rm -rf "${DEB_ROOT}"
                    fi

                    (cd "${DIST_DIR}" && sha256sum sigprobe-* sigprobe_* 2>/dev/null > SHA256SUMS.txt)
                    ls -lh "${DIST_DIR}"
                    cat "${DIST_DIR}/SHA256SUMS.txt"
                '''
            }
        }
    }

    post {
        always {
            archiveArtifacts artifacts: 'dist/*', fingerprint: true, allowEmptyArchive: true
        }
    }
}
