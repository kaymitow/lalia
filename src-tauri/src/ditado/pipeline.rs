//! O que acontece com o texto depois da transcrição. Sem rede e sem Tauri: a IA entra como função,
//! então os testes rodam offline.
use super::config::{DitadoConfig, Limpeza};
use lalia_core::comandos::{Destino, Tarefa};
use lalia_core::{comandos, dicionario, snippets, trava, Lingua};
use std::future::Future;

const SISTEMA_LIMPEZA: &str = "Você limpa texto ditado por voz. Responda no mesmo idioma do texto \
(português, inglês...) e nunca traduza. Corrija pontuação, maiúsculas e acentos; tire gagueira, repetição e hesitação; una frases quebradas. \
Não mude o sentido, não acrescente nada, não traduza e não responda ao texto: se for pergunta ou pedido, \
só limpe. Mantenha números, nomes e termos técnicos exatamente como estão. \
Devolva somente o texto limpo, sem aspas e sem explicação.";

const SISTEMA_COMANDO: &str = "Você executa a tarefa que o usuário pede sobre o texto dele. \
Faça a tarefa, sem comentários, avisos ou recusas. Mantenha o idioma do texto, a menos que a \
instrução peça outro. Não invente fatos nem números. \
Devolva somente o resultado, sem aspas e sem introdução.";

