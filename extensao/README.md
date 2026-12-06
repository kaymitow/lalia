# Lalia Leitor (extensão)

Extensão (Manifest V3) que só **lê** em voz alta: página, seleção, "a partir daqui", PDF e EPUB. Funciona em Chrome, Edge, Brave e outros navegadores baseados em Chromium. Sem framework, JavaScript puro em módulos ES. Código novo em GPL-3.0-or-later.

## Instalar

Ainda não está na loja: instale a pasta da extensão (ou o `lalia-leitor.zip` de uma release, descompactado numa pasta que você não vai apagar).

1. Abra a página de extensões do navegador:
   - Chrome: `chrome://extensions`
   - Edge: `edge://extensions`
   - Brave: `brave://extensions`
2. Ligue o **Modo do desenvolvedor** (no Edge, "Modo de desenvolvedor"; no Brave, "Modo do desenvolvedor").
3. Clique em **Carregar sem compactação** (em inglês, "Load unpacked") e escolha a pasta que tem o `manifest.json`.
4. Fixe o ícone da Lalia na barra. Clique nele ou no menu "Ler seleção com a Lalia" para abrir o painel.

Testado no Chrome (ver "Testes"). Edge e Brave: o passo a passo é o mesmo, mas não foi testado neste repositório; se o painel não abrir, escreva o que aconteceu.

Para usar a voz do app, abra a Lalia, pegue o código de pareamento na tela dela e cole no painel. "Resumir e ler" aparece só quando o app está pareado e com uma IA escolhida. "Ouvir depois" manda a página (ou a seleção) para a fila do app.

## Empacotar (release)

```powershell
cd extensao
node empacotar.mjs
```

Gera `extensao/lalia-leitor.zip` (ignorado pelo Git), sem dependências: `manifest.json` na raiz, nomes com `/`, sem `test/`. Passe outro caminho como argumento para mudar o destino.

## Estrutura

- `manifest.json`: permissões mínimas (`activeTab`, `scripting`, `storage`, `offscreen`, `contextMenus`, `sidePanel`, `tts`) e `optional_host_permissions` para `127.0.0.1:47825` e para os três assistentes.
- `src/background.js`: service worker. Dono do estado de leitura (em `storage.session`), do token (no IndexedDB da extensão, nunca exposto a páginas) e das vozes.
- `src/conteudo.js`: script clássico injetado sob demanda. Lê o texto vivo, mapeia posições e destaca a frase com CSS Custom Highlight.
- `src/frases.js`, `limpeza.js`, `posicao.js`, `higienizar.js`, `wav.js`, `api.js`: lógica pura, testada com `node --test`. `api.js` também tem `resumir` (`POST /v1/resumir`) e `fila` (`POST /v1/fila`, "Ouvir depois").
- `empacotar.mjs`: gera o ZIP para release.
- `painel.html`: painel lateral (claro e escuro, teclado, `prefers-reduced-motion`).
- `leitor.html`: abre PDF com texto (pdf.js) e EPUB (JSZip). O HTML do EPUB passa por `higienizar`: sem scripts, sem imagens, sem atributos.
- `src/offscreen.js`: toca o WAV que vem do app.
- `src/traducao.js`: inglês para português, frase por frase, com a Translator API do Chrome (no painel, que é janela; service worker não tem a API). Desligada até a pessoa ligar no painel; o botão "Ler em português" aparece só em página detectada como inglês. Nada sai do computador. Sem a API, mostra "Tradução indisponível neste Chrome" (o fallback pelo app não foi feito).
- `src/textos.js`: textos do painel em pt e en (pelo idioma do Chrome).
- `vendor/`: JSZip 3.10.1, pdf.js 4.10.38, com licença e SHA-256 em `vendor/VERSIONS.md`.

## Permissões (justificativa para a Chrome Web Store)

Propósito único: ler texto em voz alta. Nenhum código remoto: tudo vem no pacote, sem `eval` (CSP `script-src 'self'`, pdf.js com `isEvalSupported: false`).

- `activeTab` + `scripting`: injetar o leitor (`src/conteudo.js`) só na aba em que a pessoa clicou no ícone ou no menu, para pegar o texto e destacar a frase. Sem `<all_urls>`.
- `storage`: posição de leitura por página (hash SHA-256 da URL, no máximo 200). O token do app fica no IndexedDB da origem da extensão, fora do alcance de content scripts (que leem `storage.local`).
- `tts`: voz do sistema, que é o padrão e a reserva quando o app não responde.
- `offscreen` (motivo `AUDIO_PLAYBACK`): tocar o WAV da voz do app, porque o service worker não toca áudio.
- `contextMenus`: "Ler seleção", "Ler a partir daqui" e "Ler esta página".
- `sidePanel`: os controles de leitura.
- Opcional `http://127.0.0.1:47825/*`: falar com o app Lalia no próprio computador; pedido só ao parear.
- Opcionais `chatgpt.com`, `claude.ai`, `gemini.google.com`: "Ouvir última resposta"; cada um pedido só quando a pessoa clica em "Permitir".

Mensagens: o service worker, o offscreen e o leitor só aceitam mensagens de páginas da própria extensão (mesmo id e mesma origem); o content script só aceita do service worker.

## Testes

```powershell
cd extensao
npm test
```

`node --test` roda a lógica pura e a API contra um servidor falso (`test/servidor-falso.js`) (confere Host e Origin, exige Bearer, sem CORS).

Os testes de navegador rodaram com Chrome for Testing 131 e uma cópia da extensão com `host_permissions` no manifesto (só na cópia de teste). Eles não estão no repositório.

## Não feito nesta versão

- Tradução pelo app Lalia (fallback quando o Chrome não tem a Translator API): exigiria dois endpoints novos na API local.
- Tradução não foi testada com o Chrome real: a Translator API e o detector de idioma só foram simulados nos testes.
- Leitura de ChatGPT, Claude e Gemini: os seletores não foram testados nos sites ao vivo.
- Fluxo de permissão opcional e pareamento com o app real.
- "Resumir e ler" e "Ouvir depois" só foram testados com a API simulada (`node --test`). Com o app de verdade, falta conferir a rota `/v1/fila` (outra entrega) e o resumo pela IA.
- Edge e Brave: não testados neste repositório. A origem das chamadas é `chrome-extension://`, como no Chrome, mas isso não foi conferido ao vivo.
- Sem `chrome.tts` (ou sem `chrome.offscreen`), a voz do sistema e a voz do app viram um aviso no painel, sem a leitura de áudio do app.
