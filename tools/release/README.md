# Cutting a release

1. Set the version in `firmware/Cargo.toml` (`[workspace.package]`) and
   `firmware/device/Cargo.toml`, then run `cargo check` in `firmware/` and
   `firmware/device/` so both `Cargo.lock` files follow.
2. Add a `## [X.Y.Z] - YYYY-MM-DD` section at the top of `CHANGELOG.md`, and its
   compare link at the bottom. Write it for a user: what changed, and anything they
   must do when updating. Preview the release notes with
   `tools/release/changelog_section.sh X.Y.Z`.
3. Merge that to `main`. The pull request's `version` check fails if the two versions
   differ or the changelog has no section for the version.
4. Tag and push: `git tag vX.Y.Z && git push origin vX.Y.Z`.

The tag runs `.github/workflows/release.yml`, which builds everything and publishes a
GitHub release. Its notes are the changelog section, then the update instructions,
then a link to the full list of commits.

The case goes out as `stratumzero-case-vX.Y.Z.zip`, made by `case_bundle.sh` from the
files checked in under `boards/stratumzero/case/`. Nothing is rebuilt in CI: when the
case changes, rebuild and commit its STL, 3MF and STEP files before tagging.
