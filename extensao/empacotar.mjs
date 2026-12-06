// Gera o ZIP da extensão para release: `node empacotar.mjs [saida.zip]` (padrão: lalia-leitor.zip ao lado deste arquivo).
// Sem dependências: ZIP sem compressão, com CRC-32 feito aqui. Nomes usam "/" (o Chrome e a loja exigem),
// e manifest.json fica na raiz do ZIP.
import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const RAIZ = dirname(fileURLToPath(import.meta.url));
const SAIDA = resolve(process.argv[2] ?? join(RAIZ, 'lalia-leitor.zip'));
// Fora do pacote: testes, dependências de desenvolvimento, este script e o próprio ZIP.
const IGNORADOS = new Set(['test', 'node_modules', 'empacotar.mjs', 'package.json', '.gitignore']);

function arquivos(dir) {
  const achados = [];
  for (const nome of readdirSync(dir).sort()) {
    if (IGNORADOS.has(nome) || nome.endsWith('.zip')) continue;
    const caminho = join(dir, nome);
    if (statSync(caminho).isDirectory()) achados.push(...arquivos(caminho));
    else achados.push(caminho);
  }
  return achados;
}

const TABELA = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});

function crc32(buf) {
  let c = 0xffffffff;
  for (const b of buf) c = TABELA[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

const agora = new Date();
const hora = (agora.getHours() << 11) | (agora.getMinutes() << 5) | (agora.getSeconds() >> 1);
const data = ((agora.getFullYear() - 1980) << 9) | ((agora.getMonth() + 1) << 5) | agora.getDate();

const locais = [];
const centrais = [];
let deslocamento = 0;
let total = 0;

for (const caminho of arquivos(RAIZ)) {
  const nome = Buffer.from(relative(RAIZ, caminho).split(sep).join('/'), 'utf8');
  const dados = readFileSync(caminho);
  const crc = crc32(dados);

  const local = Buffer.alloc(30);
  local.writeUInt32LE(0x04034b50, 0); // assinatura do cabeçalho local
  local.writeUInt16LE(20, 4); // versão para extrair
  local.writeUInt16LE(0x0800, 6); // nome em UTF-8
  local.writeUInt16LE(0, 8); // sem compressão
  local.writeUInt16LE(hora, 10);
  local.writeUInt16LE(data, 12);
  local.writeUInt32LE(crc, 14);
  local.writeUInt32LE(dados.length, 18);
  local.writeUInt32LE(dados.length, 22);
  local.writeUInt16LE(nome.length, 26);
  local.writeUInt16LE(0, 28); // extra
  locais.push(local, nome, dados);

  const central = Buffer.alloc(46);
  central.writeUInt32LE(0x02014b50, 0); // assinatura do diretório central
  central.writeUInt16LE(20, 4); // versão de quem gravou
  central.writeUInt16LE(20, 6); // versão para extrair
  central.writeUInt16LE(0x0800, 8);
  central.writeUInt16LE(0, 10);
  central.writeUInt16LE(hora, 12);
  central.writeUInt16LE(data, 14);
  central.writeUInt32LE(crc, 16);
  central.writeUInt32LE(dados.length, 20);
  central.writeUInt32LE(dados.length, 24);
  central.writeUInt16LE(nome.length, 28);
  central.writeUInt32LE(0, 38); // atributos externos
  central.writeUInt32LE(deslocamento, 42); // onde está o cabeçalho local
  centrais.push(central, nome);

  deslocamento += local.length + nome.length + dados.length;
  total++;
}

const tamanhoCentral = centrais.reduce((s, b) => s + b.length, 0);
const fim = Buffer.alloc(22);
fim.writeUInt32LE(0x06054b50, 0); // fim do diretório central
fim.writeUInt16LE(total, 8);
fim.writeUInt16LE(total, 10);
fim.writeUInt32LE(tamanhoCentral, 12);
fim.writeUInt32LE(deslocamento, 16);

const zip = Buffer.concat([...locais, ...centrais, fim]);
writeFileSync(SAIDA, zip);
console.log(`${SAIDA}: ${total} arquivos, ${zip.length} bytes`);
