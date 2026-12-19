# Kalmcombeへのコントリビューション

## ライセンス

あなたが明示的に別段の意思表示をしない限り、Apache-2.0ライセンスの定義に従い、あなたが本プロジェクトへの取り込みを意図して提出したコントリビューションは、追加の条項や条件なしにMIT OR Apache-2.0のデュアルライセンスとなります。

## 開発ワークフロー

### ブランチとプルリクエスト

- 開発は`main`ブランチを基点に行います。
- `main`への直接のpushは禁止されています。必ずブランチを作成し、プルリクエストを作成してください。
- プルリクエストをマージするには、すべてのステータスチェックに合格し、1件以上の承認を得る必要があります。

### ローカルでのチェック

プルリクエストを作成する前に、ローカルで次のコマンドを実行してください。

```bash
cargo test --locked --workspace -- --nocapture
cargo clippy --tests --workspace --locked -- --deny warnings
cargo +nightly-2026-11-17 fmt --check
yamlfmt -lint ./.github/workflows/*.yml  # Actionsのファイルを変更した場合のみ
```

### 依存関係の追加

依存関係を追加した場合は、次のコマンドも実行してください。

```bash
cargo audit
```

なお、コピーレフトライセンスの依存関係は追加できません。

### コミットメッセージとプルリクエストのタイトル

コミットメッセージとプルリクエストのタイトルは[`@commitlint/config-conventional`](https://github.com/conventional-changelog/commitlint/tree/master/%40commitlint/config-conventional)に従う必要があります。
