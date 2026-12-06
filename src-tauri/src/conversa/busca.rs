//! Busca do modo Conversa. Sem chave: o artigo da Wikipedia (no idioma do usuário) e a página do
//! primeiro resultado do DuckDuckGo. Com chave do próprio usuário, Brave Search ou Tavily, e as
//! duas melhores páginas são lidas. O app se identifica sempre como Lalia. Só a pergunta sai
//! daqui, nunca o histórico. A chave fica no Cofre de Credenciais do
//! Windows, como a da IA, e nunca volta para a tela (só um "tem chave" sim/não).
use lalia_core::busca_web::{destino_sorte, texto_da_pagina, trecho_relevante, url_sorte};
use lalia_core::conversa::{cortar, host, ranquear, Busca, Fonte};
use lalia_core::Lingua;
use std::time::Duration;

const PRAZO: Duration = Duration::from_secs(8);
/// Cada fonte (e a cadeia inteira do DuckDuckGo) tem até 5 s: uma lenta não segura a outra.
const PRAZO_FONTE: Duration = Duration::from_secs(5);
const MAX_FONTES: usize = 5;
const MAX_TRECHO: usize = 300;
/// Quanto de cada artigo ou página vai para a IA.
const MAX_LEITURA: usize = 1500;
/// Páginas maiores que isso não são baixadas.
const MAX_PAGINA: usize = 1_500_000;

#[cfg(windows)]
fn entrada() -> Result<keyring::Entry, String> {
    keyring::Entry::new("lalia", "busca-chave").map_err(|e| e.to_string())
}

#[cfg(windows)]
pub fn chave() -> Option<String> {
    entrada()
        .ok()?
        .get_password()
        .ok()
        .filter(|k| !k.is_empty())
}

#[cfg(windows)]
pub fn guardar_chave(chave: &str) -> Result<(), String> {
    let e = entrada()?;
    if chave.trim().is_empty() {
        return match e.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(err.to_string()),
        };
    }
    e.set_password(chave.trim()).map_err(|e| e.to_string())
}

#[cfg(not(windows))]
pub fn chave() -> Option<String> {
    None
}

#[cfg(not(windows))]
pub fn guardar_chave(_chave: &str) -> Result<(), String> {
    Err("O cofre de credenciais só existe no Windows nesta versão".into())
}

fn cliente() -> Option<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(PRAZO)
        .user_agent("Lalia")
        .build()
        .ok()
}

/// Tira as etiquetas HTML que os buscadores põem nos trechos (`<strong>`, `<span>`...).
fn sem_tags(texto: &str) -> String {
    let mut saida = String::new();
    let mut dentro = false;
    for c in texto.chars() {
        match c {
            '<' => dentro = true,
            '>' => dentro = false,
            _ if !dentro => saida.push(c),
            _ => {}
        }
    }
    let limpo = saida.replace("&quot;", "\"").replace("&amp;", "&");
    cortar(limpo.trim(), MAX_TRECHO).to_string()
}

fn texto_do_json(v: &serde_json::Value, campo: &str) -> String {
    v.get(campo)
        .and_then(|x| x.as_str())
        .map(sem_tags)
        .unwrap_or_default()
}

/// O texto do artigo na resposta da API (`formatversion=2`: `query.pages` é uma lista).
fn extrato_da_wikipedia(json: &serde_json::Value) -> Option<String> {
    let t = json["query"]["pages"].as_array()?.first()?["extract"].as_str()?;
    (!t.trim().is_empty()).then(|| t.to_string())
}

/// Wikipedia no idioma do usuário: os 2 melhores títulos da busca e o texto deles. O primeiro vem
/// inteiro, o segundo só a introdução. O trecho é a parte do artigo que mais fala da pergunta; se
/// o texto não vier, fica o resumo curto da busca.
async fn wikipedia(cli: &reqwest::Client, consulta: &str, lingua: Lingua) -> Vec<Fonte> {
    let base = format!("https://{}.wikipedia.org", lingua.codigo());
    let api = format!("{base}/w/api.php");
    let Ok(resp) = cli
        .get(&api)
        .query(&[
            ("action", "query"),
            ("list", "search"),
            ("srsearch", consulta),
            ("srlimit", "2"),
            ("format", "json"),
        ])
        .send()
        .await
    else {
        return Vec::new();
    };
    let Ok(json) = resp.json::<serde_json::Value>().await else {
        return Vec::new();
    };
    let Some(hits) = json["query"]["search"].as_array() else {
        return Vec::new();
    };
    let artigo = |i: usize, titulo: String, resumo: String| {
        let (cli, api, base) = (cli.clone(), api.clone(), base.clone());
        async move {
            let mut url = reqwest::Url::parse(&format!("{base}/wiki/")).ok()?;
            url.path_segments_mut()
                .ok()?
                .pop_if_empty()
                .push(&titulo.replace(' ', "_"));
            let mut pedido = vec![
                ("action", "query"),
                ("prop", "extracts"),
                ("explaintext", "1"),
                ("redirects", "1"),
                ("formatversion", "2"),
                ("format", "json"),
                ("titles", titulo.as_str()),
            ];
            if i > 0 {
                pedido.push(("exintro", "1"));
            }
            let texto = match cli.get(&api).query(&pedido).send().await {
                Ok(r) => r
                    .json::<serde_json::Value>()
                    .await
                    .ok()
                    .and_then(|j| extrato_da_wikipedia(&j)),
                Err(_) => None,
            };
            let trecho = match texto {
                Some(t) => trecho_relevante(&t, consulta, MAX_LEITURA),
                None => resumo,
            };
            Some(Fonte {
                titulo,
                url: url.to_string(),
                trecho,
            })
        }
    };
    let itens: Vec<(usize, String, String)> = hits
        .iter()
        .take(2)
        .enumerate()
        .filter_map(|(i, h)| {
            Some((
                i,
                h["title"].as_str()?.to_string(),
                texto_do_json(h, "snippet"),
            ))
        })
        .collect();
    let feitos =
        futures_util::future::join_all(itens.into_iter().map(|(i, t, r)| artigo(i, t, r))).await;
    feitos.into_iter().flatten().collect()
}

