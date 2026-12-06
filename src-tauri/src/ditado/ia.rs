//! Pedido à IA de texto: servidor compatível com OpenAI, local por padrão.
//! Com `ia_lalia`, o pedido vai para o `llama-server` da própria Lalia (sobe sob demanda).
use super::config::DitadoConfig;
use super::ia_servidor;
use crate::settings::{PostProcessApiFormat, PostProcessProvider};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::time::Duration;

const PRAZO: Duration = Duration::from_secs(60);

/// Pedidos em curso (o estado "carregando"). Conta também pedido cancelado pelo prazo de quem chamou.
static EM_CURSO: AtomicUsize = AtomicUsize::new(0);
/// Como terminou o último pedido: `NENHUM` (ainda não houve, ou a configuração mudou), `RESPONDEU`
/// ou `FALHOU`.
static ULTIMO: AtomicU8 = AtomicU8::new(NENHUM);
const NENHUM: u8 = 0;
const RESPONDEU: u8 = 1;
const FALHOU: u8 = 2;

/// A configuração da IA mudou: o último resultado não vale mais.
pub fn esquecer_resultado() {
    ULTIMO.store(NENHUM, Ordering::SeqCst);
}

struct Curso;

impl Curso {
    fn novo() -> Self {
        EM_CURSO.fetch_add(1, Ordering::SeqCst);
        Curso
    }
}

impl Drop for Curso {
    fn drop(&mut self) {
        EM_CURSO.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Há uma IA escolhida (modelo da IA local, ou modelo de um servidor)?
pub fn configurada(cfg: &DitadoConfig) -> bool {
    if cfg.ia_lalia {
        !cfg.ia_local_modelo.trim().is_empty() && !cfg.ia_local_pasta.trim().is_empty()
    } else {
        !cfg.ia_modelo.trim().is_empty()
    }
}

/// Estado da IA para a pílula e o Início: "desligada" (sem modelo escolhido), "carregando" (há
/// pedido em curso, inclusive o servidor local subindo), "pronta" (o último pedido respondeu),
/// "falhou" (o último pedido falhou) ou "configurada" (escolhida, ainda sem pedido nesta sessão).
pub fn estado(cfg: &DitadoConfig) -> &'static str {
    if !configurada(cfg) {
        "desligada"
    } else if EM_CURSO.load(Ordering::SeqCst) > 0 {
        "carregando"
    } else {
        match ULTIMO.load(Ordering::SeqCst) {
            RESPONDEU => "pronta",
            FALHOU => "falhou",
            _ => "configurada",
        }
    }
}

pub fn provedor(base: &str) -> PostProcessProvider {
    PostProcessProvider {
        id: "lalia".into(),
        label: "Lalia".into(),
        base_url: base.trim().to_string(),
        allow_base_url_edit: true,
        models_endpoint: Some("/models".into()),
        supports_structured_output: false,
        api_format: PostProcessApiFormat::OpenAi,
    }
}

/// Servidor, chave e modelo deste pedido. A IA da Lalia sobe aqui, antes do prazo de 60 s.
pub(crate) async fn destino(
    cfg: &DitadoConfig,
) -> Result<(PostProcessProvider, String, String), String> {
    if cfg.ia_lalia {
        let c = ia_servidor::conexao(cfg).await?;
        return Ok((
            provedor(&c.url),
            c.chave,
            cfg.ia_local_modelo.trim().to_string(),
        ));
    }
    Ok((
        provedor(&cfg.ia_url),
        super::cofre::ler().unwrap_or_default(),
        cfg.ia_modelo.trim().to_string(),
    ))
}

pub async fn pedir(cfg: &DitadoConfig, system: &str, user: &str) -> Result<String, String> {
    let _curso = Curso::novo();
    let r = pedir_sem_estado(cfg, system, user).await;
    ULTIMO.store(if r.is_ok() { RESPONDEU } else { FALHOU }, Ordering::SeqCst);
    r
}

async fn pedir_sem_estado(cfg: &DitadoConfig, system: &str, user: &str) -> Result<String, String> {
    let (provedor, chave, modelo) = destino(cfg).await?;
    if modelo.is_empty() {
        return Err("nenhum modelo de IA escolhido".into());
    }
    let chamada = crate::llm_client::send_chat_completion_with_schema(
        &provedor,
        chave,
        &modelo,
        user.to_string(),
        Some(system.to_string()),
        None,
        true,
    );
    let resp = tokio::time::timeout(PRAZO, chamada)
        .await
        .map_err(|_| "a IA demorou demais".to_string())??;
    let texto = resp.ok_or("a IA não respondeu")?;
    let limpo = crate::actions::strip_think_block(&texto);
    Ok(crate::actions::strip_invisible_chars(limpo)
        .trim()
        .to_string())
}

// resposta em fluxo (SSE): a fala começa antes de a IA terminar.

/// Um evento do fluxo: um pedaço de texto da resposta, o fim (`[DONE]`) ou um erro do servidor.
#[derive(Debug, PartialEq)]
pub enum Evento {
    Texto(String),
    Fim,
    Erro(String),
}

/// Lê o SSE de `/chat/completions` aos pedaços: a linha pode chegar cortada ao meio, inclusive no
/// meio de um caractere UTF-8, então só se lê o que já tem a quebra de linha.
#[derive(Default)]
pub struct Sse {
    resto: Vec<u8>,
}

impl Sse {
    pub fn empurrar(&mut self, bytes: &[u8]) -> Vec<Evento> {
        self.resto.extend_from_slice(bytes);
        let mut eventos = Vec::new();
        while let Some(i) = self.resto.iter().position(|&b| b == b'\n') {
            let linha: Vec<u8> = self.resto.drain(..=i).collect();
            let linha = String::from_utf8_lossy(&linha);
            let Some(dado) = linha.trim().strip_prefix("data:") else {
                continue; // linha vazia, comentário (": ping") ou outro campo
            };
            let dado = dado.trim();
            if dado == "[DONE]" {
                eventos.push(Evento::Fim);
            } else if let Ok(v) = serde_json::from_str::<serde_json::Value>(dado) {
                if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
                    let msg = e["message"]
                        .as_str()
                        .map_or_else(|| e.to_string(), String::from);
                    eventos.push(Evento::Erro(msg));
                } else if let Some(t) = v["choices"][0]["delta"]["content"]
                    .as_str()
                    .filter(|t| !t.is_empty())
                {
                    eventos.push(Evento::Texto(t.to_string()));
                }
            }
        }
        eventos
    }
}

