CARGO   ?= cargo
BIN     := bin
RUST_MANIFEST := Cargo.toml
APP_MANIFEST := app/Cargo.toml
SERVER_MANIFEST := server/Cargo.toml
TAURI_CLI_VERSION := 2.12.6
PNPM ?= pnpm
RELEASE_TAG ?= v0.0.0-dev
RELEASE_DIR ?= dist/releases/$(RELEASE_TAG)
RELEASE_COMMIT ?= $(shell git rev-parse HEAD 2>/dev/null || echo unknown)
RELEASE_SOURCE_DATE_EPOCH ?= $(shell git log -1 --format=%ct 2>/dev/null || date +%s)
.PHONY: all build cli server-build server-test server-fmt server-vet frontend-install frontend-typecheck frontend-test frontend-build app-build app-dev app-test app-fmt app-vet test journeys target-room target-replay desktop-chat check-browser check-evals line-budget docs fmt vet clean check release-test package package-check release-target release-desktop release-check

all: build

build: cli

cli:
	$(CARGO) build --locked --manifest-path $(RUST_MANIFEST)
	mkdir -p $(BIN)
	# macOS kills an ad-hoc signed binary overwritten in place; replace by
	# rename so the executable lands on a fresh inode every build.
	cp target/debug/tearoom $(BIN)/.tearoom.tmp
	mv -f $(BIN)/.tearoom.tmp $(BIN)/tearoom

test:
	$(CARGO) test --locked --manifest-path $(RUST_MANIFEST)

# Process-level story journeys (docs/evaluations.md): the built
# binary, an isolated service and hc core per test, and a mock Agent
# (tests/mock/mock_agent.py) where a real one would run. A test named
# `known_gap_*` states what the owner expects and fails today
# (docs/architecture/status.md), so it is skipped here; to watch one fail:
#   cargo test --locked --manifest-path $(RUST_MANIFEST) --test service known_gap_ -- --ignored
journeys:
	$(CARGO) test --locked --manifest-path $(RUST_MANIFEST) --test service -- --ignored --skip known_gap_

# Vite owns the static bundle embedded by Tauri and shared by browser checks.
frontend-install:
	$(PNPM) --dir app/ui install --frozen-lockfile

frontend-typecheck: frontend-install
	$(PNPM) --dir app/ui typecheck

frontend-test: frontend-install
	node --test --test-concurrency=1 $$(find app/ui/src -name '*.test.mjs' | sort)

frontend-build: frontend-typecheck
	$(PNPM) --dir app/ui build

server-build: frontend-build
	$(CARGO) build --locked --manifest-path $(SERVER_MANIFEST)

server-test: cli frontend-build
	$(CARGO) test --locked --manifest-path $(SERVER_MANIFEST)

server-fmt:
	$(CARGO) fmt --manifest-path $(SERVER_MANIFEST) -- --check

server-vet: frontend-build
	$(CARGO) clippy --locked --manifest-path $(SERVER_MANIFEST) --all-targets -- -D warnings

# The desktop app is an Outside face over the same Store; build its UI first.
app-build: frontend-build
	$(CARGO) build --locked --manifest-path $(APP_MANIFEST)

app-dev: frontend-install
	cd app && TEAROOM_DEV_CARGO="$(CARGO)" npm exec --yes --package=@tauri-apps/cli@$(TAURI_CLI_VERSION) -- tauri dev --runner ../scripts/app-dev-cargo.sh $(APP_DEV_ARGS) -- --locked --no-default-features

# The desktop app is an Outside face over the same Store; its command-layer
# tests join the check chain like the CLI's. They drive the real `tearoom`
# binary, so it is built first and they exercise this tree, not the last build.
app-test: cli frontend-build
	$(CARGO) test --locked --manifest-path $(APP_MANIFEST)

app-fmt:
	$(CARGO) fmt --manifest-path $(APP_MANIFEST) -- --check

app-vet: frontend-build
	$(CARGO) clippy --locked --manifest-path $(APP_MANIFEST) --all-targets -- -D warnings

# The evaluation set must stay a bidirectional story<->proof map: a marker
# removed from a script or a row removed from the registry fails the check.
check-evals:
	@./scripts/check-evals.sh

# The line-budget ratchet: production files over 300 lines fail only when
# they are new or grew past their recorded count in scripts/line-baseline.txt.
# The baseline only ever shrinks; deleting a line is how a split pays debt off.
line-budget:
	@./scripts/check-line-budget.sh

# E1: the Format-6 Store through the shipped binary — entity and Record
# contracts, atomic status and inbox transactions, idempotent retries, and
# concurrent appends.
target-room: cli
	@./scripts/target-room.sh

# E2: replay across real processes without stored read progress —
# explicit eN boundaries, no session/cursor files, and consistent history
# across processes.
target-replay: cli
	@./scripts/target-replay.sh

# The browser checks use Playwright and Chromium in a separate CI job. Pass
# UI=<dir>/app/dist to check an exported commit instead of the checkout.
desktop-chat:
	$(MAKE) frontend-build
	node scripts/desktop-chat.mjs "$(UI)"

check-browser: desktop-chat

fmt: app-fmt server-fmt
	$(CARGO) fmt --manifest-path $(RUST_MANIFEST) -- --check

vet: app-vet server-vet
	$(CARGO) clippy --locked --manifest-path $(RUST_MANIFEST) --all-targets -- -D warnings

# Documentation rot is silent: a moved file leaves a link that still looks fine in
# a diff. Cheap to check, so it runs with everything else.
docs:
	@./scripts/check-docs.sh

release-test:
	python3 scripts/test-release-package.py

check: fmt vet frontend-test test server-test app-test journeys target-room target-replay check-evals line-budget docs release-test

# Each target must be built on a matching native runner, then assembled.
release-target:
	./scripts/release-package.sh build-target --tag "$(RELEASE_TAG)" --output "$(RELEASE_DIR)" --target "$(RELEASE_TARGET)" --cargo "$(CARGO)" --commit "$(RELEASE_COMMIT)" --source-date-epoch "$(RELEASE_SOURCE_DATE_EPOCH)"

release-desktop:
	./scripts/release-package.sh build-desktop --tag "$(RELEASE_TAG)" --output "$(RELEASE_DIR)" --target "$(RELEASE_TARGET)" --cargo "$(CARGO)" --pnpm "$(PNPM)" --commit "$(RELEASE_COMMIT)" --source-date-epoch "$(RELEASE_SOURCE_DATE_EPOCH)"

package:
	./scripts/release-package.sh assemble --tag "$(RELEASE_TAG)" --output "$(RELEASE_DIR)" --commit "$(RELEASE_COMMIT)" --source-date-epoch "$(RELEASE_SOURCE_DATE_EPOCH)"

package-check: release-check
	@test -n "$(RELEASE_COMPARE_DIR)" || { echo "release: set RELEASE_COMPARE_DIR to a second assembled build" >&2; exit 1; }
	./scripts/release-package.sh check --tag "$(RELEASE_TAG)" --output "$(RELEASE_COMPARE_DIR)" --commit "$(RELEASE_COMMIT)"
	cmp "$(RELEASE_DIR)/SHA256SUMS" "$(RELEASE_COMPARE_DIR)/SHA256SUMS"

release-check:
	./scripts/release-package.sh check --tag "$(RELEASE_TAG)" --output "$(RELEASE_DIR)" --commit "$(RELEASE_COMMIT)"

clean:
	rm -rf $(BIN)
