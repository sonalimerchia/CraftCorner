# Each <dir>/charts/<name>.dot renders to <dir>/<name>.svg
DOT_FILES := $(wildcard */charts/*.dot)

.PHONY: regenerate-charts
regenerate-charts:
	@set -e; for f in $(DOT_FILES); do \
		out="$$(dirname "$$(dirname "$$f")")/$$(basename "$$f" .dot).svg"; \
		echo "$$f -> $$out"; \
		dot -Tsvg "$$f" -o "$$out"; \
	done