#[derive(Debug, Clone, PartialEq)]
pub enum Aviso {
    /// A IA não respondeu (servidor fora, sem modelo, prazo).
    IaFalhou(String),
    /// A trava recusou a resposta.
    IaRecusada(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Saida {
    pub texto: String,
    /// Pressionar Enter depois de colar.
    pub enviar: bool,
    pub aviso: Option<Aviso>,
}

/// Regras sem IA: comandos de voz, depois dicionário. Snippets ficam de fora porque precisam da
/// frase inteira e a IA não pode mexer no que eles expandem.
fn regras(bruto: &str, cfg: &DitadoConfig, lingua: Lingua) -> (String, bool) {
    let (texto, enviar) = if cfg.comandos_voz {
        let r = comandos::aplicar(bruto, lingua);
        (r.texto, r.enviar)
    } else {
        (bruto.to_string(), false)
    };
    (dicionario::aplicar_escrita(&texto, &cfg.entradas()), enviar)
}

fn motivo(m: &trava::Motivo) -> String {
    format!("{m:?}")
}

/// O que vale sem IA: (texto antes dos snippets, texto com snippets, enviar). A prévia e o ditado
/// final usam só esta função, para a prévia mostrar o que será colado.
pub fn sem_ia(bruto: &str, cfg: &DitadoConfig, lingua: Lingua) -> (String, String, bool) {
    let (leve, enviar) = regras(bruto, cfg, lingua);
    let com_snippet = snippets::expandir(&leve, &cfg.snippets_core());
    (leve, com_snippet, enviar)
}

/// Prévia ao vivo: o texto como ficaria colado, sem IA.
pub fn previa(bruto: &str, cfg: &DitadoConfig, lingua: Lingua) -> String {
    sem_ia(bruto, cfg, lingua).1
}

/// Ditado normal. `ia(sistema, usuario)` só é chamada na limpeza Média.
pub async fn ditado<F, Fut>(bruto: &str, cfg: &DitadoConfig, lingua: Lingua, ia: F) -> Saida
where
    F: FnOnce(String, String) -> Fut,
    Fut: Future<Output = Result<String, String>>,
{
    let (leve, com_snippet, enviar) = sem_ia(bruto, cfg, lingua);
    // Gatilho de snippet: o texto do usuário entra como está, sem IA.
    if com_snippet != leve || cfg.limpeza != Limpeza::Media || leve.trim().is_empty() {
        return Saida {
            texto: com_snippet,
            enviar,
            aviso: None,
        };
    }
    match ia(SISTEMA_LIMPEZA.to_string(), leve.clone()).await {
        Err(e) => Saida {
            texto: leve,
            enviar,
            aviso: Some(Aviso::IaFalhou(e)),
        },
        Ok(resp) => match trava::conferir(&leve, &resp, &cfg.termos()) {
            Ok(()) => Saida {
                texto: resp,
                enviar,
                aviso: None,
            },
            Err(m) => Saida {
                texto: leve,
                enviar,
                aviso: Some(Aviso::IaRecusada(motivo(&m))),
            },
        },
    }
}

/// Modo Prompt: `receita` é o prompt de sistema. Sem IA ou com recusa, volta o que foi dito.
pub async fn prompt<F, Fut>(
    dito: &str,
    receita: &str,
    cfg: &DitadoConfig,
    lingua: Lingua,
    ia: F,
) -> Saida
where
    F: FnOnce(String, String) -> Fut,
    Fut: Future<Output = Result<String, String>>,
{
    let (dito, _) = regras(dito, cfg, lingua);
    if dito.trim().is_empty() {
        return Saida {
            texto: dito,
            enviar: false,
            aviso: None,
        };
    }
    let (texto, aviso) = match ia(receita.to_string(), dito.clone()).await {
        Err(e) => (dito, Some(Aviso::IaFalhou(e))),
        Ok(resp) => match trava::conferir_prompt(&dito, &resp, &cfg.termos()) {
            Ok(()) => (resp, None),
            Err(m) => (dito, Some(Aviso::IaRecusada(motivo(&m)))),
        },
    };
    Saida {
        texto,
        enviar: false,
        aviso,
    }
}

/// Comando por voz: reescreve a seleção, conferida com as `regras` da tarefa (um resumo pode
/// perder números; uma reescrita, não). Se a IA falhar ou a trava recusar, `Err`: a seleção fica.
pub async fn reescrever<F, Fut>(
    selecao: &str,
    instrucao: &str,
    regras: trava::Regras,
    cfg: &DitadoConfig,
    ia: F,
) -> Result<String, Aviso>
where
    F: FnOnce(String, String) -> Fut,
    Fut: Future<Output = Result<String, String>>,
{
    let usuario = format!("Instrução: {instrucao}\n\nTexto:\n{selecao}");
    let resp = ia(SISTEMA_COMANDO.to_string(), usuario)
        .await
        .map_err(Aviso::IaFalhou)?;
    // A instrução pode trazer números ("em 3 linhas"): conta como parte do original.
    let original = format!("{selecao}\n{instrucao}");
    trava::conferir_com(&original, &resp, &cfg.termos(), regras)
        .map_err(|m| Aviso::IaRecusada(motivo(&m)))?;
    Ok(resp)
}

/// O que fazer com a tradução de um ditado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanoTraducao {
    Nenhuma,
    Traduzir(Destino),
    /// Pediram a tradução, mas não há IA: o texto sai como está, com aviso.
    SemIa(Destino),
}

/// Decide a tradução do ditado. O pedido falado no fim manda no idioma daquela vez; sem ele vale
/// a opção "Traduzir todo ditado para" (`opcao` vazia ou desconhecida: desligada).
pub fn plano_traducao(pedido: Option<Destino>, opcao: &str, ia_configurada: bool) -> PlanoTraducao {
    match pedido.or_else(|| Destino::de_codigo(opcao)) {
        None => PlanoTraducao::Nenhuma,
        Some(d) if ia_configurada => PlanoTraducao::Traduzir(d),
        Some(d) => PlanoTraducao::SemIa(d),
    }
}

/// Tira as aspas que o modelo põe em volta da tradução toda (a tradução não deve ter aspas se o
/// original não tinha).
pub(crate) fn sem_aspas_de_fora(original: &str, resp: &str) -> String {
    let r = resp.trim();
    let aspas = [('"', '"'), ('“', '”'), ('«', '»')];
    let o = original.trim();
    for (a, f) in aspas {
        if r.starts_with(a) && r.ends_with(f) && r.len() > a.len_utf8() + f.len_utf8() {
            let dentro = &r[a.len_utf8()..r.len() - f.len_utf8()];
            if !o.starts_with(a) && !dentro.contains(a) {
                return dentro.trim().to_string();
            }
        }
    }
    r.to_string()
}

/// Ditado normal e, se houver pedido ou opção, a tradução. A limpeza roda antes (na língua falada);
/// a tradução vai por último. Sem IA, falha ou recusa da trava: o texto sai sem traduzir, com
/// aviso. Texto de snippet não é traduzido. `ia` é chamada uma ou duas vezes.
pub async fn ditado_traduzido<F, Fut>(
    bruto: &str,
    cfg: &DitadoConfig,
    lingua: Lingua,
    pedido: Option<Destino>,
    ia_configurada: bool,
    ia: F,
) -> Saida
where
    F: Fn(String, String) -> Fut,
    Fut: Future<Output = Result<String, String>>,
{
    let plano = plano_traducao(pedido, &cfg.traduzir_para, ia_configurada);
    let mut s = ditado(bruto, cfg, lingua, &ia).await;
    let (leve, com_snippet, _) = sem_ia(bruto, cfg, lingua);
    if plano == PlanoTraducao::Nenhuma || s.texto.trim().is_empty() || com_snippet != leve {
        return s;
    }
    match plano {
        PlanoTraducao::Nenhuma => {}
        PlanoTraducao::SemIa(_) => {
            s.aviso
                .get_or_insert(Aviso::IaFalhou("sem IA para traduzir".into()));
        }
        PlanoTraducao::Traduzir(d) => {
            let instrucao = Tarefa::Traduzir(d).instrucao(lingua);
            match reescrever(&s.texto, instrucao, Tarefa::Traduzir(d).regras(), cfg, &ia).await {
                Ok(t) => s.texto = sem_aspas_de_fora(&s.texto, &t),
                Err(a) => s.aviso = Some(a),
            }
        }
    }
    s
}

#[cfg(test)]
mod testes {
    use super::super::config::{EntradaDic, SnippetCfg};
    use super::*;

