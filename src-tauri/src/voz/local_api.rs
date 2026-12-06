// API local para a extensão. Só 127.0.0.1:47825.
// Defesas: Host exato (contra DNS rebinding), Origin só chrome-extension://, token Bearer
// (só o hash fica no disco), sem CORS (a extensão usa host_permissions, páginas comuns não leem nada).
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub const PORTA: u16 = 47825;
pub const MAX_CARACTERES: usize = 2000;
/// Texto que /v1/resumir aceita: o mesmo teto em que ia_leitura corta o texto para a IA.
pub const MAX_RESUMO_ENTRADA: usize = 12_000;
const MAX_CORPO: usize = 64 * 1024;
// "Ouvir depois": um artigo cabe no corpo; o texto ainda é limitado em fila_ouvir.
const MAX_CORPO_FILA: usize = 1024 * 1024;
const MAX_CABECALHO: usize = 16 * 1024;
const VALIDADE_CODIGO: Duration = Duration::from_secs(120);
const TENTATIVAS: u8 = 5;

pub struct Pedido {
    pub metodo: String,
    pub caminho: String,
    pub cabecalhos: HashMap<String, String>,
    pub corpo: Vec<u8>,
}

#[derive(Debug, PartialEq)]
pub enum Resposta {
    Json(u16, String),
    /// Pedido de fala já validado: o chamador sintetiza.
    Falar {
        texto: String,
        voz: String,
        velocidade: f32,
    },
    /// Pareamento feito: o chamador guarda o hash e entrega o token.
    Pareado {
        token: String,
        hash: String,
    },
    /// Pedido de resumo já validado: o chamador pede à IA.
    Resumir {
        texto: String,
    },
    // pedido de "Ouvir depois" já validado: o chamador guarda na fila.
    Fila {
        titulo: String,
        texto: String,
        url: Option<String>,
    },
}

fn erro(status: u16, msg: &str) -> Resposta {
    Resposta::Json(status, serde_json::json!({ "erro": msg }).to_string())
}

/// Corpo de POST /v1/resumir: JSON com `texto` não vazio, até MAX_RESUMO_ENTRADA caracteres.
pub fn validar_resumir(corpo: &[u8]) -> Result<String, Resposta> {
    #[derive(Deserialize)]
    struct R {
        texto: String,
    }
    let r: R = serde_json::from_slice(corpo).map_err(|_| erro(400, "json inválido"))?;
    if r.texto.trim().is_empty() {
        return Err(erro(400, "texto vazio"));
    }
    if r.texto.chars().count() > MAX_RESUMO_ENTRADA {
        return Err(erro(413, "texto acima de 12000 caracteres"));
    }
    Ok(r.texto)
}

#[derive(Default)]
struct Codigo {
    valor: String,
    expira: Option<Instant>,
    tentativas: u8,
}

#[derive(Default)]
pub struct ApiEstado {
    codigo: Mutex<Codigo>,
    token_hash: Mutex<Option<String>>,
    /// Há IA escolhida no app (vai em /v1/saude). Atualizada por atender antes de tratar.
    ia: AtomicBool,
}

pub fn hash_token(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn aleatorio<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("sem fonte de números aleatórios do sistema");
    b
}

impl ApiEstado {
    pub fn com_hash(hash: Option<String>) -> Self {
        Self {
            codigo: Default::default(),
            token_hash: Mutex::new(hash),
            ia: AtomicBool::new(false),
        }
    }

    pub fn definir_ia(&self, ativa: bool) {
        self.ia.store(ativa, Ordering::Relaxed);
    }

    /// Novo código de 6 dígitos (vale 2 min, 5 tentativas). Substitui o anterior.
    pub fn novo_codigo(&self) -> String {
        // descarta a faixa final para o resto da divisão não enviesar (4_294_000_000 é múltiplo de 1_000_000)
        let n = loop {
            let n = u32::from_le_bytes(aleatorio::<4>());
            if n < 4_294_000_000 {
                break n % 1_000_000;
            }
        };
        let valor = format!("{n:06}");
        *self.codigo.lock().unwrap() = Codigo {
            valor: valor.clone(),
            expira: Some(Instant::now() + VALIDADE_CODIGO),
            tentativas: 0,
        };
        valor
    }

