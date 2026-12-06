//! Sobe o `llama-server` da IA da Lalia sob demanda, só em 127.0.0.1, com porta e chave novas a cada subida.
//! Fecha depois de `OCIOSO` sem uso e junto com o app (job object no Windows).
// ponytail: um servidor por vez, com um modelo. Trocar de modelo reinicia o servidor.
// ponytail: porta livre e chave são sorteadas a cada subida; a chave só protege contra outros
// programas e páginas no mesmo PC, não é segredo forte.

use super::config::DitadoConfig;
use super::ia_local::{self, OCIOSO};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Contexto por pedido. Receitas longas cabem; a RAM do modelo maior é a conta que pesa.
const CONTEXTO: &str = "8192";

pub struct Conexao {
    pub url: String,
    pub chave: String,
}

struct Servidor {
    filho: tokio::process::Child,
    porta: u16,
    chave: String,
    modelo: String,
    ultimo: Instant,
}

fn servidor() -> &'static tokio::sync::Mutex<Option<Servidor>> {
    static S: OnceLock<tokio::sync::Mutex<Option<Servidor>>> = OnceLock::new();
    S.get_or_init(|| tokio::sync::Mutex::new(None))
}

/// Uma vez por processo: fecha o servidor quando ocioso.
static VIGIA: OnceLock<()> = OnceLock::new();

/// Argumentos do `llama-server`. Sem thinking (o Qwen pensa por padrão e estoura o prazo de 60 s),
/// sem interface web, uma vez um slot só, e chave para qualquer cliente local.
pub fn argumentos(
    modelo: &Path,
    porta: u16,
    backend: &str,
    chave: &str,
    alias: &str,
) -> Vec<String> {
    let camadas_gpu = if backend == "vulkan" { "99" } else { "0" };
    vec![
        "-m".into(),
        modelo.to_string_lossy().into_owned(),
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        porta.to_string(),
        "-c".into(),
        CONTEXTO.into(),
        "-ngl".into(),
        camadas_gpu.into(),
        "-np".into(),
        "1".into(),
        "--alias".into(),
        alias.into(),
        "--reasoning".into(),
        "off".into(),
        "--no-webui".into(),
        "--api-key".into(),
        chave.into(),
    ]
}

