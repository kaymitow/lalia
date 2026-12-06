# Lalia

Ditado, leitura em voz alta, livros em áudio e uma assistente por voz, a Lia, para português do Brasil, tudo no seu computador. Grátis, sem conta e sem telemetria.

> **Versão beta.** A Lalia ainda não foi testada em muitos computadores. Se algo não funcionar, abra uma [issue](https://github.com/kaymitow/lalia/issues).

## O que é

A Lalia faz quatro coisas:

- **Ditado:** segure o atalho (`Ctrl+Espaço`), fale e solte. O texto aparece onde o cursor estiver.
- **Leitor:** a extensão lê páginas e PDFs em voz alta, com uma voz que roda no seu PC.
- **Livros:** transforma um livro (EPUB, TXT, Markdown, DOCX ou PDF) em áudio para ouvir depois.
- **Lia:** uma assistente que você chama pelo painel ou dizendo "Lia". Ela responde perguntas, pesquisa na internet, abre programas e sites, controla música, volume e janelas, escreve onde está o cursor, lê e resume a tela, o texto selecionado e arquivos, e guarda notas e lembretes. A Lia precisa de uma IA: a local, que o app baixa e roda no seu PC, ou uma chave sua de um serviço de IA.

## Recursos

- Transcrição local com vários modelos (Whisper, Parakeet, Qwen3-ASR e outros), escolhidos na primeira abertura.
- Tradução do ditado: "... traduz para o inglês" no fim da fala, ou tudo traduzido sempre.
- Legenda ao vivo do som do PC (vídeos e reuniões), com tradução opcional.
- "Lia, que horas são?": chame a Lia pela voz, sem atalho (opcional; o microfone fica aberto enquanto a opção estiver ligada).
- Leitura de PDF e de imagem com o reconhecimento de texto do Windows.
- Dicionário de palavras e nomes, atalhos de texto (snippets) e comandos de voz.
- Trava na limpeza do texto: a versão corrigida não pode inventar números nem apagar termos do dicionário.
- Esc cancela um ditado; o histórico é opcional e pode guardar só o texto.
- Painel único com `Ctrl+Espaço` para ditar, ler a seleção ou pedir ajuda.
- Aviso de versão nova, uma consulta por dia, desligável em Avançado.

## Instalar (Windows)

1. Baixe `Lalia-<versão>-x64-setup.exe` na [página de releases](https://github.com/kaymitow/lalia/releases/latest).
2. Confira o SHA-256 com o arquivo `.sha256` ao lado, se quiser.
3. Execute o instalador.

**Aviso do SmartScreen:** o instalador não é assinado digitalmente, então o Windows pode mostrar "O Windows protegeu o computador". Clique em **Mais informações** e depois em **Executar assim mesmo**. Só faça isso para o arquivo baixado da página oficial.

## Extensão do navegador (Chrome, Edge e Brave)

1. Baixe `lalia-extensao-<versão>.zip` na mesma página de releases e extraia a pasta.
2. Abra `chrome://extensions` (Chrome), `edge://extensions` (Edge) ou `brave://extensions` (Brave).
3. Ative o **Modo do desenvolvedor**.
4. Clique em **Carregar sem compactação** e escolha a pasta extraída.
5. No app Lalia, pareie a extensão com o código mostrado na tela inicial.

## Modelos e licenças

| Componente                   | Uso                    | Licença                                              |
| ---------------------------- | ---------------------- | ---------------------------------------------------- |
| Whisper (OpenAI)             | Reconhecimento de fala | MIT                                                  |
| Parakeet (NVIDIA)            | Reconhecimento de fala | CC-BY-4.0                                            |
| Silero VAD                   | Detecção de voz        | MIT                                                  |
| Supertonic 3 (via audio.cpp) | Voz para leitura       | OpenRAIL (condições de uso no repositório do modelo) |
| Qwen3-ASR                    | Reconhecimento de fala | Apache-2.0                                           |
| Qwen (via llama.cpp)         | IA local opcional      | Apache-2.0                                           |

Os pesos são baixados de fontes públicas quando você escolhe um modelo. Detalhes em [NOTICE](NOTICE).

## Privacidade

Seu áudio e seus textos ficam no seu computador; não há conta nem telemetria. A internet só é usada para baixar modelos e, uma vez por dia, para ver a versão mais nova no GitHub (desligável em Avançado). Há três exceções, todas escolhidas por você:

- quando a Lia pesquisa, a pergunta vai para a Wikipédia e o DuckDuckGo, ou para o Brave Search ou o Tavily, se você colocar uma chave sua;
- com uma chave de um serviço de IA, o texto de cada pedido vai para esse serviço;
- com a tradução da legenda ligada, o texto da legenda vai para a IA escolhida.

## Compilar

Precisa de [Rust](https://rustup.rs/), [Bun](https://bun.sh/) e, no Windows, do SDK do Vulkan e das ferramentas de C++. O passo a passo está em [BUILD.md](BUILD.md).

```bash
bun install
bun run tauri dev
```

Para gerar o instalador: `bun run tauri build --bundles nsis`.

## Linux

Atalhos globais e colagem variam conforme o ambiente gráfico. No Wayland, configure no próprio sistema um atalho que execute `lalia --toggle-transcription` e instale o `wtype` ou o `dotool` para colar o texto. macOS e Linux herdam o suporte do projeto de origem, mas ainda não foram testados aqui.

## Créditos

- [Handy](https://github.com/cjpais/Handy), de CJ Pais e colaboradores (MIT): base do app de ditado. A Lalia não é afiliada nem endossada pelo projeto Handy.
- [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) e ggml: reconhecimento de fala.
- [audio.cpp](https://github.com/0xShug0/audio.cpp): motor de voz.
- [llama.cpp](https://github.com/ggml-org/llama.cpp): motor da IA local.
- NVIDIA Parakeet (CC-BY-4.0), Supertonic (OpenRAIL) e Qwen (Apache-2.0): modelos. Veja [NOTICE](NOTICE).

## Licença

GPL-3.0-or-later para o código da Lalia ([LICENSE](LICENSE)). O código herdado do Handy continua sob a licença MIT ([LICENSE-HANDY](LICENSE-HANDY)). Contribuições: veja [CONTRIBUTING.md](CONTRIBUTING.md).

---

# Lalia (English)

Dictation, read-aloud, audiobooks and a voice assistant, Lia, for Brazilian Portuguese, all on your computer. Free, no account, no telemetry.

> **Beta.** Lalia has not been tested on many computers yet. If something doesn't work, please open an [issue](https://github.com/kaymitow/lalia/issues).

## What it is

- **Dictation:** hold the shortcut (`Ctrl+Space` on Windows), speak, and let go. The text appears at the cursor.
- **Reader:** a browser extension reads pages and PDFs aloud with a voice that runs on your PC.
- **Books:** turns a book (EPUB, TXT, Markdown, DOCX or PDF) into audio to listen to later.
- **Lia:** an assistant you call from the panel or by saying "Lia". She answers questions, searches the web, opens apps and sites, controls music, volume and windows, writes at the cursor, reads and summarizes the screen, the selected text and files, and keeps notes and reminders. Lia needs an AI: the local one, which the app downloads and runs on your PC, or your own key for an AI service.

Speech recognition runs locally with Whisper and Parakeet models. Read-aloud uses Supertonic 3 through audio.cpp.

## Features

- Local transcription with several models (Whisper, Parakeet, Qwen3-ASR and others), chosen at first launch.
- Dictation translation: "... translate to Spanish" at the end, or always translate.
- Live captions of your PC's sound (videos and meetings), with optional translation.
- "Lia, what time is it?": call Lia by voice, without a shortcut (optional; the microphone stays on while the option is on).
- PDF and image reading with Windows' built-in text recognition.
- Dictionary for names and terms, text snippets, and voice commands.
- A safety check on cleanup: the corrected text cannot invent numbers or drop dictionary terms.
- Esc cancels a dictation; history is optional and can keep text only.
- One panel with `Ctrl+Space` to dictate, read the selection, or ask for help.
- A new-version notice, checked at most once a day, which you can turn off under Advanced.

## Install (Windows)

1. Download `Lalia-<version>-x64-setup.exe` from the [latest release](https://github.com/kaymitow/lalia/releases/latest).
2. Optionally check the SHA-256 against the `.sha256` file next to it.
3. Run the installer.

**SmartScreen:** the installer is not code-signed, so Windows may show "Windows protected your PC". Click **More info**, then **Run anyway**. Only do this for the file from the official release page.

## Browser extension (Chrome, Edge and Brave)

1. Download `lalia-extensao-<version>.zip` from the same release page and extract it.
2. Open `chrome://extensions` (Chrome), `edge://extensions` (Edge) or `brave://extensions` (Brave).
3. Turn on **Developer mode**.
4. Click **Load unpacked** and pick the extracted folder.
5. In the Lalia app, pair the extension with the code shown on the home screen.

## Models and licenses

| Component                    | Use                      | License                                      |
| ---------------------------- | ------------------------ | -------------------------------------------- |
| Whisper (OpenAI)             | Speech recognition       | MIT                                          |
| Parakeet (NVIDIA)            | Speech recognition       | CC-BY-4.0                                    |
| Silero VAD                   | Voice activity detection | MIT                                          |
| Supertonic 3 (via audio.cpp) | Reading voice            | OpenRAIL (use terms in the model repository) |
| Qwen3-ASR                    | Speech recognition       | Apache-2.0                                   |
| Qwen (via llama.cpp)         | Optional local AI        | Apache-2.0                                   |

Model weights are downloaded from public sources when you choose a model. Details in [NOTICE](NOTICE).

## Privacy

Your audio and text stay on your computer. There is no account and no telemetry. The internet is used only to download models and, once a day, to check the latest version on GitHub (you can turn this off under Advanced). Three exceptions, all your choice:

- when Lia searches, the question goes to Wikipedia and DuckDuckGo, or to Brave Search or Tavily if you add your own key;
- with a key for an AI service, the text of each request goes to that service;
- with caption translation on, the caption text goes to the chosen AI.

## Build

You need [Rust](https://rustup.rs/), [Bun](https://bun.sh/) and, on Windows, the Vulkan SDK and C++ tools. See [BUILD.md](BUILD.md).

```bash
bun install
bun run tauri dev
```

## Credits

- [Handy](https://github.com/cjpais/Handy) by CJ Pais and contributors (MIT): the dictation app this project forks. Lalia is not affiliated with or endorsed by the Handy project.
- [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) and ggml: speech recognition.
- [audio.cpp](https://github.com/0xShug0/audio.cpp): voice engine.
- [llama.cpp](https://github.com/ggml-org/llama.cpp): local AI engine.
- NVIDIA Parakeet (CC-BY-4.0), Supertonic (OpenRAIL) and Qwen (Apache-2.0): models. See [NOTICE](NOTICE).

## License

GPL-3.0-or-later for Lalia's code ([LICENSE](LICENSE)). Code inherited from Handy remains under the MIT license ([LICENSE-HANDY](LICENSE-HANDY)). For contributions, see [CONTRIBUTING.md](CONTRIBUTING.md).
