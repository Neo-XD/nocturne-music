# Nocturne Music — Agent Standards

Stack: Rust (Tauri v2, libmpv, SQLite, tokio), TypeScript (SvelteKit 5, Tailwind CSS, pnpm).

## Engineering Standards
- **Quality gates, in order:** format/lint (`cargo fmt --all`) -> typecheck (`cargo check -p nocturne-app`, `pnpm --dir ui check`) -> build/tests (`pnpm --dir ui build`, `cargo test`). Never run tests before format and typecheck pass clean.
- **Comments explain why, not what — one line max.** Write a comment only when the code would mislead a careful reader without it. No multi-line comment blocks, no banners, no workflow history.
- **Commits are one line.** Conventional format `type(scope): description` (max ~72 chars). No body, no bullet lists, and no `Co-Authored-By` or AI-attribution trailers.
- **Handle errors specifically.** Never swallow errors with catch-alls; narrow the error and recover or propagate with context.
- **Search before changing shared symbols.** Check all usages across `src-tauri/`, `crates/`, and `ui/src/` before modifying shared APIs or types.