/// Até o primeiro pedaço (o servidor local pode estar processando o prompt).
const PRAZO_PRIMEIRO: Duration = PRAZO;
/// Entre um pedaço e o seguinte.
const PRAZO_ENTRE: Duration = Duration::from_secs(20);

/// Como `pedir`, mas em fluxo: `ao_pedaco` recebe cada pedaço de texto na hora e devolve `false`
/// para parar de ler (pedido cancelado). Devolve o texto inteiro, sem `<think>` nem caracteres
/// invisíveis. Se o servidor recusar `stream` (400 ou 422), pede de novo sem fluxo e entrega o
/// texto de uma vez.
pub async fn pedir_em_fluxo(
    cfg: &DitadoConfig,
    system: &str,
    user: &str,
    mut ao_pedaco: impl FnMut(&str) -> bool,
) -> Result<String, String> {
    let _curso = Curso::novo();
    let r = fluxo(cfg, system, user, &mut ao_pedaco).await;
    ULTIMO.store(if r.is_ok() { RESPONDEU } else { FALHOU }, Ordering::SeqCst);
    r
}

async fn fluxo(
    cfg: &DitadoConfig,
    system: &str,
    user: &str,
    ao_pedaco: &mut impl FnMut(&str) -> bool,
) -> Result<String, String> {
    let (provedor, chave, modelo) = destino(cfg).await?;
    if modelo.is_empty() {
        return Err("nenhum modelo de IA escolhido".into());
    }
    let url = format!(
        "{}/chat/completions",
        provedor.base_url.trim_end_matches('/')
    );
    let corpo = corpo_do_fluxo(&modelo, system, user, cfg.ia_lalia);
    let mut req = reqwest::Client::new().post(&url).json(&corpo);
    if !chave.is_empty() {
        req = req.bearer_auth(&chave);
    }
    let mut resp = tokio::time::timeout(PRAZO_PRIMEIRO, req.send())
        .await
        .map_err(|_| "a IA demorou demais".to_string())?
        .map_err(|e| e.to_string())?;
    let status = resp.status();
    if matches!(status.as_u16(), 400 | 422) {
        // O servidor não aceita `stream`: o pedido de sempre, e o texto vem de uma vez.
        let texto = pedir_sem_estado(cfg, system, user).await?;
        ao_pedaco(&texto);
        return Ok(texto);
    }
    if !status.is_success() {
        return Err(format!("a IA respondeu {status}"));
    }
    let (mut sse, mut inteiro, mut prazo) = (Sse::default(), String::new(), PRAZO_PRIMEIRO);
    'fluxo: loop {
        let pedaco = tokio::time::timeout(prazo, resp.chunk())
            .await
            .map_err(|_| "a IA parou de responder".to_string())?
            .map_err(|e| e.to_string())?;
        prazo = PRAZO_ENTRE;
        let Some(bytes) = pedaco else { break };
        for e in sse.empurrar(&bytes) {
            match e {
                Evento::Texto(t) => {
                    inteiro.push_str(&t);
                    if !ao_pedaco(&t) {
                        break 'fluxo;
                    }
                }
                Evento::Fim => break 'fluxo,
                Evento::Erro(m) => return Err(m),
            }
        }
    }
    let limpo = crate::actions::strip_think_block(&inteiro);
    Ok(crate::actions::strip_invisible_chars(limpo)
        .trim()
        .to_string())
}

