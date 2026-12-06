//! OCR do Windows (`Windows.Media.Ocr`) para imagem, PDF (`Windows.Data.Pdf` desenha cada página) e
//! pixels soltos (foto de janela). Tudo offline, sem pacote novo. As chamadas esperam o WinRT com
//! `.get()`, então só vão numa thread de trabalho (`spawn_blocking`), nunca na da interface.
//! Nunca põe o texto lido no log: só tamanhos e tempos.
use lalia_core::Lingua;

/// Largura a que cada página de PDF é desenhada: boa leitura sem pesar.
pub const LARGURA_PDF: u32 = 2_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Erro {
    /// O Windows não tem reconhecimento de texto instalado para nenhum idioma útil.
    SemMotor,
    /// Não é uma imagem que o Windows abra.
    Ilegivel,
    /// PDF com senha.
    PdfProtegido,
    /// PDF quebrado ou que o Windows não abre.
    PdfQuebrado,
    /// Qualquer outra falha do sistema (o detalhe vai só ao log).
    Sistema(String),
}

/// Páginas lidas de um PDF: o texto de cada uma e quantas o arquivo tem.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PdfLido {
    pub paginas: Vec<String>,
    pub total: u32,
}

/// Monta um arquivo BMP a partir de um DIB da área de transferência (`CF_DIB`: cabeçalho + pixels).
/// `None`: não parece um DIB.
pub fn bmp_de_dib(dib: &[u8]) -> Option<Vec<u8>> {
    let u32_em =
        |i: usize| -> Option<u32> { Some(u32::from_le_bytes(dib.get(i..i + 4)?.try_into().ok()?)) };
    let tam = u32_em(0)? as usize;
    // BITMAPINFOHEADER (40) até BITMAPV5HEADER (124); CORE (12) não vale a pena.
    if !(40..=124).contains(&tam) {
        return None;
    }
    let bits = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let compressao = u32_em(16)?;
    let cores = u32_em(32)? as usize;
    let paleta = if bits <= 8 {
        4 * if cores == 0 { 1usize << bits } else { cores }
    } else {
        4 * cores
    };
    // BI_BITFIELDS com cabeçalho de 40 bytes traz 3 máscaras logo depois.
    let mascaras = if compressao == 3 && tam == 40 { 12 } else { 0 };
    let offset = 14 + tam + mascaras + paleta;
    if offset > 14 + dib.len() {
        return None;
    }
    let mut bmp = Vec::with_capacity(14 + dib.len());
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&((14 + dib.len()) as u32).to_le_bytes());
    bmp.extend_from_slice(&[0; 4]);
    bmp.extend_from_slice(&(offset as u32).to_le_bytes());
    bmp.extend_from_slice(dib);
    Some(bmp)
}

/// O texto de uma imagem (png, jpg, bmp, gif, tiff...).
pub fn imagem(bytes: &[u8], lingua: Lingua) -> Result<String, Erro> {
    plataforma::imagem(bytes, lingua)
}

/// O texto de uma foto de pixels BGRA (`largura * altura * 4` bytes, de cima para baixo).
pub fn pixels(largura: u32, altura: u32, bgra: &[u8], lingua: Lingua) -> Result<String, Erro> {
    if largura == 0 || altura == 0 || bgra.len() != largura as usize * altura as usize * 4 {
        return Err(Erro::Ilegivel);
    }
    // Vira um BMP de cima para baixo: o caminho da imagem já reduz o que passa do limite do motor.
    let mut dib = Vec::with_capacity(40 + bgra.len());
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&(largura as i32).to_le_bytes());
    dib.extend_from_slice(&(-(altura as i32)).to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    dib.extend_from_slice(&[0; 24]);
    dib.extend_from_slice(bgra);
    imagem(&bmp_de_dib(&dib).ok_or(Erro::Ilegivel)?, lingua)
}

/// O texto de um PDF, página por página, até `max_paginas`. `progresso(feitas, a_ler)` roda a cada
/// página pronta.
pub fn pdf(
    bytes: &[u8],
    max_paginas: u32,
    lingua: Lingua,
    progresso: impl FnMut(u32, u32),
) -> Result<PdfLido, Erro> {
    plataforma::pdf(bytes, max_paginas, lingua, progresso)
}

