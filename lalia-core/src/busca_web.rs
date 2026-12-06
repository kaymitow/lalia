//! Busca na internet sem chave (o primeiro resultado do DuckDuckGo) e leitura do texto das páginas.
//! Puro: quem chama faz a rede. HTML quebrado ou hostil nunca dá pânico.

use crate::agente::codificar_busca;
use crate::conversa::cortar;
use crate::Lingua;
use regex::Regex;

/// Quanto do HTML da página é lido. O resto costuma ser rodapé e propaganda.
const LIMITE_PAGINA: usize = 400 * 1024;
/// Blocos que somem com todo o conteúdo.
const BLOCOS_IGNORADOS: &[&str] = &[
    "script", "style", "noscript", "svg", "nav", "header", "footer", "aside", "form",
];
/// Etiquetas que viram quebra de linha.
const QUEBRAS: &[&str] = &[
    "p", "br", "div", "li", "h1", "h2", "h3", "h4", "h5", "h6", "tr", "section",
];

/// Endereço que pede ao DuckDuckGo o primeiro resultado ("estou com sorte": a barra invertida).
/// É uma consulta por pedido, com o app identificado como Lalia; a lista de resultados em HTML
/// recusa programas (HTTP 403) e não é usada.
pub fn url_sorte(consulta: &str, lingua: Lingua) -> String {
    let regiao = match lingua {
        Lingua::Pt => "br-pt",
        Lingua::En => "us-en",
    };
    format!(
        "https://duckduckgo.com/?q=%5C{}&kl={regiao}",
        codificar_busca(consulta)
    )
}

/// O destino (`uddg=`) da página de resposta de [`url_sorte`], decodificado. `None` sem destino
/// (página de bloqueio ou sem resultado), em anúncio e em endereço que não é http ou https.
pub fn destino_sorte(html: &str) -> Option<String> {
    let i = html.find("uddg=")? + 5;
    let fim = html[i..]
        .find(['&', '"', '\'', '<', ' ', '\n'])
        .map_or(html.len(), |f| i + f);
    let url = percent_decodificar(&html[i..fim]);
    let minusculas = url.to_ascii_lowercase();
    let web = minusculas.starts_with("http://") || minusculas.starts_with("https://");
    (web && !minusculas.contains("duckduckgo.com/y.js")).then_some(url)
}

/// Texto legível de uma página qualquer: lê o começo, tira menus e scripts, pula linhas curtas.
pub fn texto_da_pagina(html: &str) -> String {
    let mut fim = html.len().min(LIMITE_PAGINA);
    while !html.is_char_boundary(fim) {
        fim -= 1;
    }
    let mut limpo = html[..fim].to_string();
    for bloco in BLOCOS_IGNORADOS {
        if let Ok(re) = Regex::new(&format!(r"(?is)<{bloco}\b.*?(?:</{bloco}\s*>|\z)")) {
            limpo = re.replace_all(&limpo, " ").into_owned();
        }
    }

    let mut linhas: Vec<String> = Vec::new();
    let mut atual = String::new();
    let mut resto = limpo.as_str();
    loop {
        let Some(i) = resto.find('<') else {
            atual.push_str(&decodificar(resto));
            break;
        };
        atual.push_str(&decodificar(&resto[..i]));
        let depois = &resto[i..];
        let Some(j) = depois.find('>') else {
            // Um "<" sem ">" é texto, não etiqueta.
            atual.push_str(&decodificar(depois));
            break;
        };
        let nome: String = depois[1..j]
            .trim_start_matches('/')
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        if QUEBRAS.contains(&nome.as_str()) {
            linhas.push(std::mem::take(&mut atual));
        }
        resto = &depois[j + 1..];
    }
    linhas.push(atual);

    linhas
        .iter()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .filter(|palavras| palavras.len() >= 3)
        .map(|palavras| palavras.join(" "))
        .collect::<Vec<_>>()
        .join("\n")
}

