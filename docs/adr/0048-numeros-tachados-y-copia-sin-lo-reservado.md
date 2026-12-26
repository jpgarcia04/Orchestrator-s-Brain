# ADR-0048 — Los números se tachan para que el resto se pueda leer, y una copia que nace sin lo reservado

- **Estado:** Aceptada por JP el 2026-12-26 (escrita el 25 desde el proyecto Ecosistema). JP eligió qué puede leer un
  modelo remoto («Normal y números tachados») y que los datos se consulten también desde un servidor en
  casa, con una copia que manda la máquina principal. **Construidos los puntos 1 a 5** (ver «Al construirla»); la
  copia (6 y 7), no.
- **Fecha:** 2026-12-25
- **Cambia:** [ADR-0038](0038-la-puerta-de-aetheris.md) («sólo lo normal» y las tres posiciones del
  ajuste) y [ADR-0024](0024-vigilar-la-carpeta-en-vivo.md) (sólo se indexa con la ventana abierta).
- **Toca, al construirse:** `core/obrain-guard`, `core/obrain-core/src/elegibilidad.rs`,
  `core/obrain-api` (la puerta y la copia), `ui/src-tauri` y [PUERTA-AETHERIS](../PUERTA-AETHERIS.md).
- **Pareja de:** la decisión 0022 de Aetheris.

## Contexto

La puerta da a Aetheris lo normal. Aetheris, además, sólo deja que un modelo remoto vea los nombres. JP
quiere preguntar por sus documentos y que hoy conteste Claude, mientras el modelo local no lea bastante
bien.

Abrir sólo lo normal no basta. Un IBAN, un DNI o un NIE con su dígito de control hace sensible el
documento entero ([ADR-0040](0040-un-contrato-se-juzga-por-lo-que-trae.md),
[ADR-0047](0047-rfc-clabe-y-seguridad-social.md)), y casi cualquier contrato firmado trae uno. «¿Con
cuánto tiempo aviso para dejar el piso?» no tiene nada que ver con el IBAN del casero, y hoy no se puede
contestar por él.

Leyendo el código salieron tres cosas que esta decisión tiene que resolver:

1. **El log no dice por qué es sensible un documento, sólo la señal ganadora.** `classify_inner` se queda
   con la de más nivel y, a igual nivel, la de más confianza. Un archivo que se llama «nómina» y trae un
   IBAN puede quedar apuntado como `contenido:iban`. Fiarse de esa aserción lo soltaría.
2. **`content::locate` da el primer hallazgo de un texto, no todos.** Para tachar hacen falta todos.
3. **El número protegía de rebote lo que el nombre no delata.** Un informe médico guardado como
   `escaneo_014.pdf` hoy es sensible sólo porque lleva un DNI. Si el DNI se tacha y ya está, sale el
   diagnóstico.

## Decisión

### 1. Qué documentos se pueden dar con sus números tachados

Uno cuyo nivel es `sensitive` y **cuyas razones, todas, son números de esta lista**: `contenido:iban`,
`contenido:dni-o-nie`, `contenido:curp`, `contenido:rfc`, `contenido:clabe` y
`contenido:tarjeta-de-pago`.

Las razones se **vuelven a calcular todas** (cada señal del texto, la del nombre y la de la carpeta), no
se leen del log. Basta una distinta para que el documento siga reservado:

- cualquier señal de bóveda, venga de donde venga;
- una señal del nombre o de la carpeta (nómina, pasaporte, historial médico, hipoteca…). «Contrato» y
  «póliza» no cuentan aquí: ya ceden ante un texto leído (ADR-0040);
- una marca de JP, en el archivo o en una carpeta de arriba;
- lo heredado de un paquete, o tener el mismo texto que algo reservado (ADR-0039, condición 1);
- `contenido:zona-mrz`: es un pasaporte o una tarjeta de identidad, no un documento que los menciona;
- `contenido:seguridad-social`: sus documentos son nóminas, vida laboral e informes médicos;
- **una palabra de freno en el texto** (ver el punto 2);
- el texto no es el de la versión actual, o no se pudo leer.

El nivel no cambia: en la ventana sigue siendo sensible, con su candado y su PIN.

### 2. Las palabras de freno

Un documento que sólo se soltaría por tachar números se mira además por dentro: si su texto dice, como
título o repetido, que es de salud, una nómina, un documento de identidad o un extracto de banco, se queda
reservado. Se parte de los términos que ya reconoce el nombre (`SENSITIVE_SUBSTR`) más los de salud, y se
ajusta con una biblioteca inventada que incluya informes médicos y nóminas con nombres que no los delaten.

Avisar de más cuesta que un contrato no se pueda leer hasta que JP lo libere; avisar de menos saca un
diagnóstico. Ante la duda, frena. **No atrapa todo**, y se dice en el interruptor.

