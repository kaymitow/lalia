// Textos do painel em pt e en. Idioma pela língua do Chrome; cai em pt.
// Chaves novas entram nos dois idiomas (o teste confere).
export const TEXTOS = {
  pt: {
    'traducao.titulo': 'Tradução',
    'traducao.ligar': 'Oferecer leitura em português em páginas em inglês',
    'traducao.ajuda': 'Roda no seu Chrome, sem enviar texto para fora. Desligada até você ligar.',
    'traducao.ler': 'Ler em português',
    'traducao.ingles': 'Esta página parece estar em inglês.',
    'traducao.baixando': 'Baixando a tradução: {n}%',
    'traducao.pronta': 'Tradução pronta.',
    'traducao.indisponivel': 'Tradução indisponível neste Chrome',
    'traducao.baixeAntes': 'Clique em "Ler em português" para baixar a tradução.',
    'traducao.ative': 'Ative a tradução acima para ler em português.',
  },
  en: {
    'traducao.titulo': 'Translation',
    'traducao.ligar': 'Offer reading in Portuguese on English pages',
    'traducao.ajuda': 'Runs in your Chrome, without sending text out. Off until you turn it on.',
    'traducao.ler': 'Read in Portuguese',
    'traducao.ingles': 'This page seems to be in English.',
    'traducao.baixando': 'Downloading the translation: {n}%',
    'traducao.pronta': 'Translation ready.',
    'traducao.indisponivel': 'Translation unavailable in this Chrome',
    'traducao.baixeAntes': 'Click "Read in Portuguese" to download the translation.',
    'traducao.ative': 'Turn on the translation above to read in Portuguese.',
  },
};

export function idiomaDaUi() {
  const lingua = globalThis.chrome?.i18n?.getUILanguage?.() || 'pt';
  return lingua.startsWith('en') ? 'en' : 'pt';
}

export function t(chave, vars = {}, idioma = idiomaDaUi()) {
  const texto = TEXTOS[idioma]?.[chave] ?? TEXTOS.pt[chave] ?? chave;
  return texto.replace(/\{(\w+)\}/g, (_, nome) => String(vars[nome] ?? ''));
}