/// O pedaço do texto que mais fala da consulta, com até `max` caracteres. Sem palavra da
/// consulta encontrada, começa pelo começo do texto.
pub fn trecho_relevante(texto: &str, consulta: &str, max: usize) -> String {
    let mut palavras: Vec<String> = normalizar(consulta)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| p.chars().count() >= 4)
        .map(String::from)
        .collect();
    palavras.sort();
    palavras.dedup();

    let linhas: Vec<&str> = texto
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    // (pontos, índice): a primeira linha vence o empate.
    let mut melhor: Option<(usize, usize)> = None;
    for (i, linha) in linhas.iter().enumerate() {
        let norm = normalizar(linha);
        let pontos = palavras
            .iter()
            .filter(|p| norm.contains(p.as_str()))
            .count();
        if pontos > 0 && melhor.is_none_or(|(p, _)| pontos > p) {
            melhor = Some((pontos, i));
        }
    }

    let inicio = melhor.map_or(0, |(_, i)| i);
    let mut trecho = String::new();
    for linha in &linhas[inicio..] {
        if trecho.chars().count() >= max {
            break;
        }
        if !trecho.is_empty() {
            trecho.push('\n');
        }
        trecho.push_str(linha);
    }
    cortar(&trecho, max).to_string()
}

/// Minúsculas e sem acento, para casar palavras.
fn normalizar(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            outro => outro,
        })
        .collect()
}

/// Decodifica as entidades de uma vez só: `&amp;lt;` vira `&lt;`, não `<`.
fn decodificar(texto: &str) -> String {
    let mut saida = String::with_capacity(texto.len());
    let mut resto = texto;
    while let Some(i) = resto.find('&') {
        saida.push_str(&resto[..i]);
        let depois = &resto[i..];
        let decodificado = depois
            .find(';')
            .filter(|&j| j <= 10)
            .and_then(|j| entidade(&depois[1..j]).map(|c| (c, j)));
        match decodificado {
            Some((c, j)) => {
                saida.push(c);
                resto = &depois[j + 1..];
            }
            None => {
                saida.push('&');
                resto = &depois[1..];
            }
        }
    }
    saida.push_str(resto);
    saida
}

fn entidade(nome: &str) -> Option<char> {
    match nome {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        _ => {
            let codigo = match nome.strip_prefix("#x").or_else(|| nome.strip_prefix("#X")) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => nome.strip_prefix('#')?.parse::<u32>().ok()?,
            };
            char::from_u32(codigo)
        }
    }
}

