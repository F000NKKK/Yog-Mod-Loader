# 发布 Yog crates

[English](PUBLISHING.md) | [Русский](PUBLISHING.ru.md) | 简体中文

GitHub Actions 的 publish-crates.yml 通过 crates.io Trusted Publishing 发布 crates，不存放永久 registry token。

## 准备发布

在 rust/ 目录使用固定的 Rust 1.100.0：

```sh
bash release.sh --all --minor --no-publish
```

若只发布部分 crate，请在同一命令中传入所有已修改的根 crate：

```sh
bash release.sh yog-script-analyze yog-cli --minor --dry-run
```

计划按依赖顺序合并其传递依赖方，每个 crate 仅升级一次。移除 `--dry-run` 并添加 `--no-publish` 以准备待审核的变更。

脚本更新版本、内部依赖版本要求、README 命令示例、lockfile 及 CLI 的离线 yog-api 版本，然后执行 check、fmt 和严格 Clippy。脚本不会上传 crates，也不会创建 commit 或 tag，即使未指定 --no-publish。旧的 --publish-only 模式被拒绝。审查变更后提交到 master，等待对应 commit 的CI 检查成功（macOS 暂时在 Linux 上进行交叉检查，见[本机诊断](../docs/native-build.zh-CN.md)）。恢复中断的发布时不要再次升级版本。

## 发布

在 **Publish Rust crates** workflow 中输入完整已审查 SHA 和空格分隔的显式 crate 列表。保持 publish 未勾选可进行 dry run。Workflow 先验证包产物，再请求临时凭证。

自动化也可提交仅修改 rust/release-request.json 的 commit，其父 commit 为已审查的发布版本：

```json
{
  "expected_sha": "<full parent commit SHA>",
  "packages": ["yog-abi", "yog-core"],
  "publish": true
}
```

此为格式示例，而非发布计划。选择全部已变更 crates 及必要的 workspace 依赖。普通源码提交不会触发发布。

Substrate 的共享发布器检查 sparse index 中的精确版本，遵守 registry 的 Retry-After 等待时间，恢复时跳过已发布版本，不会静默重试编译失败。成功后验证预期版本，并更新使用方的 registry 依赖和 lockfile。不要使用此前仅用于配置 Trusted Publishing 的一次性 token。

### 新 crate 首次发布

Trusted Publishing 要求 crate 已存在。创建只限新 crate 名称及 `publish-new`、`trusted-publishing` 权限的短期令牌，并仅保存在 `crates-io` 环境的 `CRATES_IO_BOOTSTRAP_TOKEN` secret 中。授权提交仅修改 `.github/bootstrap-crates-request.json`，其中 `expected_sha` 为当前父提交，`packages` 为按依赖顺序映射名称至精确初始版本的对象，`publish: true`。工作流验证产物，只发布首个版本并配置 `publish-crates.yml` 为受信发布者。之后撤销令牌、删除 secret；中断后只恢复相同版本。

## 不使用永久令牌发布加载器二进制文件

在 `version.properties` 中准备版本及发行说明。等待该源提交的 **Release**（11 个加载器和 Minecraft 版本 JAR、runtime 调试符号）、Rust quality 与 Debugger 全部成功。如有需要，先发布已审核的 crate。随后经授权且仅修改 `binary-release-request.json` 的提交可发布已有构建产物，并在精确的审核源提交上创建版本标签。`expected_sha` 为当前父提交，与 `source_sha` 的差别只能是线性的成功 crate 发布或首次发布请求链。`run_id` 为 `source_sha` 对应的成功 Release 运行编号（下面的数值仅为示例）。原有直接标签发布仍可使用。

```json
{
  "expected_sha": "<full current parent SHA>",
  "source_sha": "<full reviewed source SHA>",
  "version": "0.7.0-beta.6",
  "run_id": 123456789,
  "publish": true
}
```
