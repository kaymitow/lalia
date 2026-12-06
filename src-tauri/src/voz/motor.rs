// motor de voz: audio.cpp `audiocpp_server` como processo separado em 127.0.0.1.
// Download sob demanda com URL, tamanho e SHA-256 fixos; sobe ao primeiro uso; fecha ocioso e ao sair.
use serde::Serialize;
use sha2::{Digest, Sha256};
use specta::Type;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub struct Pacote {
    pub arquivo: &'static str,
    pub url: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

// Medidos e conferidos em bancada própria. audio.cpp v0.9.7, Apache-2.0.
pub const MOTOR_CPU: Pacote = Pacote {
    arquivo: "audio-v0.9.7-bin-windows-x64-cpu-portable.zip",
    url: "https://github.com/0xShug0/audio.cpp/releases/download/v0.9.7/audio-v0.9.7-bin-windows-x64-cpu-portable.zip",
    bytes: 38_205_663,
    sha256: "d6eb194ad9e009d962ac0274825bb042e12d9db82976ca992d6c27cbc6bd078f",
};
pub const MOTOR_VULKAN: Pacote = Pacote {
    arquivo: "audio-v0.9.7-bin-windows-x64-vulkan-portable.zip",
    url: "https://github.com/0xShug0/audio.cpp/releases/download/v0.9.7/audio-v0.9.7-bin-windows-x64-vulkan-portable.zip",
    bytes: 55_515_226,
    sha256: "8adbafdc9156f6ed5b5e2d15c9e4ece773f5b21a532ff3e28f106b5e5222ae36",
};
// Supertonic 3 q8 de audio-cpp/audio.cpp-gguf, na revisão fixa.
pub const MODELO: Pacote = Pacote {
    arquivo: "supertonic-3-q8_0.gguf",
    url: "https://huggingface.co/audio-cpp/audio.cpp-gguf/resolve/6ce7ba8b319aa35d385a9481d69fc03de14ac72f/Supertonic-3-GGUF/supertonic-3-q8_0.gguf",
    bytes: 454_076_228,
    sha256: "9edd05cf92feab49c6b29721d14c86566459dca7f4a6eeb99306372cdce03697",
};

// Vozes prontas do Supertonic 3 (ids confirmados contra o motor). Todas vêm no mesmo
// download do modelo. Fonte única: a tela lê daqui por `voz_estado_motor`.
pub const VOZES: [(&str, &str); 10] = [
    ("F1", "Feminina 1"),
    ("F2", "Feminina 2"),
    ("F3", "Feminina 3"),
    ("F4", "Feminina 4"),
    ("F5", "Feminina 5"),
    ("M1", "Masculina 1"),
    ("M2", "Masculina 2"),
    ("M3", "Masculina 3"),
    ("M4", "Masculina 4"),
    ("M5", "Masculina 5"),
];

/// Id da voz se existir; id salvo que não existe (ex.: versão antiga) cai na primeira voz.
pub fn voz_valida(id: &str) -> &'static str {
    VOZES
        .iter()
        .find(|(v, _)| *v == id)
        .map(|(v, _)| *v)
        .unwrap_or(VOZES[0].0)
}

#[derive(Serialize, Clone, Type)]
pub struct VozInfo {
    pub id: String,
    pub nome: String,
}

#[derive(Serialize, Clone, Type)]
pub struct EstadoMotor {
    pub pasta: String,
    pub backend: String,
    pub plataforma_ok: bool,
    pub motor_ok: bool,
    pub modelo_ok: bool,
    pub rodando: bool,
    pub baixando: bool,
    pub vozes: Vec<VozInfo>,
}

#[derive(Serialize, Clone)]
struct Progresso {
    etapa: String,
    baixado: u64,
    total: u64,
    erro: Option<String>,
}

pub fn tem_vulkan() -> bool {
    cfg!(windows)
        && std::env::var_os("SystemRoot")
            .map(|r| Path::new(&r).join("System32").join("vulkan-1.dll").exists())
            .unwrap_or(false)
}

/// "auto" usa Vulkan se existir; "cpu" e "vulkan" forçam.
pub fn backend(escolha: &str) -> &'static str {
    match escolha {
        "cpu" => "cpu",
        "vulkan" => "vulkan",
        _ if tem_vulkan() => "vulkan",
        _ => "cpu",
    }
}

