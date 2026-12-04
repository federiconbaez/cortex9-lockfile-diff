.PHONY: all fmt lint hex test demo
BIN := target/release/lockfile-diff
FX := tests/fixtures

all: lint test demo

fmt:
	cargo fmt --all -- --check

hex:
	scripts/check-hexagonal.sh

lint: fmt hex
	cargo clippy --all-targets -- -D warnings

test:
	cargo test --release

demo:
	cargo build --release --quiet
	@echo "== informe Markdown para el PR (Cargo: tokio 1.36 → 1.40)"
	$(BIN) --repo $(FX)/cargo-tokio-minor old/Cargo.lock new/Cargo.lock --format md
	@echo "== npm: dependencia nueva con install script"
	$(BIN) --repo $(FX)/npm-install-script old/package-lock.json new/package-lock.json
	@echo "== gate de CI: --fail-on breaking debe salir con 2"
	@$(BIN) --repo $(FX)/poetry-urllib3-major old/poetry.lock new/poetry.lock --fail-on breaking >/dev/null; \
	  rc=$$?; echo "código de salida: $$rc"; test $$rc -eq 2
