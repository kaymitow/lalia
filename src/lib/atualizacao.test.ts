import assert from "node:assert/strict";
import { ehMaisNova, lerVersao } from "./versao";

// Versões da própria Lalia, com e sem "v".
assert.equal(ehMaisNova("v0.2.0", "0.1.0"), true);
assert.equal(ehMaisNova("0.1.1", "0.1.0"), true);
assert.equal(ehMaisNova("1.0.0", "0.9.9"), true);
// Comparação numérica, não de texto: 0.10.0 é mais nova que 0.9.0.
assert.equal(ehMaisNova("0.10.0", "0.9.0"), true);
assert.equal(ehMaisNova("0.9.0", "0.10.0"), false);

// Igual ou mais antiga não avisa.
assert.equal(ehMaisNova("0.1.0", "0.1.0"), false);
assert.equal(ehMaisNova("0.1.0", "0.2.0"), false);

// Tag que não é X.Y.Z não avisa (pré-release, texto solto).
assert.equal(ehMaisNova("v0.2.0-rc1", "0.1.0"), false);
assert.equal(ehMaisNova("<script>", "0.1.0"), false);
assert.equal(lerVersao("1.2"), null);
assert.equal(lerVersao("1.2.3.4"), null);
assert.equal(lerVersao("9".repeat(40)), null);
assert.deepEqual(lerVersao(" v1.2.3 "), [1, 2, 3]);