/// Endereço e chave para um pedido. Sobe o servidor se ainda não estiver de pé.
pub async fn conexao(cfg: &DitadoConfig) -> Result<Conexao, String> {
    let alias = cfg.ia_local_modelo.trim();
    let m = ia_local::modelo(alias).ok_or("escolha um modelo da IA da Lalia")?;
    if cfg.ia_local_pasta.trim().is_empty() {
        return Err("escolha a IA da Lalia em Limpeza e IA".into());
    }
    let pasta = PathBuf::from(cfg.ia_local_pasta.trim());
    let b = ia_local::backend();
    let exe = ia_local::exe(&pasta, b);
    if !exe.exists() || !ia_local::modelo_ok(&pasta, m) {
        return Err("a IA da Lalia ainda não foi baixada: use Baixar em Limpeza e IA".into());
    }
    VIGIA.get_or_init(|| {
        tauri::async_runtime::spawn(vigiar());
    });

    let mut g = servidor().lock().await;
    if let Some(s) = g.as_mut() {
        if s.modelo == m.id && matches!(s.filho.try_wait(), Ok(None)) {
            s.ultimo = Instant::now();
            return Ok(Conexao {
                url: format!("http://127.0.0.1:{}/v1", s.porta),
                chave: s.chave.clone(),
            });
        }
    }
    if let Some(mut velho) = g.take() {
        let _ = velho.filho.kill().await;
    }

    let porta = porta_livre()?;
    let chave = chave_nova()?;
    let log_caminho = pasta.join("servidor.log");
    let log = std::fs::File::create(&log_caminho).map_err(|e| e.to_string())?;
    let mut cmd = tokio::process::Command::new(&exe);
    cmd.args(argumentos(
        &ia_local::arquivo_modelo(&pasta, m),
        porta,
        b,
        &chave,
        m.id,
    ))
    .current_dir(exe.parent().unwrap_or(&pasta))
    .stdin(Stdio::null())
    .stdout(Stdio::from(log.try_clone().map_err(|e| e.to_string())?))
    .stderr(Stdio::from(log))
    .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let filho = cmd
        .spawn()
        .map_err(|e| format!("não consegui iniciar a IA da Lalia: {e}"))?;
    #[cfg(windows)]
    if let Some(h) = filho.raw_handle() {
        prender_ao_app(h);
    }
    *g = Some(Servidor {
        filho,
        porta,
        chave: chave.clone(),
        modelo: m.id.into(),
        ultimo: Instant::now(),
    });

    // Carregar o modelo leva o tempo que for; o prazo de 60 s da IA começa depois daqui.
    let saude = format!("http://127.0.0.1:{porta}/health");
    let http = reqwest::Client::new();
    for _ in 0..480 {
        let pronto = http
            .get(&saude)
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .map(|r| r.status().is_success())
            .unwrap_or(false);
        if pronto {
            return Ok(Conexao {
                url: format!("http://127.0.0.1:{porta}/v1"),
                chave,
            });
        }
        let caiu = match g.as_mut() {
            Some(s) => matches!(s.filho.try_wait(), Ok(Some(_))),
            None => true,
        };
        if caiu {
            *g = None;
            return Err(format!(
                "a IA da Lalia fechou ao iniciar; veja {}",
                log_caminho.display()
            ));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    if let Some(mut s) = g.take() {
        let _ = s.filho.kill().await;
    }
    Err("a IA da Lalia não respondeu em 4 minutos".into())
}

/// Fecha o servidor agora (antes de apagar um modelo, por exemplo).
pub async fn encerrar() {
    if let Some(mut s) = servidor().lock().await.take() {
        let _ = s.filho.kill().await;
    }
}

/// Se o servidor está de pé. Não espera: quem tem a trava (um pedido em curso) conta como de pé.
pub fn rodando() -> bool {
    servidor().try_lock().map(|g| g.is_some()).unwrap_or(true)
}

async fn vigiar() {
    loop {
        tokio::time::sleep(Duration::from_secs(30)).await;
        let mut g = servidor().lock().await;
        // numa sessão da Lia a IA fica quente.
        if g.as_ref().is_some_and(|s| s.ultimo.elapsed() > OCIOSO)
            && !crate::conversa::sessao_ativa()
        {
            if let Some(mut s) = g.take() {
                let _ = s.filho.kill().await;
            }
        }
    }
}

fn porta_livre() -> Result<u16, String> {
    let l = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    Ok(l.local_addr().map_err(|e| e.to_string())?.port())
}

/// 128 bits do gerador do sistema operacional.
fn chave_nova() -> Result<String, String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| e.to_string())?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Windows: o servidor entra num job que morre junto com o app, mesmo que o app seja encerrado à força.
#[cfg(windows)]
fn prender_ao_app(processo: std::os::windows::io::RawHandle) {
    use std::sync::OnceLock as Trava;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::*;
    static JOB: Trava<isize> = Trava::new();
    let job = *JOB.get_or_init(|| unsafe {
        let Ok(j) = CreateJobObjectW(None, None) else {
            return 0;
        };
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let _ = SetInformationJobObject(
            j,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        j.0 as isize
    });
    if job != 0 {
        unsafe {
            let _ = AssignProcessToJobObject(HANDLE(job as *mut _), HANDLE(processo as *mut _));
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn argumentos_levam_porta_loopback_e_gpu_certa() {
        let m = Path::new("D:/x/modelos/a.gguf");
        let v = argumentos(m, 45123, "vulkan", "abc", "qwen3.5-4b");
        let par = |k: &str| v.iter().position(|x| x == k).map(|i| v[i + 1].clone());
        assert_eq!(par("--host").as_deref(), Some("127.0.0.1"));
        assert_eq!(par("--port").as_deref(), Some("45123"));
        assert_eq!(par("-ngl").as_deref(), Some("99"));
        assert_eq!(par("--api-key").as_deref(), Some("abc"));
        assert_eq!(par("--alias").as_deref(), Some("qwen3.5-4b"));
        assert_eq!(par("--reasoning").as_deref(), Some("off"));
        assert!(v.iter().any(|x| x == "--no-webui"));
        let cpu = argumentos(m, 1, "cpu", "k", "x");
        let i = cpu.iter().position(|x| x == "-ngl").unwrap();
        assert_eq!(cpu[i + 1], "0");
    }

    #[test]
    fn porta_e_chave_sao_validas() {
        assert!(porta_livre().unwrap() > 0);
        let c = chave_nova().unwrap();
        assert_eq!(c.len(), 32);
        assert!(c.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(c, chave_nova().unwrap());
    }
}
