# List available recipes (default when running bare `just`).
default:
    @just --list

# Bump workspace version, commit, tag v<ver>, and push to trigger Release CI ([version|patch|minor|major] [--dry-run]).
release *args:
    ./scripts/release.sh {{args}}

# Wait for Release CI and promote [tag] off pre-release to Latest ([tag]).
promote *args:
    ./scripts/promote.sh {{args}}

# Run standalone headless verification suite.
verify:
    ./scripts/verify-headless.sh
