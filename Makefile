.PHONY: lint test

# CI sets CARGO_CMD=forge so builds run on the Forge backend.
CARGO_CMD ?= cargo

lint:
	CARGO_BUILD_WARNINGS=deny $(CARGO_CMD) check --all-targets --all-features

test:
	$(CARGO_CMD) test --all-features

.PHONY: clean
clean:
	@if test -L ./target || { test -e ./target && ! test -d ./target; }; then \
	  printf '%s\n' 'make clean: ./target must be a local build directory' >&2; exit 1; \
	fi
	rm -rf -- ./target