pub fn pasta(app: &AppHandle) -> PathBuf {
    match super::config(app).pasta.filter(|p| !p.trim().is_empty()) {
        Some(p) => PathBuf::from(p),
        None => crate::portable::app_data_dir(app)
            .unwrap_or_default()
            .join("voz"),
    }
}

fn exe(pasta: &Path, backend: &str) -> PathBuf {
    pasta.join("motor").join(backend).join(if cfg!(windows) {
        "audiocpp_server.exe"
    } else {
        "audiocpp_server"
    })
}

fn arquivo_modelo(pasta: &Path) -> PathBuf {
    pasta.join("modelos").join(MODELO.arquivo)
}

// ponytail: só o tamanho confere o que já está no disco; o SHA-256 é conferido no download.
fn modelo_ok(pasta: &Path) -> bool {
    std::fs::metadata(arquivo_modelo(pasta))
        .map(|m| m.len() == MODELO.bytes)
        .unwrap_or(false)
}

/// Porta livre em 127.0.0.1 (há uma janela curta até o motor abri-la; aceitável em loopback).
fn porta_livre() -> Result<u16, String> {
    let l = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    Ok(l.local_addr().map_err(|e| e.to_string())?.port())
}

struct Servidor {
    filho: tokio::process::Child,
    porta: u16,
}

pub struct Motor {
    servidor: tokio::sync::Mutex<Option<Servidor>>,
    /// Uma síntese por vez: leitor, API local e livros dividem o motor.
    sintese: tokio::sync::Mutex<()>,
    ultimo_uso: AtomicU64,
    inicio: Instant,
    baixando: AtomicBool,
    cancelar: AtomicBool,
    http: reqwest::Client,
}

impl Default for Motor {
    fn default() -> Self {
        Self {
            servidor: Default::default(),
            sintese: Default::default(),
            ultimo_uso: AtomicU64::new(0),
            inicio: Instant::now(),
            baixando: AtomicBool::new(false),
            cancelar: AtomicBool::new(false),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(600))
                .build()
                .unwrap_or_default(),
        }
    }
}

impl Motor {
    pub fn estado(&self, app: &AppHandle) -> EstadoMotor {
        let cfg = super::config(app);
        let b = backend(&cfg.backend);
        let p = pasta(app);
        EstadoMotor {
            pasta: p.display().to_string(),
            backend: b.into(),
            plataforma_ok: cfg!(all(windows, target_arch = "x86_64")),
            motor_ok: exe(&p, b).exists(),
            modelo_ok: modelo_ok(&p),
            rodando: self
                .servidor
                .try_lock()
                .map(|s| s.is_some())
                .unwrap_or(true),
            baixando: self.baixando.load(Ordering::SeqCst),
            vozes: VOZES
                .iter()
                .map(|(id, nome)| VozInfo {
                    id: (*id).into(),
                    nome: (*nome).into(),
                })
                .collect(),
        }
    }

    fn tocar_uso(&self) {
        self.ultimo_uso
            .store(self.inicio.elapsed().as_secs(), Ordering::SeqCst);
    }

    pub fn cancelar_download(&self) {
        self.cancelar.store(true, Ordering::SeqCst);
    }

    /// Baixa o que falta (motor e modelo), confere o SHA-256 e instala. Emite `voz-progresso`.
    pub async fn instalar(&self, app: &AppHandle) -> Result<(), String> {
        if self.baixando.swap(true, Ordering::SeqCst) {
            return Err("já está baixando".into());
        }
        self.cancelar.store(false, Ordering::SeqCst);
        let r = self.instalar_interno(app).await;
        self.baixando.store(false, Ordering::SeqCst);
        let _ = app.emit(
            "voz-progresso",
            Progresso {
                etapa: if r.is_ok() { "pronto" } else { "erro" }.into(),
                baixado: 0,
                total: 0,
                erro: r.clone().err(),
            },
        );
        r
    }