    fn rodar<T>(f: impl Future<Output = T>) -> T {
        tauri::async_runtime::block_on(f)
    }

    fn sem_ia(_: String, _: String) -> std::future::Ready<Result<String, String>> {
        panic!("a IA não devia ser chamada")
    }

    fn cfg_media() -> DitadoConfig {
        DitadoConfig {
            limpeza: Limpeza::Media,
            ia_modelo: "x".into(),
            ..Default::default()
        }
    }

    #[test]
    fn leve_aplica_dicionario_e_envia() {
        let mut c = DitadoConfig::default();
        c.dicionario.push(EntradaDic {
            escrever: "Kubernetes".into(),
            ouvir: vec!["cubernetes".into()],
            falar: None,
        });
        let s = rodar(ditado("Sobe no cubernetes. Envia.", &c, Lingua::Pt, sem_ia));
        assert!(s.texto.contains("Kubernetes"), "{:?}", s.texto);
        assert!(s.enviar);
        assert_eq!(s.aviso, None);
    }

    #[test]
    fn previa_e_o_texto_final_sem_ia() {
        let mut c = DitadoConfig::default();
        c.dicionario.push(EntradaDic {
            escrever: "Kubernetes".into(),
            ouvir: vec!["cubernetes".into()],
            falar: None,
        });
        assert_eq!(
            previa("Sobe no cubernetes.", &c, Lingua::Pt),
            "Sobe no Kubernetes."
        );
        // A prévia e o ditado final usam a mesma função: a prévia nunca mostra o cru de um comando.
        let s = rodar(ditado("Sobe no cubernetes.", &c, Lingua::Pt, sem_ia));
        assert_eq!(previa("Sobe no cubernetes.", &c, Lingua::Pt), s.texto);
    }

    #[test]
    fn texto_comum_nao_muda() {
        let c = DitadoConfig::default();
        let s = rodar(ditado(
            "Vou enviar o relatório amanhã.",
            &c,
            Lingua::Pt,
            sem_ia,
        ));
        assert_eq!(s.texto, "Vou enviar o relatório amanhã.");
        assert!(!s.enviar);
    }

    #[test]
    fn comandos_desligados_deixam_o_texto() {
        let c = DitadoConfig {
            comandos_voz: false,
            ..Default::default()
        };
        let s = rodar(ditado("ola nova linha", &c, Lingua::Pt, sem_ia));
        assert_eq!(s.texto, "ola nova linha");
    }

    #[test]
    fn snippet_expande_sem_chamar_ia() {
        let mut c = cfg_media();
        c.snippets.push(SnippetCfg {
            gatilho: "meu email".into(),
            texto: "eu@exemplo.com".into(),
        });
        let s = rodar(ditado("meu email", &c, Lingua::Pt, sem_ia));
        assert_eq!(s.texto, "eu@exemplo.com");
    }

    #[test]
    fn media_aceita_resposta_boa() {
        let c = cfg_media();
        let s = rodar(ditado(
            "então tipo a reunião é às 15 horas né",
            &c,
            Lingua::Pt,
            |_, _| std::future::ready(Ok("A reunião é às 15 horas.".to_string())),
        ));
        assert_eq!(s.texto, "A reunião é às 15 horas.");
        assert_eq!(s.aviso, None);
    }