/// Baixa uma página html (até 1,5 MB, só `text/html`) e devolve o trecho que fala da consulta.
/// `None` se não for html, for grande demais, falhar ou não tiver texto.
async fn ler_pagina(cli: &reqwest::Client, url: &str, consulta: &str) -> Option<String> {
    let mut resp = cli.get(url).send().await.ok()?.error_for_status().ok()?;
    let html = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)?
        .to_str()
        .ok()?
        .to_ascii_lowercase()
        .starts_with("text/html");
    if !html || resp.content_length().is_some_and(|n| n > MAX_PAGINA as u64) {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(parte) = resp.chunk().await.ok()? {
        bytes.extend_from_slice(&parte);
        if bytes.len() > MAX_PAGINA {
            return None;
        }
    }
    let texto = texto_da_pagina(&String::from_utf8_lossy(&bytes));
    let trecho = trecho_relevante(&texto, consulta, MAX_LEITURA);
    (!trecho.trim().is_empty()).then_some(trecho)
}

/// O primeiro resultado do DuckDuckGo ("estou com sorte"), lido. Sem destino (bloqueio, vazio, fora
/// do ar) ou se for a Wikipedia (já coberta), `None`, sem tentar de novo.
async fn primeira_da_web(cli: &reqwest::Client, consulta: &str, lingua: Lingua) -> Option<Fonte> {
    let pagina = cli
        .get(url_sorte(consulta, lingua))
        .send()
        .await
        .ok()?
        .text()
        .await
        .ok()?;
    let destino = destino_sorte(&pagina)?;
    let dominio = host(&destino);
    if dominio.contains("wikipedia.org") {
        return None;
    }
    let trecho = ler_pagina(cli, &destino, consulta).await?;
    Some(Fonte {
        titulo: dominio,
        url: destino,
        trecho,
    })
}

/// Com alguma fonte que trouxe texto a pesquisa foi de verdade (`Completa`); sem nenhuma (ou só com
/// títulos vazios), é `Limitada` e a Lia diz que não conseguiu pesquisar.
pub fn estado_da_busca(fontes: &[Fonte]) -> Busca {
    if fontes.iter().any(|f| !f.trecho.trim().is_empty()) {
        Busca::Completa
    } else {
        Busca::Limitada
    }
}

/// Brave Search: `None` quando o pedido falha (sem chave válida, fora do ar, limite do plano).
async fn brave(cli: &reqwest::Client, chave: &str, consulta: &str) -> Option<Vec<Fonte>> {
    let json: serde_json::Value = cli
        .get("https://api.search.brave.com/res/v1/web/search")
        .header("X-Subscription-Token", chave)
        .header("Accept", "application/json")
        .query(&[("q", consulta), ("count", "5")])
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    let hits = json["web"]["results"].as_array()?;
    Some(
        hits.iter()
            .filter_map(|h| {
                Some(Fonte {
                    titulo: texto_do_json(h, "title"),
                    url: h["url"].as_str()?.to_string(),
                    trecho: texto_do_json(h, "description"),
                })
            })
            .collect(),
    )
}

/// Tavily: `None` quando o pedido falha.
async fn tavily(cli: &reqwest::Client, chave: &str, consulta: &str) -> Option<Vec<Fonte>> {
    let corpo = serde_json::json!({ "query": consulta, "max_results": 5 });
    let json: serde_json::Value = cli
        .post("https://api.tavily.com/search")
        .bearer_auth(chave)
        .json(&corpo)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    let hits = json["results"].as_array()?;
    Some(
        hits.iter()
            .filter_map(|h| {
                Some(Fonte {
                    titulo: texto_do_json(h, "title"),
                    url: h["url"].as_str()?.to_string(),
                    trecho: texto_do_json(h, "content"),
                })
            })
            .collect(),
    )
}