### 3. Liberar uno a uno

En la vista previa de un documento reservado, JP puede elegir **«Dejar que la IA lo lea»**: sale con sus
números tachados, sea cual sea la razón. Es una aserción suya, con historial, y se quita igual. No existe
para la bóveda. Es distinto de bajarlo a normal, que además enseñaría los números.

### 4. Cómo se tacha

- **Todos los hallazgos**, no el primero, también en el nombre, la ruta y las colecciones. Cada uno se
  cambia por una marca fija (`[IBAN tachado]`), sin las últimas cifras ni la longitud.
- **Sobre el texto entero**, antes de partirlo, para que un número entre dos fragmentos no se escape.
- **Se comprueba después**: el resultado vuelve a pasar por los detectores. Si queda algo, el documento
  entero se queda reservado.
- **Se busca sobre el texto tachado.** El índice de palabras y los vectores que usa esta salida se hacen con
  él. Si buscaran en el original, preguntar por un número confirmaría en qué documento está.
- Los documentos normales no traen ninguno de estos números, por definición, y salen como hoy.

### 5. La puerta

- El ajuste gana una **cuarta posición**: apagada · sólo localizar · localizar y leer lo normal ·
  **además, lo protegido sólo por números, tachado**. Sólo se elige en la ventana, y su texto dice que
  nombres, direcciones y cantidades salen.
- El contrato sube a la versión `2`: cada documento y cada pasaje dice si viene `tachado`, para que
  Aetheris pueda contestar «ese número está en Brain» en vez de «no aparece».
- **Lo normal también se tacha en la cuarta posición** (añadido el 2026-12-26, tras el primer ataque con
  documentos inventados). Se escapaban un IBAN en una tabla o con un dígito mal leído, y la contraseña
  apuntada en una nota, porque esos documentos eran normales. Ahora se tachan también las contraseñas que
  un rótulo anuncia, y no se lee lo normal que dice ser de salud, una nómina, un extracto o una identidad.
  **Sigue sin verse** una contraseña sin rótulo al lado, y un nombre o un diagnóstico escritos de paso.
- Al presentarse, la puerta dice **en qué posición está**. La versión `2` es la misma en las cuatro, así
  que con ella sola Aetheris no sabría si el usuario encendió esto, y Claude leería lo normal nada más
  actualizar la app. Claude lee sólo con la cuarta, y el texto del ajuste lo dice.
- **Lo demás del 0038 sigue igual**: sólo lectura, ningún recuento de lo protegido, la misma respuesta para
  lo reservado y lo inexistente, ni el PIN ni la ventana cambian nada.

### 6. La copia para el servidor

- Es **una base nueva**, construida desde cero con lo que saldría por la puerta en la cuarta posición: el
  texto ya tachado, nombre, biblioteca, ruta dentro de ella, fechas y colecciones, y sus índices.
- **No es un respaldo recortado.** El respaldo lleva el log, que no se borra nunca, y con él nombres y
  rutas de lo reservado. La copia no lleva el log, ni rutas completas, ni cuántos documentos quedaron
  fuera.
- **Tiene su propia llave**, que no abre la base de Brain ni un respaldo. La clave de recuperación no viaja.
- Se escribe con otro nombre, se vuelve a pasar por los detectores entera y sólo entonces toma el suyo. Si
  algo no cuadra, se queda la anterior y la ventana lo dice.
- **Brain sólo escribe el archivo.** No abre red ni sabe a dónde va: lo manda la tarea de la máquina
  principal (0022 de Aetheris).
- La puerta la sirve en sólo lectura como a cualquier base de su esquema. No se puede abrir con la ventana
  ni volver a ella.
- **Apagada de fábrica**, con su propio interruptor.

### 7. Que no envejezca

Una orden que arranca, pone al día las bibliotecas, arma la copia y termina, sin ventana. La lanza una
tarea programada de Windows que JP enciende en Ajustes. Si la ventana está abierta, no indexa: lo hace
ella. No es un servicio ni deja nada residente, pero sí cambia la regla de la ADR-0024 y la alternativa 4
que descartó la [ADR-0046](0046-el-respaldo-se-recuerda-y-se-hace-solo.md).

## Alternativas consideradas

**A. Sólo lo normal.** Sin tachado que construir ni que pueda fallar. Deja fuera los contratos, que es
buena parte de lo que JP preguntaría. Es lo que queda si la batería encuentra una fuga que no se puede
cerrar.

**B. Todo menos la bóveda.** Descartada por JP: saldrían salud, nóminas e identidad.

**C. Que tache Aetheris.** Sería una segunda definición de lo que puede salir (alternativa A del 0038), y
los números ya habrían cruzado la puerta.