    pub fn desparear(&self) {
        *self.token_hash.lock().unwrap() = None;
    }

    pub fn pareado(&self) -> bool {
        self.token_hash.lock().unwrap().is_some()
    }

    fn parear(&self, enviado: &str, agora: Instant) -> Resposta {
        let mut c = self.codigo.lock().unwrap();
        let vivo = c.expira.map(|e| agora < e).unwrap_or(false) && c.tentativas < TENTATIVAS;
        if !vivo {
            return erro(403, "codigo expirado ou sem tentativas; gere outro no app");
        }
        // comparação sem curto-circuito
        let igual = enviado.len() == c.valor.len()
            && enviado
                .bytes()
                .zip(c.valor.bytes())
                .fold(0u8, |a, (x, y)| a | (x ^ y))
                == 0;
        if !igual {
            c.tentativas += 1;
            return erro(403, "codigo errado");
        }
        *c = Codigo::default(); // uso único
        let token: String = aleatorio::<32>()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let hash = hash_token(&token);
        *self.token_hash.lock().unwrap() = Some(hash.clone());
        Resposta::Pareado { token, hash }
    }

    fn autorizado(&self, p: &Pedido) -> bool {
        let Some(esperado) = self.token_hash.lock().unwrap().clone() else {
            return false;
        };
        let Some(token) = p
            .cabecalhos
            .get("authorization")
            .and_then(|a| a.strip_prefix("Bearer "))
        else {
            return false;
        };
        let h = hash_token(token.trim());
        h.len() == esperado.len()
            && h.bytes()
                .zip(esperado.bytes())
                .fold(0u8, |a, (x, y)| a | (x ^ y))
                == 0
    }

    /// Regras puras da API: não toca em rede nem em motor.
    pub fn tratar(&self, p: &Pedido, agora: Instant) -> Resposta {
        match p.cabecalhos.get("host") {
            Some(h) if h == &format!("127.0.0.1:{PORTA}") || h == &format!("localhost:{PORTA}") => {
            }
            _ => return erro(403, "host não permitido"),
        }
        if let Some(o) = p.cabecalhos.get("origin") {
            if !o.starts_with("chrome-extension://") {
                return erro(403, "origem não permitida");
            }
        }
        match (p.metodo.as_str(), p.caminho.as_str()) {
            ("GET", "/v1/saude") => Resposta::Json(
                200,
                serde_json::json!({"app": "lalia", "versao": env!("CARGO_PKG_VERSION"), "ia": self.ia.load(Ordering::Relaxed)})
                    .to_string(),
            ),
            ("POST", "/v1/parear") => {
                #[derive(Deserialize)]
                struct C {
                    codigo: String,
                }
                match serde_json::from_slice::<C>(&p.corpo) {
                    Ok(c) => self.parear(&c.codigo, agora),
                    Err(_) => erro(400, "json inválido"),
                }
            }
            ("GET", "/v1/audio/voices") | ("POST", "/v1/audio/speech") | ("POST", "/v1/fila")
                if !self.autorizado(p) =>
            {
                erro(401, "token inválido")
            }
            // "Ouvir depois": o texto entra na fila (ver voz/fila_ouvir.rs).
            ("POST", "/v1/fila") => {
                #[derive(Deserialize)]
                struct F {
                    #[serde(default)]
                    titulo: String,
                    texto: String,
                    url: Option<String>,
                }
                let Ok(f) = serde_json::from_slice::<F>(&p.corpo) else {
                    return erro(400, "json inválido");
                };
                match super::fila_ouvir::validar(&f.titulo, &f.texto, f.url.as_deref()) {
                    Ok((titulo, texto, url)) => Resposta::Fila { titulo, texto, url },
                    Err(e) => erro(400, &e),
                }
            }
            ("GET", "/v1/audio/voices") => {
                let v: Vec<_> = super::motor::VOZES
                    .iter()
                    .map(|(id, nome)| serde_json::json!({"id": id, "nome": nome}))
                    .collect();
                Resposta::Json(200, serde_json::json!({ "voices": v }).to_string())
            }
            ("POST", "/v1/audio/speech") => {
                #[derive(Deserialize)]
                struct F {
                    input: String,
                    voice: Option<String>,
                    speed: Option<f32>,
                }
                let Ok(f) = serde_json::from_slice::<F>(&p.corpo) else {
                    return erro(400, "json inválido");
                };
                if f.input.trim().is_empty() {
                    return erro(400, "texto vazio");
                }
                if f.input.chars().count() > MAX_CARACTERES {
                    return erro(413, "texto acima de 2000 caracteres");
                }
                let velocidade = f
                    .speed
                    .filter(|v| v.is_finite())
                    .unwrap_or(1.0)
                    .clamp(0.5, 2.0);
                Resposta::Falar {
                    texto: f.input,
                    voz: f.voice.unwrap_or_default(),
                    velocidade,
                }
            }
            ("POST", "/v1/resumir") if !self.autorizado(p) => erro(401, "token inválido"),
            ("POST", "/v1/resumir") => match validar_resumir(&p.corpo) {
                Ok(texto) => Resposta::Resumir { texto },
                Err(r) => r,
            },
            (
                _,
                "/v1/saude" | "/v1/parear" | "/v1/audio/voices" | "/v1/audio/speech" | "/v1/fila"
                | "/v1/resumir",
            ) => erro(405, "método não permitido"),
            _ => erro(404, "rota desconhecida"),
        }
    }
}

