# ADR-0043 — `localizar` también encuentra por nombre, carpeta y colección

- **Estado:** Propuesta (2026-11-30, desde el proyecto Ecosistema). JP pidió que entre en la 0.0.6, que
  aún no se publica, para no reinstalar Brain otra vez. Queda aceptada si fusiona el PR que la construye.
- **Fecha:** 2026-11-30
- **Amplía:** [ADR-0038](0038-la-puerta-de-aetheris.md) y [ADR-0039](0039-la-puerta-de-aetheris-se-adelanta.md).
  No cambia `leer`, `documento`, `SoloNormal`, el ajuste de la puerta ni la forma de la respuesta.
- **Toca:** `core/obrain-api/src/puerta.rs` y [PUERTA-AETHERIS](../PUERTA-AETHERIS.md).

## Contexto

`localizar` busca lo mismo que `leer`: palabras (y significado, con modelo) en los trozos de **texto**
de cada documento, y solo cambia lo que devuelve. Pero lo que JP pregunta para localizar suele estar
en otro sitio: el nombre del archivo, la carpeta donde lo dejó o la colección donde lo metió.
«¿Qué hay en la colección Escapada a Oporto?» no encuentra nada si «Oporto» no está escrito dentro de
los documentos, aunque la colección se llame así, y «¿dónde está la tarjeta de embarque?» falla con
un archivo `tarjeta-embarque.pdf` cuyo texto dice «Boarding pass».

Lo vio la prueba de localizar de Aetheris (`pruebas/localizar/` de Aetheris, decisión 0016 de ese
repositorio), hecha para decidir cuándo esas preguntas pueden pasar del modelo remoto al local: si la
puerta no encuentra el documento, la prueba mide a Brain y no al modelo.

## Opciones

1. **Nada.** El modelo busca por el tema y filtra con la ficha. No sirve para una colección o una
   carpeta cuyo nombre no está en ningún texto: no hay consulta que la encuentre.
2. **Indexar el nombre y la ruta como un trozo más del texto.** Cambia el índice, mezcla nombre y
   contenido en `leer` (un pasaje que es una ruta) y pide reindexar todas las bases.
3. **Una tercera rama en `localizar`, sin tocar el índice**: los documentos que pueden salir cuyo
   nombre, carpeta o colecciones contienen alguna palabra de la consulta, fundidos con las otras dos
   ramas.

## Decisión

**La opción 3.**

- **Qué mira:** la ruta del documento dentro de su biblioteca (carpetas y nombre) y los nombres de
  sus colecciones, sin mayúsculas ni acentos (el `fold` de `obrain-guard`, el mismo criterio que FTS5).
  Una palabra de la consulta cuenta si es el principio de una palabra de ahí, y en las de más de
  cuatro letras también sin la `s` final: «nóminas» encuentra `nomina-2026-10.pdf`. No cuentan las de
  menos de tres letras ni las que no dicen qué se busca («dónde», «documento», «colección»…).
- **Entre qué:** solo lo que `Elegibles::SoloNormal` deja, dentro de la misma consulta SQL. El nombre
  de una carpeta o de una colección de algo protegido no hace salir nada ni cambia la respuesta: una
  prueba comprueba que preguntar por ello responde lo mismo que no preguntar nada.
- **Orden:** de más a menos palabras encontradas y, a igualdad, por ruta. Se funde con el texto por
  RRF con la misma constante (60): un documento que sale por las dos ramas sube, y a igual peso va
  primero el del texto. El límite corta la lista fundida.
- **Qué devuelve:** lo mismo que antes. La rama aparece en `ramas` como `["nombre", puesto]`. No se
  sube la versión del contrato: `ramas` ya era una lista de pares de texto y número, y Aetheris no
  comprueba sus valores.
- **`leer` no cambia.** Un pasaje sigue siendo texto del documento, y un nombre no lo es.

## Consecuencias

- Las preguntas por colección, carpeta o nombre encuentran el documento aunque su texto no lo diga.
- Cada `localizar` recorre los documentos que pueden salir (una consulta SQL y sus colecciones). Con
  miles de documentos sigue siendo poco frente a la búsqueda de texto; si un día pesa, el siguiente
  paso es un índice de nombres, no otro filtro.
- Más resultados por consulta, también ruido: «¿qué tengo de la renta?» trae todo lo que tenga
  «renta» en la ruta. Es lo que se espera de localizar, que no enseña texto.
- Aetheris no tiene que cambiar nada, y su prueba de localizar lo mide con la puerta real.