    async fn instalar_interno(&self, app: &AppHandle) -> Result<(), String> {
        if !cfg!(all(windows, target_arch = "x86_64")) {
            return Err("o pacote do motor só existe para Windows x64 nesta versão".into());
        }
        let p = pasta(app);
        let b = backend(&super::config(app).backend);
        if !exe(&p, b).exists() {
            let pacote = if b == "vulkan" {
                &MOTOR_VULKAN
            } else {
                &MOTOR_CPU
            };
            let zip = p.join("downloads").join(pacote.arquivo);
            self.baixar(app, pacote, &zip, "motor").await?;
            let destino = p.join("motor").join(b);
            let z = zip.clone();
            tokio::task::spawn_blocking(move || extrair(&z, &destino))
                .await
                .map_err(|e| e.to_string())??;
            let _ = std::fs::remove_file(&zip);
        }
        if !modelo_ok(&p) {
            self.baixar(app, &MODELO, &arquivo_modelo(&p), "modelo")
                .await?;
        }
        Ok(())
    }

    async fn baixar(
        &self,
        app: &AppHandle,
        pc: &Pacote,
        destino: &Path,
        etapa: &str,
    ) -> Result<(), String> {
        use futures_util::StreamExt;
        std::fs::create_dir_all(destino.parent().ok_or("caminho inválido")?)
            .map_err(|e| e.to_string())?;
        if destino.exists() {
            if sha256_arquivo(destino)? == pc.sha256 {
                return Ok(());
            }
            let _ = std::fs::remove_file(destino);
        }
        let parcial = destino.with_extension("parte");
        let mut feito = std::fs::metadata(&parcial)
            .map(|m| m.len())
            .unwrap_or(0)
            .min(pc.bytes);
        if feito < pc.bytes {
            let mut req = self.http.get(pc.url);
            if feito > 0 {
                req = req.header("Range", format!("bytes={feito}-"));
            }
            let resp = req
                .send()
                .await
                .map_err(|e| format!("falha de rede: {e}"))?;
            let status = resp.status();
            if feito > 0 && status.as_u16() != 206 {
                feito = 0; // o servidor ignorou o Range: recomeça
            }
            if !status.is_success() {
                return Err(format!("o servidor respondeu {status}"));
            }
            let mut arq = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .append(feito > 0)
                .truncate(feito == 0)
                .open(&parcial)
                .map_err(|e| e.to_string())?;
            let mut fluxo = resp.bytes_stream();
            let mut ultimo = Instant::now();
            while let Some(parte) = fluxo.next().await {
                if self.cancelar.load(Ordering::SeqCst) {
                    return Err("download cancelado (o que já veio fica para retomar)".into());
                }
                let parte = parte.map_err(|e| format!("falha de rede: {e}"))?;
                arq.write_all(&parte).map_err(|e| e.to_string())?;
                feito += parte.len() as u64;
                if ultimo.elapsed() > Duration::from_millis(250) {
                    ultimo = Instant::now();
                    let _ = app.emit(
                        "voz-progresso",
                        Progresso {
                            etapa: etapa.into(),
                            baixado: feito,
                            total: pc.bytes,
                            erro: None,
                        },
                    );
                }
            }
            arq.flush().map_err(|e| e.to_string())?;
        }
        let _ = app.emit(
            "voz-progresso",
            Progresso {
                etapa: "conferindo".into(),
                baixado: pc.bytes,
                total: pc.bytes,
                erro: None,
            },
        );
        let tamanho = std::fs::metadata(&parcial).map(|m| m.len()).unwrap_or(0);
        let hash = if tamanho == pc.bytes {
            sha256_arquivo(&parcial)?
        } else {
            String::new()
        };
        if hash != pc.sha256 {
            let _ = std::fs::remove_file(&parcial);
            return Err(format!(
                "{}: tamanho ou SHA-256 não conferem; apaguei o arquivo, tente de novo",
                pc.arquivo
            ));
        }
        std::fs::rename(&parcial, destino).map_err(|e| e.to_string())
    }