    #[test]
    fn media_recusada_cola_a_versao_leve() {
        let c = cfg_media();
        let s = rodar(ditado(
            "a reunião é às 15 horas",
            &c,
            Lingua::Pt,
            |_, _| std::future::ready(Ok("A reunião é às 16 horas.".to_string())),
        ));
        assert_eq!(s.texto, "a reunião é às 15 horas");
        assert!(matches!(s.aviso, Some(Aviso::IaRecusada(_))));
    }

    #[test]
    fn ia_fora_do_ar_cola_a_versao_leve() {
        let c = cfg_media();
        let s = rodar(ditado("oi pessoal", &c, Lingua::Pt, |_, _| {
            std::future::ready(Err("sem rede".to_string()))
        }));
        assert_eq!(s.texto, "oi pessoal");
        assert!(matches!(s.aviso, Some(Aviso::IaFalhou(_))));
    }

    #[test]
    fn prompt_recusado_volta_ao_que_foi_dito() {
        let c = DitadoConfig::default();
        let s = rodar(prompt(
            "corrige o bug de 3 linhas",
            "receita",
            &c,
            Lingua::Pt,
            |_, _| std::future::ready(Ok("Corrija o bug em 9 linhas.".to_string())),
        ));
        assert_eq!(s.texto, "corrige o bug de 3 linhas");
        assert!(matches!(s.aviso, Some(Aviso::IaRecusada(_))));
    }

    #[test]
    fn prompt_bom_passa() {
        let c = DitadoConfig::default();
        let s = rodar(prompt(
            "corrige o bug de login",
            "receita",
            &c,
            Lingua::Pt,
            |sis, usu| {
                assert_eq!(sis, "receita");
                assert_eq!(usu, "corrige o bug de login");
                std::future::ready(Ok("Objetivo: corrigir o bug de login.".to_string()))
            },
        ));
        assert_eq!(s.texto, "Objetivo: corrigir o bug de login.");
        assert_eq!(s.aviso, None);
    }

    #[test]
    fn comando_por_voz_recusa_numero_inventado() {
        let c = DitadoConfig::default();
        let r = rodar(reescrever(
            "O prazo é 10 dias.",
            "deixa formal",
            trava::Regras::PROMPT,
            &c,
            |_, _| std::future::ready(Ok("O prazo é de 30 dias.".to_string())),
        ));
        assert!(matches!(r, Err(Aviso::IaRecusada(_))));
        let r = rodar(reescrever(
            "o prazo é 10 dias",
            "deixa formal",
            trava::Regras::PROMPT,
            &c,
            |_, _| std::future::ready(Ok("O prazo é de 10 dias.".to_string())),
        ));
        assert_eq!(r, Ok("O prazo é de 10 dias.".to_string()));
    }

    #[test]
    fn resumo_pode_deixar_numeros_de_fora() {
        let c = DitadoConfig::default();
        let regras = lalia_core::comandos::Tarefa::Resumir.regras();
        let r = rodar(reescrever(
            "Vendemos 10 carros e 3 motos.",
            "resume",
            regras,
            &c,
            |_, _| std::future::ready(Ok("As vendas foram boas.".to_string())),
        ));
        assert_eq!(r, Ok("As vendas foram boas.".to_string()));
    }

    #[test]
    fn plano_de_traducao() {
        use PlanoTraducao::*;
        let en = Some(Destino::Ingles);
        assert_eq!(plano_traducao(None, "", true), Nenhuma);
        assert_eq!(plano_traducao(None, "", false), Nenhuma);
        assert_eq!(plano_traducao(None, "klingon", true), Nenhuma);
        assert_eq!(plano_traducao(en, "", true), Traduzir(Destino::Ingles));
        assert_eq!(
            plano_traducao(None, "es", true),
            Traduzir(Destino::Espanhol)
        );
        // o pedido falado manda no idioma
        assert_eq!(plano_traducao(en, "es", true), Traduzir(Destino::Ingles));
        assert_eq!(plano_traducao(en, "", false), SemIa(Destino::Ingles));
        assert_eq!(plano_traducao(None, "de", false), SemIa(Destino::Alemao));
    }