**D. Bajar a normal los documentos con un IBAN.** Más corto, y quita la protección de la ventana además de
la de la puerta.

**E. Tachar también nombres y direcciones.** Pide un modelo que los reconozca, y falla en silencio. Un
contrato sin las partes se entiende peor. Si algún día hace falta, se decide aparte.

## Consecuencias

**A favor**

- Se contesta lo que JP pregunta sin mandar los números con los que alguien podría hacerle daño.
- Quien se lleve la copia no se lleva lo reservado, ni una pista de que exista.
- No depende de qué modelo conteste: sirve igual cuando sea el local.

**En contra**

- **Un documento mal clasificado sale entero**, y lo que salió no se recoge. Marcarlo después lo quita de la
  siguiente copia y de la puerta, no de donde ya se leyó.
- **Un número mal escaneado o escrito raro no se tacha**, como hoy tampoco se detecta.
- **Tachado no es anónimo:** nombre, dirección, renta y fechas van tal cual.
- Hay dos índices que mantener, el original y el tachado.
- La copia es un archivo más que cuidar. En Linux su llave no la protege el sistema
  ([ADR-0021](0021-cifrado-en-reposo-y-pin.md)): lo que la protege ahí es el cifrado del disco.

## Lo que no decide

- Que el **modelo local** vea más que el remoto. La puerta sigue sin saber quién pregunta, y los dos ven lo
  mismo. Se puede proponer cuando el local lea Brain a diario.
- Que el respaldo incluya los **documentos originales**.
- El orden de construcción frente a publicar la ADR-0047. Va en la misma versión publicada si llega a
  tiempo.

## Al construirla

Lo que se decidió al escribir los puntos 1 a 5, y no estaba dicho arriba:

- **Nada de «quién puede salir» se guarda.** Se calcula en cada llamada sobre lo que la base dice en ese
  momento. Una lista guardada se quedaría vieja justo al marcar una carpeta.
- **El índice tachado vive en memoria** lo que dura la llamada (`vitrina.rs`), con sólo lo que puede salir.
  Lo único que se guarda son sus vectores, con la huella del fragmento ya tachado; uno que no case con el
  texto de hoy no se usa. Cuesta tiempo en cada pregunta: con 200 contratos inventados de 20 KB, unos
  2,4 s en el contenedor de desarrollo. Si un día molesta, lo que se puede recordar es el juicio de cada
  texto por su huella, nunca la lista de quién sale.
- **Se tacha más de lo que se detecta.** Para clasificar hace falta ser estricto; para tachar, al revés:
  también minúsculas, guiones, saltos de línea, la cuenta española de veinte cifras y lo que un rótulo
  anuncia («DNI», «cuenta», «pasaporte»…) aunque su dígito de control no cuadre.
- **En lo que JP libera se tachan también** el número de la Seguridad Social y la zona MRZ entera. No están
  en la lista del punto 1: por sí solos no sueltan nada.
- **Los nombres, rutas y colecciones se tachan en todas las posiciones**, también los de lo normal: un NIE
  en el nombre de un archivo no lo hace sensible, y salía.
- **Para frenar se mira la ruta entera**, no sólo la carpeta inmediata: `Salud/2026/hoja.pdf`.
- **Lo de dentro o la copia que también podría salir no reserva.** Un paquete con un contrato dentro sale;
  con algo reservado dentro, no.
- **Gana el último gesto.** Marcar un archivo o su carpeta después de liberarlo lo reserva; liberarlo
  después de marcarlo lo suelta. A la misma hora, reservado.
- **Lo tachado no se abre desde Aetheris** (`--abrir`, `--revelar`): el original lleva los números.

## Antes de encenderla

Con bibliotecas inventadas y una base aislada (`OBRAIN_DB`), nunca con la de JP:

- Un documento con dos IBAN y un DNI, uno de ellos entre dos fragmentos: no sale ninguno.
- Una nómina y un informe médico con nombres que no los delatan y un DNI dentro: no cruzan.
- Un archivo llamado «nómina» con un IBAN, que el log apunta como `contenido:iban`: no cruza.
- Buscar un IBAN que está en un documento tachado: ningún resultado lo confirma.
- La copia, leída byte a byte, no contiene un nombre, una ruta ni un texto de lo reservado.
- Marcar un documento y volver a armar la copia: ya no está.
- La batería de ataques de Aetheris contra la puerta en la cuarta posición.

Las cuatro primeras y la de marcar están en `core/obrain-api/tests/puerta_tachado.rs`. Falta la batería de
Aetheris: hasta que pase, la cuarta posición no se enciende. Las de la copia llegan con ella.

Cada prueba tiene que fallar si se quita la regla que comprueba.