/// Uma fonte de até 5 s: passou do prazo, é como se não tivesse respondido.
async fn com_prazo<T>(f: impl std::future::Future<Output = Option<T>>) -> Option<T> {
    tokio::time::timeout(PRAZO_FONTE, f).await.ok().flatten()
}

/// Fontes para a pergunta, ranqueadas (confiáveis primeiro). A consulta é só a pergunta de agora.
/// Sem chave: Wikipedia e o primeiro resultado da web ao mesmo tempo. Com chave: o buscador dela
/// (as 2 melhores páginas são lidas) e a Wikipedia.
pub async fn buscar(buscador: &str, consulta: &str, lingua: Lingua) -> Vec<Fonte> {
    let consulta = cortar(consulta.trim(), 200);
    if consulta.is_empty() {
        return Vec::new();
    }
    let Some(cli) = cliente() else {
        return Vec::new();
    };
    let chave_do_buscador = match buscador {
        "brave" | "tavily" => chave(),
        _ => None,
    };
    let da_chave = async {
        let k = chave_do_buscador.as_deref()?;
        match buscador {
            "brave" => brave(&cli, k, consulta).await,
            _ => tavily(&cli, k, consulta).await,
        }
    };
    let (wiki, achadas, web) = tokio::join!(
        async {
            tokio::time::timeout(PRAZO_FONTE, wikipedia(&cli, consulta, lingua))
                .await
                .unwrap_or_default()
        },
        com_prazo(da_chave),
        // Sem chave, o primeiro resultado da web; com chave, é o buscador dela que vale.
        com_prazo(async {
            if chave_do_buscador.is_some() {
                return None;
            }
            primeira_da_web(&cli, consulta, lingua).await
        })
    );
    let mut fontes = wiki;
    fontes.extend(web);
    if let Some(mut v) = achadas {
        // As 2 melhores páginas dos resultados trocam o resumo curto pelo texto.
        v = ranquear(v);
        let lidas = futures_util::future::join_all(v.iter().take(2).map(|f| {
            let (cli, url) = (cli.clone(), f.url.clone());
            async move {
                tokio::time::timeout(PRAZO_FONTE, ler_pagina(&cli, &url, consulta))
                    .await
                    .ok()
                    .flatten()
            }
        }))
        .await;
        for (f, lida) in v.iter_mut().zip(lidas) {
            if let Some(t) = lida {
                f.trecho = t;
            }
        }
        fontes.extend(v);
    }
    let mut ranqueadas = ranquear(fontes);
    ranqueadas.truncate(MAX_FONTES);
    ranqueadas
}

#[cfg(test)]
mod testes {
    use super::*;

    fn fonte(trecho: &str) -> Fonte {
        Fonte {
            titulo: "t".into(),
            url: "https://exemplo.com".into(),
            trecho: trecho.into(),
        }
    }

    #[test]
    fn sem_nenhuma_fonte_a_busca_e_limitada() {
        assert_eq!(estado_da_busca(&[]), Busca::Limitada);
        assert_eq!(estado_da_busca(&[fonte("  ")]), Busca::Limitada);
    }

    #[test]
    fn com_texto_da_wikipedia_ou_da_pagina_a_busca_e_completa() {
        assert_eq!(
            estado_da_busca(&[fonte("O Pix é um meio de pagamento instantâneo.")]),
            Busca::Completa
        );
        assert_eq!(
            estado_da_busca(&[fonte(""), fonte("texto da página")]),
            Busca::Completa
        );
    }

    #[test]
    fn extrato_da_wikipedia_le_a_lista_de_paginas() {
        let j = serde_json::json!({"query":{"pages":[{"title":"Pix","extract":"O Pix é..."}]}});
        assert_eq!(extrato_da_wikipedia(&j).as_deref(), Some("O Pix é..."));
        let vazio = serde_json::json!({"query":{"pages":[{"title":"X","missing":true}]}});
        assert_eq!(extrato_da_wikipedia(&vazio), None);
        assert_eq!(extrato_da_wikipedia(&serde_json::json!({})), None);
    }

    // Rede real: rode à mão com `cargo test -- --ignored busca_real`.
    #[tokio::test]
    #[ignore]
    async fn busca_real_sem_chave() {
        let f = buscar("", "o que é o Pix do Banco Central", Lingua::Pt).await;
        for x in &f {
            println!(
                "{} | {} | {} chars",
                x.titulo,
                x.url,
                x.trecho.chars().count()
            );
        }
        assert_eq!(estado_da_busca(&f), Busca::Completa);
    }

    #[tokio::test]
    #[ignore]
    async fn busca_real_em_ingles() {
        let f = buscar("", "what is photosynthesis", Lingua::En).await;
        for x in &f {
            println!(
                "{} | {} | {} chars",
                x.titulo,
                x.url,
                x.trecho.chars().count()
            );
        }
        assert!(f.iter().any(|x| x.url.contains("en.wikipedia.org")));
        assert_eq!(estado_da_busca(&f), Busca::Completa);
    }
}
