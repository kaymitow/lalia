// junta WAVs do motor em um só e converte para 16 kHz mono (conferência).
use std::io::{Cursor, Seek, Write};

/// Lê um WAV (PCM inteiro ou float) como amostras f32 intercaladas.
pub fn ler(bytes: &[u8]) -> Result<(hound::WavSpec, Vec<f32>), String> {
    let mut r =
        hound::WavReader::new(Cursor::new(bytes)).map_err(|e| format!("WAV inválido: {e}"))?;
    let spec = r.spec();
    let amostras = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().collect::<Result<Vec<_>, _>>(),
        hound::SampleFormat::Int => {
            let escala = (1u64 << (spec.bits_per_sample.clamp(1, 32) - 1)) as f32;
            r.samples::<i32>()
                .map(|s| s.map(|v| v as f32 / escala))
                .collect()
        }
    }
    .map_err(|e| format!("WAV truncado: {e}"))?;
    Ok((spec, amostras))
}

/// Escreve vários WAVs em sequência no formato do primeiro (16 bits).
pub struct Juntador<W: Write + Seek> {
    destino: Option<W>,
    escritor: Option<hound::WavWriter<W>>,
    spec: Option<hound::WavSpec>,
}

impl<W: Write + Seek> Juntador<W> {
    pub fn novo(destino: W) -> Self {
        Self {
            destino: Some(destino),
            escritor: None,
            spec: None,
        }
    }

    pub fn adicionar(&mut self, wav: &[u8]) -> Result<(), String> {
        let (spec, amostras) = ler(wav)?;
        if self.escritor.is_none() {
            let saida = hound::WavSpec {
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
                ..spec
            };
            let destino = self.destino.take().ok_or("juntador já fechado")?;
            self.escritor = Some(hound::WavWriter::new(destino, saida).map_err(|e| e.to_string())?);
            self.spec = Some(saida);
        }
        let base = self.spec.ok_or("sem formato")?;
        if spec.channels != base.channels || spec.sample_rate != base.sample_rate {
            return Err("trechos com formatos diferentes".into());
        }
        let w = self.escritor.as_mut().ok_or("juntador já fechado")?;
        for a in amostras {
            w.write_sample((a.clamp(-1.0, 1.0) * 32767.0) as i16)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Fecha o arquivo; sem nenhum trecho adicionado, devolve erro.
    pub fn fechar(mut self) -> Result<(), String> {
        self.escritor
            .take()
            .ok_or("nenhum áudio")?
            .finalize()
            .map_err(|e| e.to_string())
    }
}

pub fn juntar(wavs: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    let mut saida = Cursor::new(Vec::new());
    let mut j = Juntador::novo(&mut saida);
    for w in wavs {
        j.adicionar(w)?;
    }
    j.fechar()?;
    Ok(saida.into_inner())
}

/// 16 kHz mono por média de blocos (ponytail: sem filtro de qualidade; basta para o ASR conferir).
pub fn para_16k_mono(wav: &[u8]) -> Result<Vec<f32>, String> {
    let (spec, amostras) = ler(wav)?;
    let canais = spec.channels.max(1) as usize;
    let mono: Vec<f32> = amostras
        .chunks(canais)
        .map(|c| c.iter().sum::<f32>() / canais as f32)
        .collect();
    let passo = spec.sample_rate as f64 / 16_000.0;
    let n = (mono.len() as f64 / passo) as usize;
    Ok((0..n)
        .map(|i| {
            let ini = (i as f64 * passo) as usize;
            let fim = (((i + 1) as f64 * passo) as usize).clamp(ini + 1, mono.len());
            mono[ini..fim].iter().sum::<f32>() / (fim - ini) as f32
        })
        .collect())
}

#[cfg(test)]
pub fn wav_de_teste(taxa: u32, amostras: &[i16]) -> Vec<u8> {
    let mut c = Cursor::new(Vec::new());
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: taxa,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::new(&mut c, spec).unwrap();
    for a in amostras {
        w.write_sample(*a).unwrap();
    }
    w.finalize().unwrap();
    c.into_inner()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn junta_em_sequencia() {
        let a = wav_de_teste(22050, &[1, 2, 3]);
        let b = wav_de_teste(22050, &[4, 5]);
        let j = juntar(&[a, b]).unwrap();
        let (spec, s) = ler(&j).unwrap();
        assert_eq!(spec.sample_rate, 22050);
        assert_eq!(s.len(), 5);
    }

    #[test]
    fn recusa_formatos_diferentes_e_lixo() {
        assert!(juntar(&[wav_de_teste(22050, &[1]), wav_de_teste(44100, &[1])]).is_err());
        assert!(juntar(&[b"nao e wav".to_vec()]).is_err());
        assert!(juntar(&[]).is_err());
    }

    #[test]
    fn reduz_para_16k() {
        let w = wav_de_teste(32000, &vec![1000; 3200]);
        assert_eq!(para_16k_mono(&w).unwrap().len(), 1600);
    }
}
