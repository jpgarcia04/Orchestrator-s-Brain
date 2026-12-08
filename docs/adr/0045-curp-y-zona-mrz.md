# ADR-0045 — La CURP y la zona MRZ protegen un documento por lo que trae

- **Estado:** Propuesta (2026-12-02, desde el proyecto Ecosistema). Segunda pieza de la 0.0.7 que JP
  aprobó para meter sus documentos reales; queda aceptada si fusiona el PR que la construye.
- **Fecha:** 2026-12-02
- **Amplía:** [ADR-0006](0006-donde-vive-la-sensibilidad.md) (las señales de contenido) y
  [ADR-0040](0040-un-contrato-se-juzga-por-lo-que-trae.md) (un contrato o una póliza cede si su texto no
  trae datos personales: ahora la CURP y la MRZ también cuentan como datos personales).
- **Toca:** `core/obrain-guard/src/content.rs` y el «¿por qué?» de la vista previa.

## Contexto

Por su texto, Brain reconoce como sensibles un IBAN, un DNI o NIE y una tarjeta de pago, los tres con su
dígito de control. JP es mexicano y vive en España: muchos de sus papeles llevan su **CURP** (una
constancia, un acta, un trámite consular) o son un pasaporte o una tarjeta de identidad con su **zona
de lectura mecánica** (la MRZ, las líneas de `<<<` del pie). Si ese documento se llama
`constancia.pdf` o `IMG_3310.jpg` y no está en una carpeta marcada, hoy queda normal: sale sin tapar
con el PIN y la puerta de Aetheris lo deja leer.

## Decisión

Dos señales de contenido nuevas, de nivel `sensitive`, con la misma regla que las demás: sólo cuentan si
cuadra su suma de verificación, y la señal no guarda el texto que la disparó.

- **`contenido:curp`:** 18 caracteres en mayúsculas, sin nada alfanumérico pegado, con la forma de la
  CURP (cuatro letras con la segunda vocal o X, una fecha posible, sexo `H`, `M` o `X`, una de las 32
  entidades o `NE`, tres consonantes, un carácter y una cifra) **y** su dígito verificador. El tramo es la
  CURP entera.
- **`contenido:zona-mrz`:** una MRZ que el detector de vencimientos ya da por buena
  (`obrain_expiry::mrz::scan`), que exige que cuadren los dos dígitos de control, el del nacimiento y el
  de la caducidad. Si la hay, es un documento de identidad, se llame como se llame. El tramo es el campo
  de la caducidad, el mismo que marca el vencimiento.
- Se miran después del IBAN y del DNI o NIE, y antes de la tarjeta. El orden sólo decide qué regla se
  nombra cuando hay varias: el nivel es el mismo.
- `obrain-guard` pasa a depender de `obrain-expiry` para no copiar el lector de la MRZ. No hay ciclo:
  `obrain-expiry` sólo depende de `obrain-core`.

## Consecuencias

- Una constancia con la CURP o la foto de un pasaporte sale sensible aunque su nombre y su carpeta no lo
  digan, también lo que ya está indexado: la clasificación vuelve a leer todo el texto en cada
  actualización, así que basta con la primera actualización después de instalar la 0.0.7.
- Un contrato o una póliza con una CURP ya no cede ante su texto (ADR-0040): trae un dato personal.
- Las bibliotecas inventadas de las pruebas de Aetheris no tienen ninguna CURP ni MRZ (comprobado el
  2026-12-02), así que la puerta les responde igual.
- No cubre el RFC (sin dígito fiable en el texto suelto, y «RFC» choca con los estándares de internet) ni
  el NSS español. Si hacen falta, se añaden con su propia verificación.
  *2026-12-08:* añadidos, con la CLABE, en la [ADR-0047](0047-rfc-clabe-y-seguridad-social.md).
