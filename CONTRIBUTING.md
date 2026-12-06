# Como contribuir

Obrigado pelo interesse. A Lalia é GPL-3.0-or-later: ao enviar uma contribuição, você concorda em licenciá-la nesses termos.

## Antes de começar

- Abra uma issue para mudanças grandes, para combinar a direção antes de codar.
- Veja o [BUILD.md](BUILD.md) para compilar.

## Antes de enviar um pull request

```bash
bun install
bun run lint
bun run check:translations
bun run build
cargo test --manifest-path lalia-core/Cargo.toml
cd extensao && npm test
```

- Todo texto que o usuário vê entra em português e em inglês (`src/i18n/locales/`).
- Não inclua áudios, livros, textos ditados, caminhos da sua pasta de usuário, e-mails, chaves ou tokens. Modelos (`.gguf`, `.bin`, `.onnx`) não vão para o repositório.
- Mudanças em regras de texto (`lalia-core`) precisam de teste com casos reais de português e com casos que não devem mudar.

## Relatar um problema

Use o modelo de bug. Não cole texto ditado nem conteúdo pessoal; se precisar mostrar um erro, copie só a mensagem.
