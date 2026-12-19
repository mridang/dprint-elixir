.PHONY: default build lint test docs clean

ROOT_BUILD_DIR := $(abspath build)
PLUGIN := elixir
TARGET := wasm32-unknown-unknown
# The tree-sitter C grammar is compiled for wasm32 against the bundled sysroot headers.
export CFLAGS_wasm32_unknown_unknown ?= -I$(CURDIR)/sysroot

default: build

build:
	mkdir -p $(ROOT_BUILD_DIR)
	cargo build --release --target $(TARGET)
	cp target/$(TARGET)/release/dprint_plugin_elixir.wasm $(ROOT_BUILD_DIR)/$(PLUGIN).wasm

lint:
	cargo fmt --all
	cargo clippy --all-targets --all-features -- -D warnings

test:
	cargo test --all --all-features

docs:
	cargo doc --no-deps --target $(TARGET)
	mkdir -p $(ROOT_BUILD_DIR)/docs
	cp -R target/$(TARGET)/doc/. $(ROOT_BUILD_DIR)/docs

clean:
	cargo clean
	rm -rf $(ROOT_BUILD_DIR)
	git ls-files --others --ignored --exclude-standard --directory | sed 's:/$$::' | while IFS= read -r path; do \
		if git check-attr --all -- "$$path" | grep -q ': clean: keep$$'; then \
			echo "keep $$path"; \
		elif [ "$(DELETE)" = 1 ]; then \
			echo "remove $$path"; rm -rf -- "$$path"; \
		else \
			echo "would remove $$path"; \
		fi; \
	done