/// Lê cabeçalhos e corpo; recusa o que passar dos limites.
fn analisar_cabecalho(bruto: &str) -> Result<(String, String, HashMap<String, String>), Resposta> {
    let mut linhas = bruto.split("\r\n");
    let inicial = linhas.next().unwrap_or_default();
    let mut partes = inicial.split(' ');
    let (Some(metodo), Some(alvo), Some(versao), None) =
        (partes.next(), partes.next(), partes.next(), partes.next())
    else {
        return Err(erro(400, "requisição inválida"));
    };
    if !versao.starts_with("HTTP/1.") {
        return Err(erro(400, "requisição inválida"));
    }
    let mut cab = HashMap::new();
    for l in linhas.filter(|l| !l.is_empty()) {
        let (k, v) = l
            .split_once(':')
            .ok_or_else(|| erro(400, "cabeçalho inválido"))?;
        // cabeçalho repetido (Host, Content-Length) é ambíguo: recusa
        if cab
            .insert(k.trim().to_ascii_lowercase(), v.trim().to_string())
            .is_some()
        {
            return Err(erro(400, "cabeçalho repetido"));
        }
    }
    let caminho = alvo.split('?').next().unwrap_or(alvo).to_string();
    Ok((metodo.to_string(), caminho, cab))
}

async fn ler_pedido(s: &mut tokio::net::TcpStream) -> Result<Pedido, Resposta> {
    let mut buf: Vec<u8> = Vec::new();
    let mut tmp = [0u8; 4096];
    let fim = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if buf.len() > MAX_CABECALHO {
            return Err(erro(431, "cabeçalho grande demais"));
        }
        let n = s
            .read(&mut tmp)
            .await
            .map_err(|_| erro(400, "leitura falhou"))?;
        if n == 0 {
            return Err(erro(400, "conexão encerrada"));
        }
        buf.extend_from_slice(&tmp[..n]);
    };
    let cabecalho =
        std::str::from_utf8(&buf[..fim]).map_err(|_| erro(400, "cabeçalho inválido"))?;
    let (metodo, caminho, cabecalhos) = analisar_cabecalho(cabecalho)?;
    let tamanho: usize = match cabecalhos.get("content-length") {
        Some(v) => v
            .parse()
            .map_err(|_| erro(400, "content-length inválido"))?,
        None => 0,
    };
    let limite = if caminho == "/v1/fila" {
        MAX_CORPO_FILA
    } else {
        MAX_CORPO
    };
    if tamanho > limite {
        return Err(erro(413, "corpo grande demais"));
    }
    let mut corpo = buf[fim + 4..].to_vec();
    while corpo.len() < tamanho {
        let n = s
            .read(&mut tmp)
            .await
            .map_err(|_| erro(400, "leitura falhou"))?;
        if n == 0 {
            return Err(erro(400, "corpo incompleto"));
        }
        corpo.extend_from_slice(&tmp[..n]);
    }
    corpo.truncate(tamanho);
    Ok(Pedido {
        metodo,
        caminho,
        cabecalhos,
        corpo,
    })
}

