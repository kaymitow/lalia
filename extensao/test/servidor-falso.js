// Servidor falso da API local da Lalia, para testar a extensão sem o app.
// Igual à API local do app: confere Host e Origin, exige Bearer, sem CORS
// (a extensão deve passar pelo caminho de host_permissions).
import http from 'node:http';
import { randomUUID } from 'node:crypto';
import { juntarWav } from '../src/wav.js';

export function criarServidorFalso({ porta = 0, codigo = '123456', segundos = 0.1 } = {}) {
  const tokens = new Set();
  let codigoAtual = codigo;
  let expira = Date.now() + 120_000;
  let tentativas = 0;

  const enviar = (res, status, corpo, tipo = 'application/json') => {
    res.writeHead(status, { 'Content-Type': tipo });
    res.end(typeof corpo === 'string' || corpo instanceof Uint8Array ? corpo : JSON.stringify(corpo));
  };

  const servidor = http.createServer(async (req, res) => {
    if (req.headers.host !== `127.0.0.1:${servidor.address().port}`) return enviar(res, 400, { erro: 'host' });
    const origem = req.headers.origin;
    if (origem !== undefined && !origem.startsWith('chrome-extension://')) return enviar(res, 403, { erro: 'origem' });

    const corpo = await new Promise((ok) => {
      let s = '';
      req.on('data', (c) => (s += c));
      req.on('end', () => ok(s));
    });

    if (req.method === 'GET' && req.url === '/v1/saude') return enviar(res, 200, { app: 'lalia', versao: 'falso' });

    if (req.method === 'POST' && req.url === '/v1/parear') {
      if (Date.now() > expira || tentativas >= 5) return enviar(res, 403, { erro: 'expirado' });
      let dados;
      try {
        dados = JSON.parse(corpo);
      } catch {
        return enviar(res, 400, { erro: 'json' });
      }
      if (dados.codigo !== codigoAtual) {
        tentativas++;
        return enviar(res, 403, { erro: 'codigo' });
      }
      const token = randomUUID();
      tokens.add(token);
      return enviar(res, 200, { token });
    }

    const auth = req.headers.authorization || '';
    const token = auth.startsWith('Bearer ') ? auth.slice(7) : '';
    if (!tokens.has(token)) return enviar(res, 401, { erro: 'token' });

    if (req.method === 'GET' && req.url === '/v1/audio/voices') {
      return enviar(res, 200, { voices: [{ id: 'padrao', nome: 'Padrão' }] });
    }

    if (req.method === 'POST' && req.url === '/v1/audio/speech') {
      let dados;
      try {
        dados = JSON.parse(corpo);
      } catch {
        return enviar(res, 400, { erro: 'json' });
      }
      const texto = typeof dados.input === 'string' ? dados.input : '';
      if (texto.length === 0) return enviar(res, 400, { erro: 'vazio' });
      if (Array.from(texto).length > 2000) return enviar(res, 413, { erro: 'longo' });
      // WAV falso: silêncio de `segundos` (padrão 0,1 s), 22050 Hz, 16 bits, mono.
      const amostras = Math.round(22050 * segundos);
      const dadosPcm = new Uint8Array(amostras * 2);
      const wav = juntarWav([fazerWav(dadosPcm)]);
      return enviar(res, 200, wav, 'audio/wav');
    }

    return enviar(res, 404, { erro: 'rota' });
  });

  return {
    servidor,
    codigo: (c) => {
      codigoAtual = c;
    },
    iniciar: () =>
      new Promise((ok) => servidor.listen(porta, '127.0.0.1', () => ok(servidor.address().port))),
    parar: () => new Promise((ok) => servidor.close(() => ok())),
    tokens,
  };
}

function fazerWav(pcm) {
  const b = Buffer.alloc(44 + pcm.length);
  b.write('RIFF', 0);
  b.writeUInt32LE(36 + pcm.length, 4);
  b.write('WAVE', 8);
  b.write('fmt ', 12);
  b.writeUInt32LE(16, 16);
  b.writeUInt16LE(1, 20);
  b.writeUInt16LE(1, 22);
  b.writeUInt32LE(22050, 24);
  b.writeUInt32LE(44100, 28);
  b.writeUInt16LE(2, 32);
  b.writeUInt16LE(16, 34);
  b.write('data', 36);
  b.writeUInt32LE(pcm.length, 40);
  Buffer.from(pcm).copy(b, 44);
  return new Uint8Array(b);
}