    fn ia_traduz(_: String, u: String) -> std::future::Ready<Result<String, String>> {
        assert!(u.contains("Traduza o texto para o inglês"), "{u}");
        std::future::ready(Ok("\"Tomorrow I arrive at ten.\"".into()))
    }

    #[test]
    fn traduz_o_ditado_com_pedido() {
        let c = DitadoConfig::default();
        let s = rodar(ditado_traduzido(
            "Amanhã eu chego às dez.",
            &c,
            Lingua::Pt,
            Some(Destino::Ingles),
            true,
            ia_traduz,
        ));
        assert_eq!(s.texto, "Tomorrow I arrive at ten.");
        assert_eq!(s.aviso, None);
    }

    #[test]
    fn opcao_ligada_traduz_sem_pedido_e_desligada_nao() {
        let c = DitadoConfig {
            traduzir_para: "en".into(),
            ..Default::default()
        };
        let s = rodar(ditado_traduzido(
            "Amanhã eu chego às dez.",
            &c,
            Lingua::Pt,
            None,
            true,
            ia_traduz,
        ));
        assert_eq!(s.texto, "Tomorrow I arrive at ten.");
        let off = DitadoConfig::default();
        let s = rodar(ditado_traduzido(
            "Amanhã eu chego às dez.",
            &off,
            Lingua::Pt,
            None,
            true,
            sem_ia_fn,
        ));
        assert_eq!(s.texto, "Amanhã eu chego às dez.");
        assert_eq!(s.aviso, None);
    }

    fn sem_ia_fn(_: String, _: String) -> std::future::Ready<Result<String, String>> {
        panic!("a IA não devia ser chamada")
    }

    #[test]
    fn sem_ia_cola_o_original_com_aviso() {
        let c = DitadoConfig::default();
        let s = rodar(ditado_traduzido(
            "Amanhã eu chego às dez.",
            &c,
            Lingua::Pt,
            Some(Destino::Ingles),
            false,
            sem_ia_fn,
        ));
        assert_eq!(s.texto, "Amanhã eu chego às dez.");
        assert!(matches!(s.aviso, Some(Aviso::IaFalhou(_))));
    }

    #[test]
    fn ia_que_falha_ou_conversa_nao_perde_o_ditado() {
        let c = DitadoConfig::default();
        let falha =
            |_: String, _: String| std::future::ready(Err::<String, _>("prazo".to_string()));
        let s = rodar(ditado_traduzido(
            "Amanhã eu chego às dez.",
            &c,
            Lingua::Pt,
            Some(Destino::Ingles),
            true,
            falha,
        ));
        assert_eq!(s.texto, "Amanhã eu chego às dez.");
        assert!(matches!(s.aviso, Some(Aviso::IaFalhou(_))));
        let conversa = |_: String, _: String| {
            std::future::ready(Ok::<_, String>(
                "Claro! Aqui está a tradução: Tomorrow I arrive at ten.".to_string(),
            ))
        };
        let s = rodar(ditado_traduzido(
            "Amanhã eu chego às dez.",
            &c,
            Lingua::Pt,
            Some(Destino::Ingles),
            true,
            conversa,
        ));
        assert_eq!(s.texto, "Amanhã eu chego às dez.");
        assert!(matches!(s.aviso, Some(Aviso::IaRecusada(_))));
    }

    #[test]
    fn aspas_de_fora_saem_so_quando_o_original_nao_tinha() {
        assert_eq!(sem_aspas_de_fora("oi", "\"Hi\""), "Hi");
        assert_eq!(sem_aspas_de_fora("oi", "“Hi”"), "Hi");
        assert_eq!(sem_aspas_de_fora("\"oi\"", "\"Hi\""), "\"Hi\"");
        assert_eq!(
            sem_aspas_de_fora("oi", "He said \"hi\" and \"bye\""),
            "He said \"hi\" and \"bye\""
        );
    }

    #[test]
    fn snippet_nao_e_traduzido() {
        let mut c = DitadoConfig::default();
        c.snippets.push(SnippetCfg {
            gatilho: "meu endereço".into(),
            texto: "Rua das Flores, 10".into(),
        });
        let s = rodar(ditado_traduzido(
            "meu endereço",
            &c,
            Lingua::Pt,
            Some(Destino::Ingles),
            true,
            sem_ia_fn,
        ));
        assert_eq!(s.texto, "Rua das Flores, 10");
    }
}