fn corpo_do_fluxo(modelo: &str, system: &str, user: &str, local: bool) -> serde_json::Value {
    let mut c = serde_json::json!({
        "model": modelo,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user}
        ],
        "stream": true
    });
    // Só o `llama-server` da Lalia: um servidor remoto pode recusar o campo desconhecido.
    if local {
        c["cache_prompt"] = true.into();
    }
    c
}

pub async fn modelos(cfg: &DitadoConfig) -> Result<Vec<String>, String> {
    let (provedor, chave, _) = destino(cfg).await?;
    crate::llm_client::fetch_models(&provedor, chave).await
}

#[cfg(test)]
mod testes_fluxo {
    use super::*;

    fn texto(t: &str) -> Evento {
        Evento::Texto(t.into())
    }

    #[test]
    fn sse_le_pedacos_fim_e_linhas_vazias() {
        let mut s = Sse::default();
        let e = s.empurrar(
            b": ping\n\ndata: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n\
data: {\"choices\":[{\"delta\":{\"content\":\"Ol\xc3\xa1\"}}]}\r\n\ndata: [DONE]\n\n",
        );
        assert_eq!(e, [texto("Olá"), Evento::Fim]);
    }

    #[test]
    fn sse_junta_linha_cortada_no_meio_ate_no_meio_do_caractere() {
        let linha = "data: {\"choices\":[{\"delta\":{\"content\":\"ação\"}}]}\n\n".as_bytes();
        // Corta dentro do "ç" (2 bytes) e dentro da palavra "data".
        let corte = linha.iter().position(|&b| b == 0xc3).unwrap() + 1;
        let mut s = Sse::default();
        assert!(s.empurrar(&linha[..3]).is_empty());
        assert!(s.empurrar(&linha[3..corte]).is_empty());
        assert_eq!(s.empurrar(&linha[corte..]), [texto("ação")]);
    }

    #[test]
    fn sse_ignora_conteudo_vazio_e_json_ruim_e_reporta_erro() {
        let mut s = Sse::default();
        let e = s.empurrar(
            b"data: {\"choices\":[{\"delta\":{\"content\":\"\"}}]}\ndata: nao e json\n\
data: {\"choices\":[]}\ndata:{\"error\":{\"message\":\"sem memoria\"}}\n",
        );
        assert_eq!(e, [Evento::Erro("sem memoria".into())]);
        // Sem a quebra de linha ainda não é um evento.
        assert!(s.empurrar(b"data: [DONE]").is_empty());
        assert_eq!(s.empurrar(b"\n"), [Evento::Fim]);
    }

    #[test]
    fn corpo_so_leva_cache_na_ia_local() {
        let local = corpo_do_fluxo("m", "s", "u", true);
        assert_eq!(local["cache_prompt"], true);
        assert_eq!(local["stream"], true);
        let remoto = corpo_do_fluxo("m", "s", "u", false);
        assert!(remoto.get("cache_prompt").is_none());
        assert_eq!(remoto["messages"][0]["content"], "s");
    }

