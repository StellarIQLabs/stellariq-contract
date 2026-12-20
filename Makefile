# Runs the same checks as .github/workflows/ci.yml, in the same order.

.DEFAULT_GOAL := help
.PHONY: help check fmt clippy test build

help: ## List targets
	@grep -E '^[a-z]+:.*##' $(firstword $(MAKEFILE_LIST)) | awk -F':.*## ' '{printf "  %-8s %s\n", $$1, $$2}'

check: ## Run every CI check: fmt, clippy, test, build
	$(MAKE) fmt
	$(MAKE) clippy
	$(MAKE) test
	$(MAKE) build

fmt: ## Check formatting
	cargo fmt --all --check

clippy: ## Lint with warnings as errors
	cargo clippy --workspace --all-targets -- -D warnings

test: ## Run all tests
	cargo test --workspace

build: ## Build the WASM and confirm the artifact exists
	stellar contract build
	ls -lh target/wasm32v1-none/release/stellariq_donations.wasm
