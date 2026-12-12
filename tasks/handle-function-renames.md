# Handle Function Renames and Moves in Symbol Diffing

## Description
`compute_file_diff` currently matches symbols across `before` and `after` trees by `(SymbolKind, qualified_name, occurrence_index)`. If a function is renamed in the same diff, it appears as `Removed` + `Added` rather than `Modified`.

## Suggested Fix
Add a secondary similarity-matching pass over unmatched `(Removed, Added)` pairs of the same `SymbolKind` using structural body similarity or line-hunk overlap.