    /// Servidor falso: responde ao primeiro pedido com `resposta` (já com cabeçalho HTTP) e, se
    /// houver, ao segundo com `segunda`. Devolve a porta e o que cada pedido trouxe.
    async fn falso(
        respostas: Vec<(&'static str, Vec<&'static [u8]>)>,
    ) -> (u16, tokio::task::JoinHandle<Vec<String>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let porta = l.local_addr().unwrap().port();
        let h = tokio::spawn(async move {
            let mut pedidos = Vec::new();
            for (cabecalho, pedacos) in respostas {
                let (mut c, _) = l.accept().await.unwrap();
                let mut buf = vec![0u8; 16384];
                let mut n = 0;
                // Lê até o corpo inteiro (cabeçalho + Content-Length).
                loop {
                    n += c.read(&mut buf[n..]).await.unwrap();
                    let t = String::from_utf8_lossy(&buf[..n]).to_string();
                    if let Some(i) = t.find("\r\n\r\n") {
                        let tam = t[..i]
                            .to_lowercase()
                            .split("content-length:")
                            .nth(1)
                            .and_then(|r| r.split("\r\n").next()?.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        if n >= i + 4 + tam {
                            pedidos.push(t[i + 4..].to_string());
                            break;
                        }
                    }
                }
                c.write_all(cabecalho.as_bytes()).await.unwrap();
                for p in pedacos {
                    c.write_all(p).await.unwrap();
                    c.flush().await.unwrap();
                    tokio::time::sleep(Duration::from_millis(30)).await;
                }
                let _ = c.shutdown().await;
            }
            pedidos
        });
        (porta, h)
    }

    fn cfg_remota(porta: u16) -> DitadoConfig {
        DitadoConfig {
            ia_lalia: false,
            ia_url: format!("http://127.0.0.1:{porta}/v1"),
            ia_modelo: "modelo".into(),
            ..Default::default()
        }
    }

    const SSE: &str =
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";

    #[tokio::test]
    async fn fluxo_de_ponta_a_ponta_entrega_os_pedacos_e_o_texto_limpo() {
        let (porta, h) = falso(vec![(
            SSE,
            vec![
                b"data: {\"choices\":[{\"delta\":{\"content\":\"<think>hum</think>Oi, tu\"}}]}\n\n",
                b"data: {\"choices\":[{\"delta\":{\"con",
                b"tent\":\"do bem? \"}}]}\n\ndata: [DONE]\n\n",
            ],
        )])
        .await;
        let mut vistos = Vec::new();
        let r = pedir_em_fluxo(&cfg_remota(porta), "sistema", "usuario", |t| {
            vistos.push(t.to_string());
            true
        })
        .await;
        assert_eq!(r.unwrap(), "Oi, tudo bem?");
        assert_eq!(vistos, ["<think>hum</think>Oi, tu", "do bem? "]);
        let pedido: serde_json::Value = serde_json::from_str(&h.await.unwrap()[0]).unwrap();
        assert_eq!(pedido["stream"], true);
        assert!(pedido.get("cache_prompt").is_none()); // servidor remoto
        assert_eq!(estado(&cfg_remota(porta)), "pronta");
    }

    #[tokio::test]
    async fn cancelar_no_pedaco_para_de_ler() {
        let (porta, _h) = falso(vec![(
            SSE,
            vec![
                b"data: {\"choices\":[{\"delta\":{\"content\":\"um \"}}]}\n\n",
                b"data: {\"choices\":[{\"delta\":{\"content\":\"dois \"}}]}\n\n",
                b"data: {\"choices\":[{\"delta\":{\"content\":\"tres\"}}]}\n\n",
            ],
        )])
        .await;
        let mut n = 0;
        let r = pedir_em_fluxo(&cfg_remota(porta), "s", "u", |_| {
            n += 1;
            n < 2
        })
        .await;
        assert_eq!(n, 2); // o terceiro pedaço nem foi entregue
        assert_eq!(r.unwrap(), "um dois");
    }

    #[tokio::test]
    async fn servidor_que_recusa_stream_recebe_o_pedido_sem_fluxo() {
        let json = "{\"choices\":[{\"message\":{\"content\":\"Resposta inteira.\"}}]}";
        let ok: &'static str = Box::leak(
            format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{json}",
                json.len()
            )
            .into_boxed_str(),
        );
        let (porta, h) = falso(vec![
            (
                "HTTP/1.1 400 Bad Request\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                vec![],
            ),
            (ok, vec![]),
        ])
        .await;
        let mut vistos = Vec::new();
        let r = pedir_em_fluxo(&cfg_remota(porta), "s", "u", |t| {
            vistos.push(t.to_string());
            true
        })
        .await;
        assert_eq!(r.unwrap(), "Resposta inteira.");
        assert_eq!(vistos, ["Resposta inteira."]);
        let pedidos = h.await.unwrap();
        assert!(pedidos[0].contains("\"stream\":true"));
        assert!(!pedidos[1].contains("\"stream\":true"));
    }

    #[tokio::test]
    async fn erro_do_servidor_no_meio_do_fluxo_chega_depois_do_que_ja_foi_falado() {
        let (porta, _h) = falso(vec![(
            SSE,
            vec![
                b"data: {\"choices\":[{\"delta\":{\"content\":\"Ola. \"}}]}\n\n",
                b"data: {\"error\":{\"message\":\"caiu\"}}\n\n",
            ],
        )])
        .await;
        let mut vistos = 0;
        let r = pedir_em_fluxo(&cfg_remota(porta), "s", "u", |_| {
            vistos += 1;
            true
        })
        .await;
        assert_eq!(vistos, 1);
        assert_eq!(r.unwrap_err(), "caiu");
    }
}
