# Changelog

Todas as mudanças notáveis deste projeto. O formato segue [Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/).

## [0.11.0] - 2026-12-03

Primeira versão pública da Lalia, fork do Handy para português do Brasil. A numeração continua a
do Handy 0.10.2, para o instalador atualizar por cima sem pedir para rebaixar a versão.

### Ditado

- Atalho global (`Ctrl+Espaço` no Windows), com segurar para falar ou alternar.
- Transcrição local com modelos Whisper e Parakeet, sem conta e sem enviar áudio para fora.
- Dicionário de palavras e nomes, atalhos de texto (snippets) e comandos de voz (travessão, nova lista, desfazer e outros).
- Limpeza do texto com uma trava: a versão limpa não pode inventar números nem apagar termos do dicionário.
- Histórico opcional, com o texto e, se você quiser, o áudio.
- Esc cancela o ditado; o áudio cancelado pode ser recuperado no histórico.

### Leitor e livros

- Leitura em voz alta de páginas e PDFs pela extensão do navegador, com voz local (Supertonic 3).
- Livros em EPUB, TXT, Markdown e DOCX viram áudio para ouvir depois.
- Vozes por personagem e resumo antes de ler, opcionais e desligados por padrão.
- Ouvir o ditado antes de colar (diga "cola" ou "descarta") ou logo depois de colar.
- Modo Revisão no painel: a Lalia lê frase por frase e você corrige falando.
- Fila "Ouvir depois": textos e artigos da extensão tocados em sequência, com a posição lembrada e exportação num áudio só.
- Modo Conversa (desligado por padrão, precisa de IA): pergunta e resposta faladas, com pesquisa e fontes.

### App

- Painel único com Ctrl+Espaço para ditar, ler a seleção ou pedir ajuda.
- Início com ações rápidas e gráfico de palavras ditadas.
- Pastas visíveis em `Documentos\Lalia` para livros, notas e áudios.
- Aviso de versão nova, uma consulta por dia, desligável em Avançado.
- Instalador para Windows (NSIS) e desinstalador.

### Extensão

- Extensão para Chrome, Edge e Brave, com pareamento pelo app em `127.0.0.1`.
