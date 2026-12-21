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