async fn escrever(s: &mut tokio::net::TcpStream, status: u16, tipo: &str, corpo: &[u8]) {
    let frase = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        503 => "Service Unavailable",
        431 => "Request Header Fields Too Large",
        _ => "Internal Server Error",
    };
    let cab = format!("HTTP/1.1 {status} {frase}\r\nContent-Type: {tipo}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", corpo.len());
    let _ = s.write_all(cab.as_bytes()).await;
    let _ = s.write_all(corpo).await;
    let _ = s.shutdown().await;
}

async fn atender(app: AppHandle, mut s: tokio::net::TcpStream) {
    let pedido = match tokio::time::timeout(Duration::from_secs(10), ler_pedido(&mut s)).await {
        Ok(Ok(p)) => p,
        Ok(Err(Resposta::Json(c, j))) => {
            return escrever(&mut s, c, "application/json", j.as_bytes()).await
        }
        _ => return,
    };
    let Some(st) = app.try_state::<std::sync::Arc<super::VozState>>() else {
        return;
    };
    let st = st.inner().clone();
    let cfg_ia = crate::settings::get_settings(&app).ditado;
    st.api.definir_ia(crate::ditado::ia::configurada(&cfg_ia));
    match st.api.tratar(&pedido, Instant::now()) {
        Resposta::Json(c, j) => escrever(&mut s, c, "application/json", j.as_bytes()).await,
        Resposta::Resumir { texto } => match super::ia_leitura::resumir(&cfg_ia, &texto).await {
            Some(resumo) => {
                escrever(
                    &mut s,
                    200,
                    "application/json",
                    serde_json::json!({ "resumo": resumo }).to_string().as_bytes(),
                )
                .await
            }
            None => {
                escrever(
                    &mut s,
                    503,
                    "application/json",
                    serde_json::json!({ "erro": "a IA não respondeu ou o texto é curto demais para resumir" })
                        .to_string()
                        .as_bytes(),
                )
                .await
            }
        },
        Resposta::Fila { titulo, texto, url } => {
            if !super::config(&app).ouvir_depois {
                return escrever(
                    &mut s,
                    403,
                    "application/json",
                    serde_json::json!({ "erro": "ouvir depois está desligado no app" })
                        .to_string()
                        .as_bytes(),
                )
                .await;
            }
            match super::fila_ouvir::enfileirar(&app, &titulo, &texto, url.as_deref()) {
                Ok(item) => {
                    escrever(
                        &mut s,
                        200,
                        "application/json",
                        serde_json::json!({ "id": item.id, "titulo": item.titulo })
                            .to_string()
                            .as_bytes(),
                    )
                    .await
                }
                Err(e) => {
                    escrever(
                        &mut s,
                        500,
                        "application/json",
                        serde_json::json!({ "erro": e }).to_string().as_bytes(),
                    )
                    .await
                }
            }
        }
        Resposta::Pareado { token, hash } => {
            let mut cfg = super::config(&app);
            cfg.token_hash = Some(hash);
            super::salvar_config(&app, cfg);
            escrever(
                &mut s,
                200,
                "application/json",
                serde_json::json!({ "token": token }).to_string().as_bytes(),
            )
            .await
        }
        Resposta::Falar {
            texto,
            voz,
            velocidade,
        } => {
            let cfg = super::config(&app);
            let voz = if voz.is_empty() { cfg.voz.clone() } else { voz };
            let lingua = super::lingua_do_texto(&app, &texto); //
            let frases = super::leitor::preparar(&texto, &super::dicionario(&cfg), lingua);
            let mut partes = Vec::new();
            for f in &frases {
                match st.motor.sintetizar(&app, f, &voz, velocidade, lingua).await {
                    Ok(w) => partes.push(w),
                    Err(e) => {
                        return escrever(
                            &mut s,
                            500,
                            "application/json",
                            serde_json::json!({ "erro": e }).to_string().as_bytes(),
                        )
                        .await
                    }
                }
            }
            match super::wav::juntar(&partes) {
                Ok(w) => escrever(&mut s, 200, "audio/wav", &w).await,
                Err(e) => {
                    escrever(
                        &mut s,
                        400,
                        "application/json",
                        serde_json::json!({ "erro": e }).to_string().as_bytes(),
                    )
                    .await
                }
            }
        }
    }
}

