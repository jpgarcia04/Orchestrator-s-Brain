# ADR-0044 — Lo que no pude leer: una vista con cada documento que no entró en la búsqueda, y por qué

- **Estado:** Propuesta (2026-12-02, desde el proyecto Ecosistema). JP la aprobó como primer paso para
  meter sus documentos reales; queda aceptada si fusiona el PR que la construye. Sale en la 0.0.7, junto
  con lo demás de esa versión, para reinstalar una sola vez.
- **Fecha:** 2026-12-02
- **Completa:** [ADR-0022](0022-ocr-local-con-el-de-windows.md) (lo que el OCR no lee) y la publicación
  segura durante la indexación ([investigación](../INVESTIGACION-PUBLICACION-INDEXACION.md)). No cambia
  qué se lee, qué se publica ni la sensibilidad.
- **Toca:** `core/obrain-api/src/sin_leer.rs`, `IndexReport::unread`, la orden `obrain sin-leer`, el
  comando `sin_leer` de Tauri y la vista `ui/src/vistas/SinLeer.svelte`.

## Contexto

JP empieza a meter documentos reales. Con ellos llegan los casos que la biblioteca de pruebas no tiene:
un estado de cuenta en PDF con contraseña, un acta escaneada en la que el OCR no encuentra texto, un
contrato que OneDrive tiene «sólo en línea», un `.doc` viejo. Ninguno sale al buscar. La extracción ya
deja escrito cómo acabó cada archivo (`extraction_status`, `availability`, el tamaño), y la vista previa
lo dice, pero de uno en uno: con cientos de documentos nadie abre cada ficha, y lo que se nota es que
una búsqueda no encuentra algo que sabes que está.

Al construirlo salió algo peor: **una extracción fallida no se publica nunca** (no se pudo clasificar su
contenido, así que se queda protegida, por diseño), y por eso no sale en el explorador, ni en la
búsqueda, ni en Recientes. El PDF con contraseña era invisible en toda la app.

## Opciones

1. **Nada.** La vista previa de cada documento ya dice por qué no tiene texto. No alcanza: hay que
   saber qué documento abrir, y el que falló ni siquiera se puede abrir.
2. **Un aviso en el informe de indexar** con el número. Dice que hay algo, no qué ni qué hacer.
3. **Una vista con la lista, agrupada por motivo**, y el número en el informe y en la barra lateral.

## Decisión

**La opción 3.**

- **Qué cuenta como «sin leer»:** un archivo de una biblioteca, con ruta vigente, cuyo texto no está en
  el índice. El motivo sale de lo que ya hay en el log, en el orden en que la extracción decide: si ya
  tiene texto (`ok`) no sale, aunque después se haya ido a la nube, porque su texto se sigue encontrando;
  si no, formato que no se sabe leer, disponibilidad (en la nube, fuera de línea o una etiqueta que no
  se reconoce), más de 32 MB, y por fin el estado de la extracción: falló, se abrió y no dio texto (un
  escaneo, o una foto: van en grupos aparte, porque en una bóveda también hay fotos que no son
  documentos), no era texto, o todavía no se ha leído. Lo que es texto de máquina (`minified`,
  `wordlist`) se deja fuera del índice a propósito y no es un fallo: no sale.
- **Qué no sale:** lo que está en la papelera (ya tiene su vista), y lo que espera resolver su identidad
  o clasificarse en la pasada en curso, que no se enseña en ninguna parte hasta que se publica.
- **Lo que falló, sí, con la ficha cerrada.** Sale con su nombre y su ruta, que son visibles por diseño
  aunque sea sensible o haya PIN (ADR-0021), y nada más: no se abre la vista previa, ni el archivo, ni se
  revela en el Explorador, porque la apertura exige una versión publicada con su hash y eso no cambia
  aquí. Se ve la ruta entera para encontrarlo a mano.
- **Cómo se enseña:** en la barra lateral, «Sin leer» con su cuenta, sólo si hay algo. La vista los
  agrupa de lo más urgente (falló, escaneos) a lo que menos (fotos, formatos), y cada grupo dice qué pasó
  y qué puede hacer la persona: guardarlo como PDF, marcarlo «Mantener siempre en este dispositivo», un
  escaneo más nítido. Un clic abre la vista previa, como en la Papelera.
- **Dónde más:** el informe de `indexar` cuenta el total (`unread`, no los de esa pasada: lo que importa
  es cuántos quedan) y `obrain sin-leer` los lista agrupados en la terminal.
- **No abre nada ni escribe nada.** Es una lectura del log en una instantánea.

## Consecuencias

- Lo que no entró en la búsqueda se ve de un vistazo, con qué hacer, y lo que falló deja de ser
  invisible.
- Una carpeta con muchas fotos que no son documentos llena el grupo «Fotos sin texto». Va al final y
  agrupado para que no tape lo demás; si molesta, la respuesta es esconder esa carpeta (pendiente en el
  §10 del maestro), no esconder el grupo.
- El motivo de un fallo es genérico («dañado, con contraseña o cambió mientras lo leía»): el error
  concreto no se guarda en el log. Si hace falta distinguirlos, el siguiente paso es guardar una causa
  tipada al escribir `failed`, no adivinarla al enseñarla.
- Pendiente, si JP lo pide: «Mostrar en el Explorador» para lo que falló, que necesita decidir cómo
  revelar una versión sin publicar sin aflojar la regla del hash.