    /// Sobe o servidor se preciso e devolve a porta.
    async fn garantir(&self, app: &AppHandle) -> Result<u16, String> {
        let mut guarda = self.servidor.lock().await;
        if let Some(s) = guarda.as_mut() {
            if matches!(s.filho.try_wait(), Ok(None)) {
                return Ok(s.porta);
            }
            *guarda = None;
        }
        let p = pasta(app);
        let b = backend(&super::config(app).backend);
        let (binario, modelo) = (exe(&p, b), arquivo_modelo(&p));
        if !binario.exists() || !modelo_ok(&p) {
            return Err("a voz ainda não foi baixada; use Baixar voz na tela Leitor e voz".into());
        }
        let porta = porta_livre()?;
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .min(6);
        let cfg = serde_json::json!({
            "host": "127.0.0.1", "port": porta, "backend": b, "device": 0, "threads": threads,
            "lazy_load": true, "max_loaded_models": 1, "ui": false,
            "models": [{"id": "supertonic", "family": "supertonic", "path": modelo.to_string_lossy().replace('\\', "/"), "task": "tts", "mode": "offline"}]
        });
        let arq_cfg = p.join("servidor.json");
        std::fs::write(&arq_cfg, cfg.to_string()).map_err(|e| e.to_string())?;
        let log = std::fs::File::create(p.join("servidor.log")).map_err(|e| e.to_string())?;
        let mut cmd = tokio::process::Command::new(&binario);
        cmd.arg("--config")
            .arg(&arq_cfg)
            .current_dir(binario.parent().unwrap_or(&p));
        cmd.stdin(Stdio::null())
            .stdout(Stdio::from(log.try_clone().map_err(|e| e.to_string())?))
            .stderr(Stdio::from(log));
        cmd.kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let filho = cmd
            .spawn()
            .map_err(|e| format!("não consegui iniciar o motor: {e}"))?;
        #[cfg(windows)]
        if let Some(h) = filho.raw_handle() {
            prender_ao_app(h);
        }
        *guarda = Some(Servidor { filho, porta });
        let url = format!("http://127.0.0.1:{porta}/health");
        for _ in 0..360 {
            if self
                .http
                .get(&url)
                .timeout(Duration::from_secs(2))
                .send()
                .await
                .map(|r| r.status().is_success())
                .unwrap_or(false)
            {
                self.tocar_uso();
                return Ok(porta);
            }
            if let Some(s) = guarda.as_mut() {
                if let Ok(Some(st)) = s.filho.try_wait() {
                    *guarda = None;
                    return Err(format!(
                        "o motor fechou ao iniciar ({st}); veja servidor.log em {}",
                        p.display()
                    ));
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        *guarda = None;
        Err("o motor não respondeu em 90 s".into())
    }

    /// Texto -> WAV. Velocidade 0,5 a 2 vai para o motor (sem mudar o tom).
    pub async fn sintetizar(
        &self,
        app: &AppHandle,
        texto: &str,
        voz: &str,
        velocidade: f32,
        lingua: lalia_core::Lingua,
    ) -> Result<Vec<u8>, String> {
        let _vez = self.sintese.lock().await;
        let porta = self.garantir(app).await?;
        let voz = voz_valida(voz);
        let corpo = serde_json::json!({
            "model": "supertonic", "input": texto, "voice": voz, "language": lingua.codigo(),
            "speed": velocidade.clamp(0.5, 2.0), "response_format": "wav"
        });
        let r = self
            .http
            .post(format!("http://127.0.0.1:{porta}/v1/audio/speech"))
            .json(&corpo)
            .send()
            .await;
        self.tocar_uso();
        match r {
            Ok(r) if r.status().is_success() => r
                .bytes()
                .await
                .map(|b| b.to_vec())
                .map_err(|e| e.to_string()),
            Ok(r) => Err(format!("o motor respondeu {}", r.status())),
            Err(e) => {
                self.encerrar().await; // pode ter morrido: o próximo pedido sobe de novo
                Err(format!("o motor não respondeu: {e}"))
            }
        }
    }

    pub async fn encerrar(&self) {
        if let Some(mut s) = self.servidor.lock().await.take() {
            let _ = s.filho.kill().await;
        }
    }

    /// Para o exit do app: não espera ninguém.
    pub fn encerrar_agora(&self) {
        if let Ok(mut g) = self.servidor.try_lock() {
            if let Some(s) = g.as_mut() {
                let _ = s.filho.start_kill();
            }
        }
    }

    /// Sobe o motor antes do primeiro pedido. Não avisa se falhar: a primeira
    /// frase mostra o erro.
    pub async fn aquecer(&self, app: &AppHandle) {
        if self.garantir(app).await.is_ok() {
            self.tocar_uso();
        }
    }

    /// Fecha o motor depois de `ociosidade_min` minutos sem uso (0 desliga a regra).
    pub fn vigiar_ociosidade(app: AppHandle) {
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(30)).await;
                let Some(estado) = app.try_state::<std::sync::Arc<super::VozState>>() else {
                    continue;
                };
                let m = &estado.motor;
                let min = super::config(&app).ociosidade_min as u64;
                let parado = m
                    .inicio
                    .elapsed()
                    .as_secs()
                    .saturating_sub(m.ultimo_uso.load(Ordering::SeqCst));
                // numa sessão da Lia o motor fica quente.
                if min > 0 && parado >= min * 60 && !crate::conversa::sessao_ativa() {
                    // segura a vez da síntese enquanto fecha: uma frase que começasse agora
                    // acharia o motor morto no meio do pedido
                    if let Ok(_vez) = m.sintese.try_lock() {
                        m.encerrar().await;
                    }
                }
            }
        });
    }
}

