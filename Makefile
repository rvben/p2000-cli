.PHONY: build test lint check conformance install msrv

# Minimum supported Rust version, read from Cargo.toml.
MSRV := $(shell sed -n 's/^rust-version = "\(.*\)"/\1/p' Cargo.toml)

build:
	cargo build --locked

test:
	cargo test --locked

lint:
	cargo fmt --check
	cargo clippy --locked --all-targets -- -D warnings

check: lint test

msrv:
	rustup toolchain install $(MSRV) --profile minimal
	cargo +$(MSRV) check --locked --all-targets

conformance: build
	clispec score ./target/debug/p2000 regions

install:
	cargo install --locked --path .

.PHONY: wheel sdist check-wheel check-crate
# Match the PEP 517 build backend in pyproject.toml for release builds.
MATURIN = uvx --from maturin==1.16.0 maturin
WHEEL_FLAGS ?=

wheel:
	$(MATURIN) build --release --locked --out dist $(WHEEL_FLAGS)

sdist:
	$(MATURIN) sdist --out dist

check-wheel:
	python3 scripts/check_wheel.py dist

check-crate:
	cargo publish --dry-run --locked

.PHONY: check-sdist github-release publish-registries

check-sdist:
	uvx --isolated --no-cache --from dist/p2000-*.tar.gz p2000 regions > /dev/null

.PHONY: release-notes
release-notes:
	@awk -v version="$(patsubst v%,%,$(RELEASE_TAG))" '/^## / {active = index($$0, "## [" version "]") == 1; next} active {print; if (NF) found=1} END {if (!found) exit 1}' CHANGELOG.md

github-release:
	$(MAKE) --no-print-directory release-notes > dist/notes.md
	gh release create "$(RELEASE_TAG)" --verify-tag --title "$(RELEASE_TAG)" --notes-file dist/notes.md dist/*.whl dist/*.tar.gz

publish-registries:
	python3 scripts/publish_registries.py

.PHONY: release-check
release-check: check
	@python3 -c 'import json, subprocess; hooks = json.loads(subprocess.check_output(["vership", "config", "show"]))["hooks"]; assert hooks.get("post-push") == "make publish-registries", "vership must invoke the local registry publisher"'