/// Decodifica `%XX` em bytes UTF-8. Um `%` sem dois dígitos hexadecimais fica como está.
fn percent_decodificar(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut saida = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let valor = if bytes[i] == b'%' && i + 2 < bytes.len() {
            std::str::from_utf8(&bytes[i + 1..i + 3])
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        } else {
            None
        };
        match valor {
            Some(v) => {
                saida.push(v);
                i += 3;
            }
            None => {
                saida.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&saida).into_owned()
}

#[cfg(test)]
mod testes {
    use super::*;

    /// O começo da página que o DuckDuckGo devolve à busca com a barra invertida (formato real).
    const SORTE: &str = r#"<html><head><meta http-equiv="refresh" content="0;url=/l/?uddg=https%3A%2F%2Fpt.wikipedia.org%2Fwiki%2FHist%C3%B3ria_do_Brasil&amp;rut=ab12"></head></html>"#;

    #[test]
    fn url_da_sorte_codifica_e_escolhe_a_regiao() {
        assert_eq!(
            url_sorte("história do Brasil", Lingua::Pt),
            "https://duckduckgo.com/?q=%5Chist%C3%B3ria%20do%20Brasil&kl=br-pt"
        );
        assert_eq!(
            url_sorte("  rust  lang ", Lingua::En),
            "https://duckduckgo.com/?q=%5Crust%20lang&kl=us-en"
        );
    }

    #[test]
    fn destino_da_sorte_vem_decodificado() {
        assert_eq!(
            destino_sorte(SORTE).as_deref(),
            Some("https://pt.wikipedia.org/wiki/História_do_Brasil")
        );
    }

    #[test]
    fn sem_destino_valido_nao_ha_resultado() {
        // página de bloqueio ou sem resultado, anúncio, endereço que não é web, HTML cortado
        assert_eq!(destino_sorte(r#"<div class="anomaly-modal__mask">"#), None);
        assert_eq!(destino_sorte(""), None);
        assert_eq!(
            destino_sorte("uddg=https%3A%2F%2Fduckduckgo.com%2Fy.js%3Fad_domain%3Dx&rut=1"),
            None
        );
        assert_eq!(destino_sorte("uddg=javascript%3Avoid(0)&rut=1"), None);
        assert_eq!(
            destino_sorte("uddg=https%3A%2F%2Fa.com%2F").as_deref(),
            Some("https://a.com/")
        );
    }

    #[test]
    fn texto_da_pagina_tira_blocos_e_quebra_nos_blocos() {
        let html = r##"<html><head><title>Página</title><style>p{color:red}</style></head>
<body><header><h1>Menu principal do site</h1></header><nav><ul><li>Início sobre nós</li></ul></nav>
<SCRIPT>var x = "Não deve aparecer nunca";</SCRIPT>
<h2>Revolta dos Alfaiates na Bahia</h2>
<p>A Revolta dos Alfaiates aconteceu em Salvador&nbsp;em 1798, com ideias da Revolução Francesa.</p>
<form><button>Enviar formulário agora</button></form>
<div>Mais &amp; mais &#227;o &lt;raro&gt; &quot;ok&quot; &#xE7;a &#39;x&#39;</div>
<aside>Propaganda lateral longa aqui</aside>
<footer>Rodapé do site com links</footer>
</body></html>"##;
        let t = texto_da_pagina(html);
        for proibido in [
            "Não deve aparecer",
            "color:red",
            "Menu principal",
            "Início sobre",
            "Enviar formulário",
            "Propaganda",
            "Rodapé",
        ] {
            assert!(!t.contains(proibido), "sobrou: {proibido}");
        }
        assert!(t.lines().any(|l| l == "Revolta dos Alfaiates na Bahia"));
        assert!(t.lines().any(|l| l
            == "A Revolta dos Alfaiates aconteceu em Salvador em 1798, com ideias da Revolução Francesa."));
        assert!(t
            .lines()
            .any(|l| l == r#"Mais & mais ão <raro> "ok" ça 'x'"#));
    }

    #[test]
    fn texto_da_pagina_sem_etiqueta_so_junta_espacos() {
        assert_eq!(
            texto_da_pagina("Esta frase não tem etiqueta\n   nenhuma   alguma"),
            "Esta frase não tem etiqueta nenhuma alguma"
        );
        assert_eq!(
            texto_da_pagina("<p>Oi</p><p>Tudo bem por aqui</p>"),
            "Tudo bem por aqui"
        );
        assert_eq!(
            texto_da_pagina("<SCRIPT>apagar isto tudo</SCRIPT>Texto que fica aqui"),
            "Texto que fica aqui"
        );
        assert_eq!(texto_da_pagina(""), "");
    }

    #[test]
    fn texto_da_pagina_le_no_maximo_400_kb_sem_cortar_letra() {
        // "é " ocupa 3 bytes: o limite cai no meio do "é" e tem de recuar.
        let html = "é ".repeat(300_000);
        let t = texto_da_pagina(&html);
        assert!(t.starts_with("é é"));
        assert!(t.len() <= LIMITE_PAGINA);
    }

    #[test]
    fn trecho_escolhe_o_paragrafo_que_fala_da_pergunta() {
        let texto = "A história do Brasil começa com a chegada portuguesa em 1500.\n\
Receita de bolo com cenoura e chocolate para a festa.\n\
O Brasil foi colônia de Portugal por mais de trezentos anos.\n\
Esta é uma linha sem nada relevante aqui.";

        let t = trecho_relevante(texto, "colônia do Brasil portugal", 1000);
        assert_eq!(
            t,
            "O Brasil foi colônia de Portugal por mais de trezentos anos.\n\
Esta é uma linha sem nada relevante aqui."
        );
        assert!(trecho_relevante(texto, "COLÔNIA", 1000).starts_with("O Brasil foi colônia"));
        assert!(
            trecho_relevante(texto, "colônia do Brasil portugal", 30)
                .chars()
                .count()
                <= 30
        );
    }

    #[test]
    fn trecho_sem_palavra_encontrada_comeca_pelo_texto() {
        let texto = "A história do Brasil começa com a chegada portuguesa.";
        assert!(trecho_relevante(texto, "xadrez torneio", 20).starts_with("A história do"));
        assert!(trecho_relevante(texto, "Sol Lua", 20).starts_with("A história do"));
        assert_eq!(trecho_relevante(texto, "história", 0), "");
    }

    #[test]
    fn trecho_corta_em_fronteira_de_caractere() {
        assert_eq!(trecho_relevante("ação é ótima", "ação", 3), "açã");
    }
}
