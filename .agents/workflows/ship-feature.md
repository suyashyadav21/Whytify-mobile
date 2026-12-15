# Ship feature

Use for any new Whytify feature. Invoke with /ship-feature.

1. Make sure a branch named feat/<feature-name> exists. Create it if not.
2. Read docs/ARCHITECTURE.md. Write a plan artifact and wait for my approval.
3. Implement in small commits.
4. Run, one at a time, and stop on the first failure:
   - cargo fmt --check
   - cargo clippy --all-targets -- -D warnings
   - cargo test
5. Update CHANGELOG.md and docs. If networking changed, update docs/PRIVACY.md.
6. Run the app (cargo run --release) and verify the feature manually.
7. Summarize: what changed, test output, and any follow-ups.