/// Windows: o motor entra num job que morre junto com o app, mesmo que o app seja encerrado à força.
#[cfg(windows)]
fn prender_ao_app(processo: std::os::windows::io::RawHandle) {
    use std::sync::OnceLock;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::*;
    static JOB: OnceLock<isize> = OnceLock::new();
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

fn sha256_arquivo(p: &Path) -> Result<String, String> {
    let mut f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn extrair(zip: &Path, destino: &Path) -> Result<(), String> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(zip).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    std::fs::create_dir_all(destino).map_err(|e| e.to_string())?;
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = e.enclosed_name() else {
            continue;
        }; // recusa ../ e caminhos absolutos
        let alvo = destino.join(rel);
        if e.is_dir() {
            std::fs::create_dir_all(&alvo).map_err(|e| e.to_string())?;
        } else {
            if let Some(pai) = alvo.parent() {
                std::fs::create_dir_all(pai).map_err(|e| e.to_string())?;
            }
            std::io::copy(
                &mut e,
                &mut std::fs::File::create(&alvo).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn vozes_do_supertonic_e_fallback() {
        let ids: Vec<&str> = VOZES.iter().map(|(id, _)| *id).collect();
        assert_eq!(
            ids,
            ["F1", "F2", "F3", "F4", "F5", "M1", "M2", "M3", "M4", "M5"]
        );
        // Vozes salvas antes (F1/M1) continuam válidas; id desconhecido cai em F1.
        assert_eq!(voz_valida("M1"), "M1");
        assert_eq!(voz_valida("M5"), "M5");
        assert_eq!(voz_valida("X9"), "F1");
        assert_eq!(voz_valida(""), "F1");
        assert_eq!(voz_valida("f1"), "F1");
    }

    #[test]
    fn manifesto_tem_hashes_validos() {
        for p in [&MOTOR_CPU, &MOTOR_VULKAN, &MODELO] {
            assert_eq!(p.sha256.len(), 64);
            assert!(p.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(p.url.starts_with("https://"));
            assert!(p.bytes > 1_000_000);
        }
        assert!(MODELO
            .url
            .contains("6ce7ba8b319aa35d385a9481d69fc03de14ac72f"));
    }

    #[test]
    fn backend_forcado_e_respeitado() {
        assert_eq!(backend("cpu"), "cpu");
        assert_eq!(backend("vulkan"), "vulkan");
    }

    #[test]
    fn sha256_confere() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a");
        std::fs::write(&f, b"abc").unwrap();
        assert_eq!(
            sha256_arquivo(&f).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn zip_com_caminho_malicioso_nao_escapa() {
        let d = tempfile::tempdir().unwrap();
        let zp = d.path().join("m.zip");
        {
            let mut w = zip::ZipWriter::new(std::fs::File::create(&zp).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            w.start_file("../fora.txt", o).unwrap();
            w.write_all(b"x").unwrap();
            w.start_file("ok.txt", o).unwrap();
            w.write_all(b"y").unwrap();
            w.finish().unwrap();
        }
        let dest = d.path().join("dest");
        extrair(&zp, &dest).unwrap();
        assert!(dest.join("ok.txt").exists());
        assert!(!d.path().join("fora.txt").exists());
    }
}
