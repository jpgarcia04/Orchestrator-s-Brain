# ADR-0046 — El respaldo se recuerda, avisa y, si lo pides, se hace solo

- **Estado:** Propuesta (2026-12-02, desde el proyecto Ecosistema). Tercera pieza de la 0.0.7 que JP
  aprobó para meter sus documentos reales; queda aceptada si fusiona el PR que la construye.
- **Fecha:** 2026-12-02
- **Completa:** los respaldos consistentes ([RESPALDOS-CONSISTENTES](../RESPALDOS-CONSISTENTES-20261020.md))
  y la restauración controlada ([RESTAURACION-CONTROLADA](../RESTAURACION-CONTROLADA-20261021.md)). No
  cambia cómo se crea, verifica o restaura un respaldo.
- **Toca:** `core/obrain-api/src/agenda_respaldo.rs`, `obrain respaldar`, los comandos de Tauri
  `respaldo_crear`, `respaldo_estado` y `respaldo_programar`, la pestaña «Respaldos y restauración» y el
  Inicio.

## Contexto

Respaldar funciona y es seguro, pero sólo cuando la persona pulsa el botón, y nada guardaba cuándo fue
la última vez. Con los documentos reales dentro, lo que se pierde si la base se estropea no son los
documentos (Brain nunca los toca), sino el trabajo hecho encima: marcas de sensibilidad, colecciones,
fechas corregidas. Eso crece con el uso, y un respaldo que depende de acordarse acaba sin hacerse.

## Opciones

1. **Nada.** El botón ya está.
2. **Sólo recordar y avisar.** Apuntar el último respaldo y avisar cuando pase mucho.
3. **Recordar, avisar y, si la persona lo enciende, respaldar solo al abrir la app** en una carpeta que
   elige, cada cierto número de días.
4. **Respaldar en segundo plano** con un servicio o una tarea programada de Windows.

## Decisión

**La opción 3.** La 4 queda fuera: Brain no corre cuando la app está cerrada (ADR-0024).

- **Lo que se apunta**, en la tabla `seguridad` (ajustes, no conocimiento: no va al log y va cifrado con
  la base): el último respaldo hecho (cuándo y en qué carpeta), el último intento que falló (cuándo y por
  qué) y, si está encendido, la carpeta y los días del automático. Lo apuntan el botón «Crear respaldo»,
  `obrain respaldar` y el automático. Un valor que no se entiende cuenta como si no hubiera respaldo: se
  avisa de más, nunca de menos.
- **El aviso:** en el Inicio, sólo con algo en la bóveda, si nunca hubo un respaldo, si el último tiene
  más de 30 días o si el último intento falló. «Ver respaldos» abre la pestaña de respaldos. Ahí se ve
  siempre la fecha del último, su carpeta y el último fallo.
- **El automático:** apagado de fábrica. Se enciende eligiendo cada cuánto (un día, 7 o 30) y la
  carpeta, con el diálogo del sistema (el webview no manda rutas). Con la app abierta, después de la
  primera actualización al abrirla, o al encenderlo, si han pasado sus días desde el último respaldo se
  hace uno en una subcarpeta nueva (`obrain-respaldo-<segundos>`, como el botón), con la misma
  verificación. Comparte el candado de la restauración: nunca corren a la vez. Al terminar avisa a la
  ventana para que refresque lo que enseña.
- **Si la carpeta no está** (un disco externo desconectado), no se crea vacía en su sitio: se apunta el
  fallo y el Inicio lo dice. Se vuelve a intentar al abrir la app otra vez.
- **Nada se borra.** Cada respaldo es una carpeta nueva y los viejos se quedan hasta que la persona los
  quite. Con una base de decenas de megas, uno por semana ocupa poco; si un día pesa, la retención es una
  decisión aparte, no un efecto de esta.

## Consecuencias

- La persona sabe cuándo fue su último respaldo y, si lo enciende, no tiene que acordarse.
- Recomendar otro disco es lo correcto (si falla el de la laptop, el respaldo sigue), pero no se exige:
  un respaldo en el mismo disco protege igual de una base estropeada o de un error.
- El respaldo sigue sin copiar los documentos originales, y la pestaña lo sigue diciendo.
- Restaurar un respaldo trae también lo que ese respaldo tenía apuntado como «último respaldo».