pub fn iniciar(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let l = match tokio::net::TcpListener::bind(("127.0.0.1", PORTA)).await {
            Ok(l) => l,
            Err(e) => return log::error!("API local: porta {PORTA} indisponível: {e}"),
        };
        let limite = std::sync::Arc::new(tokio::sync::Semaphore::new(8));
        loop {
            let Ok((s, _)) = l.accept().await else {
                continue;
            };
            let Ok(vaga) = limite.clone().try_acquire_owned() else {
                continue;
            }; // acima de 8 conexões: descarta
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                atender(app, s).await;
                drop(vaga);
            });
        }
    });
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pedido(metodo: &str, caminho: &str, extra: &[(&str, &str)], corpo: &str) -> Pedido {
        let mut cabecalhos: HashMap<String, String> = HashMap::new();
        cabecalhos.insert("host".into(), format!("127.0.0.1:{PORTA}"));
        for (k, v) in extra {
            cabecalhos.insert(k.to_string(), v.to_string());
        }
        Pedido {
            metodo: metodo.into(),
            caminho: caminho.into(),
            cabecalhos,
            corpo: corpo.as_bytes().to_vec(),
        }
    }

    fn status(r: &Resposta) -> u16 {
        match r {
            Resposta::Json(c, _) => *c,
            Resposta::Falar { .. } => 200,
            Resposta::Pareado { .. } => 200,
            Resposta::Resumir { .. } => 200,
            Resposta::Fila { .. } => 200,
        }
    }

    fn parear_ok(api: &ApiEstado) -> String {
        let c = api.novo_codigo();
        let r = api.tratar(
            &pedido(
                "POST",
                "/v1/parear",
                &[("origin", "chrome-extension://abc")],
                &format!(r#"{{"codigo":"{c}"}}"#),
            ),
            Instant::now(),
        );
        match r {
            Resposta::Pareado { token, .. } => token,
            o => panic!("esperava token: {o:?}"),
        }
    }

    fn bearer(t: &str) -> String {
        format!("Bearer {t}")
    }

    #[test]
    fn codigo_tem_seis_digitos() {
        let c = ApiEstado::default().novo_codigo();
        assert_eq!(c.len(), 6);
        assert!(c.bytes().all(|b| b.is_ascii_digit()));
    }

    #[test]
    fn parear_certo_devolve_token_e_so_guarda_o_hash() {
        let api = ApiEstado::default();
        let t = parear_ok(&api);
        assert_eq!(t.len(), 64);
        assert_ne!(api.token_hash.lock().unwrap().clone().unwrap(), t);
        assert!(api.pareado());
    }

    #[test]
    fn codigo_e_de_uso_unico() {
        let api = ApiEstado::default();
        let c = api.novo_codigo();
        let corpo = format!(r#"{{"codigo":"{c}"}}"#);
        let p = pedido("POST", "/v1/parear", &[], &corpo);
        assert_eq!(status(&api.tratar(&p, Instant::now())), 200);
        assert_eq!(status(&api.tratar(&p, Instant::now())), 403);
    }

    #[test]
    fn cinco_erros_queimam_o_codigo_ate_o_certo() {
        let api = ApiEstado::default();
        let c = api.novo_codigo();
        let errado = if c == "000000" { "111111" } else { "000000" };
        for _ in 0..5 {
            assert_eq!(
                status(&api.tratar(
                    &pedido(
                        "POST",
                        "/v1/parear",
                        &[],
                        &format!(r#"{{"codigo":"{errado}"}}"#)
                    ),
                    Instant::now()
                )),
                403
            );
        }
        let certo = pedido("POST", "/v1/parear", &[], &format!(r#"{{"codigo":"{c}"}}"#));
        assert_eq!(status(&api.tratar(&certo, Instant::now())), 403);
        assert!(!api.pareado());
    }

    #[test]
    fn codigo_vence_em_dois_minutos() {
        let api = ApiEstado::default();
        let c = api.novo_codigo();
        let p = pedido("POST", "/v1/parear", &[], &format!(r#"{{"codigo":"{c}"}}"#));
        assert_eq!(
            status(&api.tratar(&p, Instant::now() + Duration::from_secs(121))),
            403
        );
        assert!(!api.pareado());
    }

    #[test]
    fn sem_codigo_gerado_ninguem_pareia() {
        let api = ApiEstado::default();
        assert_eq!(
            status(&api.tratar(
                &pedido("POST", "/v1/parear", &[], r#"{"codigo":"000000"}"#),
                Instant::now()
            )),
            403
        );
    }

    #[test]
    fn host_errado_e_recusado_mesmo_na_saude() {
        let api = ApiEstado::default();
        for h in [
            "evil.com",
            "127.0.0.1:47826",
            "127.0.0.1",
            "localhost.evil.com:47825",
        ] {
            let mut p = pedido("GET", "/v1/saude", &[], "");
            p.cabecalhos.insert("host".into(), h.into());
            assert_eq!(status(&api.tratar(&p, Instant::now())), 403, "{h}");
        }
        let mut p = pedido("GET", "/v1/saude", &[], "");
        p.cabecalhos.remove("host");
        assert_eq!(status(&api.tratar(&p, Instant::now())), 403);
    }

    #[test]
    fn site_comum_nao_usa_nada() {
        let api = ApiEstado::default();
        let t = parear_ok(&api);
        for origem in [
            "https://exemplo.com",
            "http://127.0.0.1:47825",
            "null",
            "moz-extension://x",
        ] {
            let auth = bearer(&t);
            let falar = pedido(
                "POST",
                "/v1/audio/speech",
                &[("origin", origem), ("authorization", &auth)],
                r#"{"input":"oi"}"#,
            );
            assert_eq!(status(&api.tratar(&falar, Instant::now())), 403, "{origem}");
            let c = api.novo_codigo();
            let par = pedido(
                "POST",
                "/v1/parear",
                &[("origin", origem)],
                &format!(r#"{{"codigo":"{c}"}}"#),
            );
            assert_eq!(status(&api.tratar(&par, Instant::now())), 403, "{origem}");
        }
    }

    #[test]
    fn exige_token_nas_rotas_de_audio() {
        let api = ApiEstado::default();
        let t = parear_ok(&api);
        for (m, c) in [("GET", "/v1/audio/voices"), ("POST", "/v1/audio/speech")] {
            assert_eq!(
                status(&api.tratar(&pedido(m, c, &[], r#"{"input":"oi"}"#), Instant::now())),
                401
            );
            assert_eq!(
                status(&api.tratar(
                    &pedido(
                        m,
                        c,
                        &[("authorization", "Bearer errado")],
                        r#"{"input":"oi"}"#
                    ),
                    Instant::now()
                )),
                401
            );
            assert_eq!(
                status(&api.tratar(
                    &pedido(m, c, &[("authorization", &t)], r#"{"input":"oi"}"#),
                    Instant::now()
                )),
                401
            );
        }
        let auth = bearer(&t);
        let ok = pedido(
            "GET",
            "/v1/audio/voices",
            &[
                ("authorization", &auth),
                ("origin", "chrome-extension://abc"),
            ],
            "",
        );
        let Resposta::Json(200, j) = api.tratar(&ok, Instant::now()) else {
            panic!()
        };
        assert!(j.contains("\"F1\"") && j.contains("\"M1\""));
    }

    #[test]
    fn sem_pareamento_nenhum_token_vale() {
        let api = ApiEstado::default();
        let p = pedido(
            "GET",
            "/v1/audio/voices",
            &[("authorization", "Bearer ")],
            "",
        );
        assert_eq!(status(&api.tratar(&p, Instant::now())), 401);
    }

    // "Ouvir depois": /v1/fila tem as mesmas conferências da fala.
    #[test]
    fn fila_exige_token_e_host() {
        let api = ApiEstado::default();
        let t = parear_ok(&api);
        let corpo = r#"{"titulo":"Artigo","texto":"Um texto."}"#;
        assert_eq!(
            status(&api.tratar(&pedido("POST", "/v1/fila", &[], corpo), Instant::now())),
            401
        );
        let auth = bearer(&t);
        assert_eq!(
            status(&api.tratar(
                &pedido(
                    "POST",
                    "/v1/fila",
                    &[("authorization", &auth), ("origin", "https://exemplo.com")],
                    corpo
                ),
                Instant::now()
            )),
            403
        );
        let mut ruim = pedido("POST", "/v1/fila", &[("authorization", &auth)], corpo);
        ruim.cabecalhos
            .insert("host".into(), "evil.com:47825".into());
        assert_eq!(status(&api.tratar(&ruim, Instant::now())), 403);
    }

    #[test]
    fn fila_aceita_pedido_valido_e_recusa_o_ruim() {
        let api = ApiEstado::default();
        let t = parear_ok(&api);
        let auth = bearer(&t);
        let ok = pedido(
            "POST",
            "/v1/fila",
            &[
                ("authorization", &auth),
                ("origin", "chrome-extension://abc"),
            ],
            r#"{"titulo":"","texto":"  Um texto.  ","url":"https://exemplo.com/a"}"#,
        );
        assert_eq!(
            api.tratar(&ok, Instant::now()),
            Resposta::Fila {
                titulo: "Um texto.".into(),
                texto: "Um texto.".into(),
                url: Some("https://exemplo.com/a".into()),
            }
        );
        for corpo in [
            r#"{"titulo":"x","texto":"   "}"#,
            r#"{"titulo":"x"}"#,
            r#"{"texto":"x","url":"file:///etc/passwd"}"#,
            "não é json",
        ] {
            let p = pedido("POST", "/v1/fila", &[("authorization", &auth)], corpo);
            assert_eq!(status(&api.tratar(&p, Instant::now())), 400, "{corpo}");
        }
        let get = pedido("GET", "/v1/fila", &[("authorization", &auth)], "");
        assert_eq!(status(&api.tratar(&get, Instant::now())), 405);
    }

    #[test]
    fn limites_de_texto() {
        let api = ApiEstado::default();
        let t = parear_ok(&api);
        let auth = bearer(&t);
        let falar = |texto: &str| {
            let corpo =
                serde_json::json!({ "input": texto, "voice": "F1", "speed": 1.0 }).to_string();
            api.tratar(
                &pedido(
                    "POST",
                    "/v1/audio/speech",
                    &[("authorization", &auth)],
                    &corpo,
                ),
                Instant::now(),
            )
        };
        assert_eq!(status(&falar(&"a".repeat(2000))), 200);
        assert_eq!(status(&falar(&"a".repeat(2001))), 413);
        assert_eq!(status(&falar(&"ã".repeat(2000))), 200); // conta caracteres, não bytes
        assert_eq!(status(&falar("   ")), 400);
        let ruim = pedido(
            "POST",
            "/v1/audio/speech",
            &[("authorization", &auth)],
            "{nao json",
        );
        assert_eq!(status(&api.tratar(&ruim, Instant::now())), 400);
    }

    #[test]
    fn velocidade_fora_da_faixa_e_corrigida() {
        let api = ApiEstado::default();
        let t = parear_ok(&api);
        let auth = bearer(&t);
        let r = api.tratar(
            &pedido(
                "POST",
                "/v1/audio/speech",
                &[("authorization", &auth)],
                r#"{"input":"oi","speed":50}"#,
            ),
            Instant::now(),
        );
        assert!(matches!(r, Resposta::Falar { velocidade, .. } if velocidade == 2.0));
    }

    #[test]
    fn metodo_e_rota_errados_nao_tem_cors() {
        let api = ApiEstado::default();
        assert_eq!(
            status(&api.tratar(
                &pedido("OPTIONS", "/v1/audio/speech", &[], ""),
                Instant::now()
            )),
            405
        );
        assert_eq!(
            status(&api.tratar(&pedido("GET", "/v1/outra", &[], ""), Instant::now())),
            404
        );
    }

    #[test]
    fn cabecalho_repetido_e_mal_formado_sao_recusados() {
        assert!(analisar_cabecalho("GET / HTTP/1.1\r\nHost: a\r\nHost: b").is_err());
        assert!(analisar_cabecalho("GET /").is_err());
        assert!(analisar_cabecalho("GET / FTP/1.0").is_err());
        assert!(analisar_cabecalho("GET /x?y=1 HTTP/1.1\r\nHost: a")
            .map(|(_, c, _)| c == "/x")
            .unwrap());
    }

    #[test]
    fn desparear_invalida_o_token() {
        let api = ApiEstado::default();
        let t = parear_ok(&api);
        api.desparear();
        let auth = bearer(&t);
        assert_eq!(
            status(&api.tratar(
                &pedido("GET", "/v1/audio/voices", &[("authorization", &auth)], ""),
                Instant::now()
            )),
            401
        );
    }

    #[test]
    fn resumir_sem_token_e_401_mesmo_com_corpo_ruim() {
        let api = ApiEstado::default();
        let p = pedido("POST", "/v1/resumir", &[], "nao e json");
        assert_eq!(status(&api.tratar(&p, Instant::now())), 401);
    }

    #[test]
    fn resumir_com_token_devolve_o_texto_validado() {
        let api = ApiEstado::default();
        let t = parear_ok(&api);
        let auth = bearer(&t);
        let p = pedido(
            "POST",
            "/v1/resumir",
            &[("authorization", &auth)],
            r#"{"texto":"Olá, mundo."}"#,
        );
        assert_eq!(
            api.tratar(&p, Instant::now()),
            Resposta::Resumir {
                texto: "Olá, mundo.".into()
            }
        );
    }

    #[test]
    fn resumir_so_aceita_post() {
        let api = ApiEstado::default();
        let t = parear_ok(&api);
        let auth = bearer(&t);
        let p = pedido("GET", "/v1/resumir", &[("authorization", &auth)], "");
        assert_eq!(status(&api.tratar(&p, Instant::now())), 405);
    }

    #[test]
    fn validar_resumir_recusa_corpo_ruim() {
        assert!(matches!(
            validar_resumir(b"nao e json"),
            Err(Resposta::Json(400, _))
        ));
        assert!(matches!(
            validar_resumir(br#"{"outro":1}"#),
            Err(Resposta::Json(400, _))
        ));
        assert!(matches!(
            validar_resumir(br#"{"texto":"   "}"#),
            Err(Resposta::Json(400, _))
        ));
    }

    #[test]
    fn validar_resumir_limite_conta_caracteres_e_nao_bytes() {
        let no_limite = format!(r#"{{"texto":"{}"}}"#, "é".repeat(MAX_RESUMO_ENTRADA));
        assert!(validar_resumir(no_limite.as_bytes()).is_ok());
        let acima = format!(r#"{{"texto":"{}"}}"#, "é".repeat(MAX_RESUMO_ENTRADA + 1));
        assert!(matches!(
            validar_resumir(acima.as_bytes()),
            Err(Resposta::Json(413, _))
        ));
    }

    #[test]
    fn saude_informa_se_ha_ia() {
        let api = ApiEstado::default();
        let p = pedido("GET", "/v1/saude", &[], "");
        assert!(
            matches!(api.tratar(&p, Instant::now()), Resposta::Json(200, j) if j.contains(r#""ia":false"#))
        );
        api.definir_ia(true);
        assert!(
            matches!(api.tratar(&p, Instant::now()), Resposta::Json(200, j) if j.contains(r#""ia":true"#))
        );
    }
}
