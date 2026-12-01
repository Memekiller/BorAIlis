# BorAIlis hooks into Aurora's files

BorAIlis is a permanent downstream fork of Aurora Viewer. Its own code lives
in files Aurora never has (`crates/borailis-bridge/`,
`crates/aurora-viewer/src/app/borailis/`, the `docs/borailis-*.md` and
`docs/agent-bridge-plan.md` guides), so a rebase onto a new Aurora release
can only conflict in the hooks below.

Every hook is behind the `borailis` cargo feature (on by default in this
fork) and marked `// BORAILIS:` (or `# BORAILIS:` in TOML), so
`rg -n 'BORAILIS:'` finds them all. Keep each one a line or two that calls
into fork-owned code. A hook added, moved or removed is listed here in the
same commit.

| File | Hook | Why |
|---|---|---|