#[cfg(target_os = "windows")]
mod plataforma {
    use super::{Erro, PdfLido, LARGURA_PDF};
    use lalia_core::Lingua;
    use std::time::Instant;
    use windows::core::{Interface, HSTRING};
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat,
        BitmapTransform, ColorManagementMode, ExifOrientationMode, SoftwareBitmap,
    };
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::{DataWriter, IRandomAccessStream, InMemoryRandomAccessStream};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    /// COM em MTA na thread de trabalho (o `.get()` do WinRT não pode esperar numa thread de
    /// interface).
    fn com<R>(f: impl FnOnce() -> R) -> R {
        unsafe {
            let iniciou = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let r = f();
            if iniciou {
                CoUninitialize();
            }
            r
        }
    }

    fn sistema(e: windows::core::Error) -> Erro {
        log::warn!("ocr: {e}");
        Erro::Sistema(format!("{:#x}", e.code().0))
    }

    /// O motor: os idiomas do perfil do Windows; se nenhum, o do app.
    fn motor(lingua: Lingua) -> Result<OcrEngine, Erro> {
        if let Ok(m) = OcrEngine::TryCreateFromUserProfileLanguages() {
            return Ok(m);
        }
        let tag = match lingua {
            Lingua::Pt => "pt-BR",
            Lingua::En => "en-US",
        };
        Language::CreateLanguage(&HSTRING::from(tag))
            .and_then(|l| OcrEngine::TryCreateFromLanguage(&l))
            .map_err(|_| {
                log::warn!("ocr: no engine for {tag}; installed: {:?}", idiomas());
                Erro::SemMotor
            })
    }

    fn fluxo(bytes: &[u8]) -> windows::core::Result<IRandomAccessStream> {
        let s = InMemoryRandomAccessStream::new()?;
        let w = DataWriter::CreateDataWriter(&s.GetOutputStreamAt(0)?)?;
        w.WriteBytes(bytes)?;
        w.StoreAsync()?.get()?;
        w.FlushAsync()?.get()?;
        let s: IRandomAccessStream = s.cast()?;
        s.Seek(0)?;
        Ok(s)
    }

    fn reconhecer(m: &OcrEngine, b: &SoftwareBitmap) -> Result<String, Erro> {
        let t = m
            .RecognizeAsync(b)
            .and_then(|o| o.get())
            .and_then(|r| r.Text())
            .map_err(sistema)?;
        Ok(t.to_string())
    }

    /// Decodifica a imagem do fluxo, reduzindo o que passa do limite do motor.
    fn bitmap(fluxo: &IRandomAccessStream, max: u32) -> Result<SoftwareBitmap, Erro> {
        let dec = BitmapDecoder::CreateAsync(fluxo)
            .and_then(|o| o.get())
            .map_err(|_| Erro::Ilegivel)?;
        let (mut l, mut a) = (
            dec.PixelWidth().map_err(sistema)?,
            dec.PixelHeight().map_err(sistema)?,
        );
        let maior = l.max(a).max(1);
        if maior > max {
            l = (l as u64 * max as u64 / maior as u64).max(1) as u32;
            a = (a as u64 * max as u64 / maior as u64).max(1) as u32;
        }
        let t = BitmapTransform::new().map_err(sistema)?;
        t.SetScaledWidth(l).map_err(sistema)?;
        t.SetScaledHeight(a).map_err(sistema)?;
        t.SetInterpolationMode(BitmapInterpolationMode::Fant)
            .map_err(sistema)?;
        dec.GetSoftwareBitmapTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &t,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .and_then(|o| o.get())
        .map_err(|_| Erro::Ilegivel)
    }

    pub fn imagem(bytes: &[u8], lingua: Lingua) -> Result<String, Erro> {
        let t0 = Instant::now();
        let r = com(|| {
            let m = motor(lingua)?;
            let f = fluxo(bytes).map_err(sistema)?;
            let b = bitmap(&f, OcrEngine::MaxImageDimension().unwrap_or(2_600))?;
            reconhecer(&m, &b)
        });
        log::info!(
            "ocr: image {} bytes in {} ms",
            bytes.len(),
            t0.elapsed().as_millis()
        );
        r
    }

    pub fn pdf(
        bytes: &[u8],
        max_paginas: u32,
        lingua: Lingua,
        mut progresso: impl FnMut(u32, u32),
    ) -> Result<PdfLido, Erro> {
        let t0 = Instant::now();
        let r = com(|| {
            let m = motor(lingua)?;
            let f = fluxo(bytes).map_err(sistema)?;
            let doc = PdfDocument::LoadFromStreamAsync(&f)
                .and_then(|o| o.get())
                .map_err(|e| {
                    // E_ACCESSDENIED: o PDF pede senha.
                    if e.code().0 as u32 == 0x8007_0005 {
                        Erro::PdfProtegido
                    } else {
                        Erro::PdfQuebrado
                    }
                })?;
            if doc.IsPasswordProtected().unwrap_or(false) {
                return Err(Erro::PdfProtegido);
            }
            let total = doc.PageCount().map_err(|_| Erro::PdfQuebrado)?;
            let a_ler = total.min(max_paginas);
            let max = OcrEngine::MaxImageDimension().unwrap_or(2_600);
            let mut paginas = Vec::new();
            for i in 0..a_ler {
                let pagina = doc.GetPage(i).map_err(|_| Erro::PdfQuebrado)?;
                let opcoes = PdfPageRenderOptions::new().map_err(sistema)?;
                opcoes.SetDestinationWidth(LARGURA_PDF).map_err(sistema)?;
                let saida: IRandomAccessStream = InMemoryRandomAccessStream::new()
                    .and_then(|s| s.cast())
                    .map_err(sistema)?;
                pagina
                    .RenderWithOptionsToStreamAsync(&saida, &opcoes)
                    .and_then(|o| o.get())
                    .map_err(|_| Erro::PdfQuebrado)?;
                saida.Seek(0).map_err(sistema)?;
                let b = bitmap(&saida, max)?;
                paginas.push(reconhecer(&m, &b)?);
                progresso(i + 1, a_ler);
            }
            Ok(PdfLido { paginas, total })
        });
        log::info!(
            "ocr: pdf {} bytes, {} pages in {} ms",
            bytes.len(),
            r.as_ref().map(|p| p.paginas.len()).unwrap_or(0),
            t0.elapsed().as_millis()
        );
        r
    }

    /// As etiquetas dos idiomas de OCR instalados ("pt-BR", "en-US"...).
    pub fn idiomas() -> Vec<String> {
        OcrEngine::AvailableRecognizerLanguages()
            .map(|v| {
                v.into_iter()
                    .filter_map(|l| l.LanguageTag().ok())
                    .map(|t| t.to_string())
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(not(target_os = "windows"))]
mod plataforma {
    use super::{Erro, PdfLido};
    use lalia_core::Lingua;

    pub fn imagem(_: &[u8], _: Lingua) -> Result<String, Erro> {
        Err(Erro::SemMotor)
    }
    pub fn pdf(_: &[u8], _: u32, _: Lingua, _: impl FnMut(u32, u32)) -> Result<PdfLido, Erro> {
        Err(Erro::SemMotor)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// DIB 2x1 de 24 bits (cabeçalho de 40 bytes + 2 pixels com preenchimento de linha).
    fn dib_pequeno() -> Vec<u8> {
        let mut d = Vec::new();
        d.extend_from_slice(&40u32.to_le_bytes());
        d.extend_from_slice(&2i32.to_le_bytes());
        d.extend_from_slice(&1i32.to_le_bytes());
        d.extend_from_slice(&1u16.to_le_bytes());
        d.extend_from_slice(&24u16.to_le_bytes());
        d.extend_from_slice(&[0; 24]);
        d.extend_from_slice(&[255, 0, 0, 0, 255, 0, 0, 0]);
        d
    }

    #[test]
    fn bmp_de_dib_poe_o_cabecalho_de_arquivo() {
        let dib = dib_pequeno();
        let bmp = bmp_de_dib(&dib).unwrap();
        assert_eq!(&bmp[..2], b"BM");
        assert_eq!(bmp.len(), dib.len() + 14);
        // Os pixels começam logo depois dos 40 bytes do cabeçalho.
        assert_eq!(u32::from_le_bytes(bmp[10..14].try_into().unwrap()), 54);
        // Com máscaras BI_BITFIELDS (cabeçalho 40), o deslocamento sobe 12.
        let mut d = dib_pequeno();
        d[16..20].copy_from_slice(&3u32.to_le_bytes());
        d.splice(40..40, [0u8; 12]);
        let bmp = bmp_de_dib(&d).unwrap();
        assert_eq!(u32::from_le_bytes(bmp[10..14].try_into().unwrap()), 66);
    }

    #[test]
    fn bmp_de_dib_recusa_lixo() {
        assert_eq!(bmp_de_dib(&[]), None);
        assert_eq!(bmp_de_dib(b"nao sou um dib"), None);
        let mut curto = dib_pequeno();
        curto.truncate(30);
        assert_eq!(bmp_de_dib(&curto), None);
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn sem_windows_devolve_erro() {
        assert_eq!(imagem(b"x", Lingua::Pt), Err(Erro::SemMotor));
    }
}

/// Ponta a ponta no Windows: texto conhecido desenhado pelo GDI e um PDF mínimo escrito à mão.
/// Sem idioma de OCR no PC, o teste avisa e passa sem conferir.
#[cfg(all(test, target_os = "windows"))]
mod testes_windows {
    use super::*;
    use windows::core::w;
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject,
        SelectObject, SetBkMode, SetTextColor, TextOutW, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        DIB_RGB_COLORS, FF_DONTCARE, FW_NORMAL, HGDIOBJ, TRANSPARENT, WHITENESS,
    };

    const LARGURA: i32 = 900;
    const ALTURA: i32 = 160;

    /// Pixels BGRA (de cima para baixo) com `texto` em preto sobre branco.
    fn desenhar(texto: &str) -> Vec<u8> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: LARGURA,
                    biHeight: -ALTURA,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut dados = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut dados, None, 0)
                .expect("DIB");
            let antigo = SelectObject(dc, bmp.into());
            let _ = BitBlt(dc, 0, 0, LARGURA, ALTURA, None, 0, 0, WHITENESS);
            let fonte = CreateFontW(
                72,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                Default::default(),
                Default::default(),
                Default::default(),
                Default::default(),
                FF_DONTCARE.0 as u32,
                w!("Arial"),
            );
            let velha = SelectObject(dc, fonte.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, windows::Win32::Foundation::COLORREF(0));
            let t: Vec<u16> = texto.encode_utf16().collect();
            let _ = TextOutW(dc, 20, 30, &t);
            let mut v =
                std::slice::from_raw_parts(dados as *const u8, (LARGURA * ALTURA * 4) as usize)
                    .to_vec();
            v.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
            SelectObject(dc, velha);
            SelectObject(dc, antigo);
            let _ = DeleteObject(HGDIOBJ(fonte.0));
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
            v
        }
    }

    fn bmp_32(bgra: &[u8]) -> Vec<u8> {
        let mut dib = Vec::new();
        dib.extend_from_slice(&40u32.to_le_bytes());
        dib.extend_from_slice(&LARGURA.to_le_bytes());
        dib.extend_from_slice(&(-ALTURA).to_le_bytes());
        dib.extend_from_slice(&1u16.to_le_bytes());
        dib.extend_from_slice(&32u16.to_le_bytes());
        dib.extend_from_slice(&[0; 24]);
        dib.extend_from_slice(bgra);
        bmp_de_dib(&dib).unwrap()
    }

    /// PDF de uma página com `texto` em Helvetica, com a tabela de referências calculada.
    fn pdf_minimo(texto: &str) -> Vec<u8> {
        let fluxo = format!("BT /F1 48 Tf 72 700 Td ({texto}) Tj ET");
        let objetos = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R \
             /Resources << /Font << /F1 5 0 R >> >> >>"
                .to_string(),
            format!("<< /Length {} >>\nstream\n{fluxo}\nendstream", fluxo.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        ];
        let mut pdf = String::from("%PDF-1.4\n");
        let mut offsets = Vec::new();
        for (i, o) in objetos.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.push_str(&format!("{} 0 obj\n{o}\nendobj\n", i + 1));
        }
        let xref = pdf.len();
        pdf.push_str(&format!(
            "xref\n0 {}\n0000000000 65535 f \n",
            objetos.len() + 1
        ));
        for o in &offsets {
            pdf.push_str(&format!("{o:010} 00000 n \n"));
        }
        pdf.push_str(&format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objetos.len() + 1
        ));
        pdf.into_bytes()
    }

    fn tem_motor() -> bool {
        let i = plataforma::idiomas();
        println!("idiomas de OCR neste PC: {i:?}");
        if i.is_empty() {
            println!("sem idioma de OCR: teste passa sem conferir");
        }
        !i.is_empty()
    }

    #[test]
    fn ocr_acha_o_texto_de_uma_imagem_desenhada_pelo_gdi() {
        if !tem_motor() {
            return;
        }
        let px = desenhar("hello contract world");
        let t0 = std::time::Instant::now();
        let a = pixels(LARGURA as u32, ALTURA as u32, &px, Lingua::En).unwrap();
        println!("pixels: {} ms", t0.elapsed().as_millis());
        let a = a.to_lowercase();
        assert!(a.contains("hello") && a.contains("contract"), "leu: {a}");
        // O mesmo desenho como arquivo BMP, pelo decodificador de imagens.
        let t0 = std::time::Instant::now();
        let b = imagem(&bmp_32(&px), Lingua::En).unwrap().to_lowercase();
        println!("imagem BMP: {} ms", t0.elapsed().as_millis());
        assert!(b.contains("hello") && b.contains("world"), "leu: {b}");
        // Print do Win+Shift+S costuma vir com o alfa em zero.
        let mut sem_alfa = px.clone();
        sem_alfa.iter_mut().skip(3).step_by(4).for_each(|a| *a = 0);
        let c = imagem(&bmp_32(&sem_alfa), Lingua::En)
            .unwrap()
            .to_lowercase();
        assert!(
            c.contains("hello") && c.contains("world"),
            "alfa 0, leu: {c}"
        );
        // Janela maior que o limite do motor é reduzida, não recusada.
        let enorme = vec![255u8; 11_000 * 200 * 4];
        assert!(pixels(11_000, 200, &enorme, Lingua::En).is_ok());
        assert_eq!(pixels(10, 10, &[0; 8], Lingua::En), Err(Erro::Ilegivel));
        // Lixo não é imagem.
        assert_eq!(
            imagem(b"isto nao e uma imagem", Lingua::En),
            Err(Erro::Ilegivel)
        );
    }

    #[test]
    fn ocr_acha_o_texto_de_um_pdf_minimo() {
        if !tem_motor() {
            return;
        }
        let mut avisos = Vec::new();
        let t0 = std::time::Instant::now();
        let p = pdf(
            &pdf_minimo("hello contract world"),
            10,
            Lingua::En,
            |f, t| avisos.push((f, t)),
        )
        .unwrap();
        println!("pdf de 1 pagina: {} ms", t0.elapsed().as_millis());
        assert_eq!((p.total, p.paginas.len()), (1, 1));
        assert_eq!(avisos, vec![(1, 1)]);
        let t = p.paginas[0].to_lowercase();
        assert!(t.contains("hello") && t.contains("contract"), "leu: {t}");
        // Teto de páginas: pedir 0 não lê nada.
        let zero = pdf(&pdf_minimo("x"), 0, Lingua::En, |_, _| {}).unwrap();
        assert_eq!((zero.total, zero.paginas.len()), (1, 0));
        // PDF quebrado não trava.
        assert_eq!(
            pdf(b"%PDF-1.4 quebrado", 10, Lingua::En, |_, _| {}),
            Err(Erro::PdfQuebrado)
        );
    }
}
