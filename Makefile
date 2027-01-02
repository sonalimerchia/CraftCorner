# Each <dir>/charts/<name>.dot renders to <dir>/charts/gen/<name>.svg
DOT_FILES := $(wildcard */charts/*.dot)

.PHONY: regenerate-charts
regenerate-charts:
	@set -e; for f in $(DOT_FILES); do \
		out="$$(dirname "$$f")/gen/$$(basename "$$f" .dot).svg"; \
		mkdir -p "$$(dirname "$$out")"; \
		echo "$$f -> $$out"; \
		dot -Tsvg "$$f" -o "$$out"; \
	done
