# Publishing Yog crates

English | [Русский](PUBLISHING.ru.md) | [简体中文](PUBLISHING.zh-CN.md)

Crates are published by the repository's `publish-crates.yml` workflow
through crates.io Trusted Publishing. No permanent registry token is stored
in GitHub Actions.

## Prepare a release

Use the repository-pinned Rust toolchain from the `rust/` directory:

```sh
bash release.sh --all --minor --no-publish
```

For a targeted release, pass all changed roots in one command:

```sh
bash release.sh yog-script-analyze yog-cli --minor --dry-run
```

The plan includes the union of their transitive dependents in dependency order, bumping each crate only once. Remove `--dry-run` and add `--no-publish` to prepare the reviewed changes.

The script updates the versions, internal dependency requirements, README command examples, CLI offline API fallback and lockfile,
then checks the whole workspace, formatting and strict Clippy. It never uploads crates or creates a commit/tag, even without `--no-publish`. The legacy direct `--publish-only` mode is rejected in favor of OIDC. Review and
commit the changes on `master`, and wait for the required native CI checks
on that commit. Do not bump versions again when resuming an interrupted publish.

## Publish the reviewed commit

Use the **Publish Rust crates** workflow with the full reviewed commit SHA
and an explicit space-separated list of packages. Keep `publish` unchecked
for a dry run. The workflow verifies package artifacts before requesting
temporary credentials.

Automation may also submit a commit changing only `rust/release-request.json`,
whose parent is the reviewed release commit:

```json
{
  "expected_sha": "<full parent commit SHA>",
  "packages": ["yog-abi", "yog-core"],
  "publish": true
}
```

This example is illustrative, not a release plan. Select the complete set of
changed packages, including required workspace dependencies. Normal source
commits do not trigger publication.

The shared Substrate publishing action checks the exact versions against the
sparse index, honors the registry's `Retry-After` delay, and skips versions
already published when resuming. It does not silently retry compile failures.
After a successful run, verify the expected versions and update downstream
crates.io dependencies and lockfiles. Do not use the setup-only token that
was used to register the trusted publishers.

## Publish loader binaries without a permanent token

Prepare the release version in `version.properties` and its release notes. The existing **Release** workflow builds the 11 loader/Minecraft JARs and runtime symbols on the source commit; wait for its success and Rust quality/Debugger CI. If needed, publish the reviewed crate changes first. Then an authorized commit changing only `binary-release-request.json` can publish the already-built assets, creating the version tag at the exact reviewed source commit. `expected_sha` is the current parent; it may differ from `source_sha` only by a successful crate-release-request commit. `run_id` must be the successful Release workflow's run for `source_sha` (illustrative value below). Existing direct tag releases still work.

```json
{
  "expected_sha": "<full current parent SHA>",
  "source_sha": "<full reviewed source SHA>",
  "version": "0.7.0-beta.6",
  "run_id": 123456789,
  "publish": true
}
```
