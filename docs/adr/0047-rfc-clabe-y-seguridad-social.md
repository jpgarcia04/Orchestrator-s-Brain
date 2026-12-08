# ADR-0047 — El RFC, la CLABE y el número de la Seguridad Social protegen un documento

- **Estado:** Propuesta (2026-12-08, desde el proyecto Ecosistema). Queda aceptada si se fusiona el PR que
  la construye.
- **Fecha:** 2026-12-08
- **Amplía:** [ADR-0045](0045-curp-y-zona-mrz.md), que dejó fuera el RFC y el NSS «si hacen falta».
- **Toca:** `core/obrain-guard/src/content.rs`.

## Contexto

Antes de meter sus documentos reales, JP pidió revisar qué se le escapa a Brain. Su texto reconoce un
IBAN, un DNI o NIE, la CURP, la zona MRZ y una tarjeta. Tres datos personales de JP, mexicano que vive en
España, se quedaban fuera:

- el **RFC** de una persona (la constancia de situación fiscal, sus facturas),
- la **CLABE** de su banco mexicano (estados de cuenta, datos para transferir),
- el **número de la Seguridad Social**, el español (nóminas, contratos de trabajo, vida laboral) y el
  del IMSS.

Un documento que los trae, y que no se llama ni está en una carpeta que lo delate, quedaba normal. Su
contenido nunca sale a un modelo remoto, pero el nombre de lo normal sí puede llegarle a Claude cuando
Aetheris localiza un documento (decisión 0006 de Aetheris), y lo
normal se ve sin el PIN.

## Decisión

Tres señales de contenido de nivel `sensitive`, con las reglas de siempre: la suma de verificación tiene
que cuadrar y la señal no guarda el texto que la disparó.

- **`contenido:rfc`:** 13 caracteres en mayúsculas sin nada alfanumérico pegado (cuatro letras, una fecha
  posible, dos de homoclave) y el **dígito verificador del SAT** (pesos 13 a 2, módulo 11; 10 se escribe
  `A`). Sólo el RFC de una persona: el de 12 es de una empresa, va en cualquier factura y no dice nada de
  nadie. La palabra «RFC» sigue sin contar (los Request For Comments).
- **`contenido:clabe`:** 18 cifras, que pueden ir agrupadas con espacios, con su dígito de control
  (pesos 3, 7 y 1, cada producto módulo 10) **y la palabra «CLABE» en los 60 bytes anteriores**.
- **`contenido:seguridad-social`:** el NUSS español (12 cifras, provincia válida y control módulo 97,
  escrito también `28/12345678/40`) o el NSS del IMSS (11 cifras, control por Luhn), **con un rótulo en
  los 60 bytes anteriores**: «afiliación», «seguridad social», «seguro social», «NUSS», «NAF», «NSS» o
  «IMSS».

La CLABE y el NSS exigen rótulo porque sólo tienen un dígito de control y ningún prefijo: una ristra de
cifras cualquiera lo acierta una vez de cada diez (o de cada 97), y un disco tiene miles de pedidos y
expedientes. Sin rótulo, no cuentan: avisar de menos deja el documento como estaba, y avisar de más
taparía medio disco. Los documentos que traen estos números los imprimen con su rótulo.

Se miran después de la MRZ y antes de la tarjeta. El orden sólo decide qué regla se nombra.

## Consecuencias

- Lo que ya está indexado se reclasifica en la primera actualización después de instalar la versión que
  lo traiga, como con la CURP: la clasificación vuelve a leer todo el texto. No hace falta reinstalar: la
  app se actualiza sola con la versión firmada ([ADR-0037](0037-actualizaciones-firmadas-desde-la-laptop.md)).
- Un contrato o una póliza con uno de estos números ya no cede ante su texto (ADR-0040).
- `CLASSIFIER_VERSION` no cambia, igual que con la ADR-0045: cambiarla reescribiría la procedencia de
  todo lo clasificado sin cambiar ningún nivel.
- Sigue sin cubrir: un RFC o una CLABE escritos en minúsculas o partidos por el OCR, un NSS sin rótulo y
  los datos de salud que no se llaman como tales. Para eso está «Marcar como sensible».
- Las bibliotecas inventadas de las pruebas de Aetheris no traen ninguno de estos números ni sus rótulos
  (comprobado el 2026-12-08): la puerta les responde igual.
