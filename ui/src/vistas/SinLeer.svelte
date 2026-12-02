<!--
  Sin leer (ADR-0044): los documentos de tu bóveda que no entraron en la
  búsqueda, y por qué.

  Un PDF con contraseña, un escaneo en el que el OCR no vio nada o un archivo
  de OneDrive que sólo está en la nube no salen al buscar. La vista previa de
  cada uno ya lo decía, pero nadie abre cien fichas: aquí salen juntos,
  agrupados por motivo, con qué puedes hacer. Sólo lee lo que obrain ya sabe;
  no abre ningún archivo. Un documento que falló al leerse no se publica (no se
  pudo clasificar su contenido), así que su ficha sigue cerrada: sale con su
  nombre y su ruta, y nada más.
-->
<script lang="ts">
  import Lock from "@lucide/svelte/icons/lock";
  import Tipo from "../componentes/Tipo.svelte";
  import { app } from "../lib/app.svelte";
  import { sinLeer } from "../lib/nucleo";
  import type { Motivo, SinLeer } from "../lib/nucleo";
  import { nombreBonito, tipoDe, tituloDe } from "../lib/nombres";

  let filas = $state<SinLeer[] | null>(null);

  $effect(() => {
    void app.version;
    sinLeer()
      .then((s) => (filas = s))
      .catch(() => (filas = []));
  });

  const TITULOS: Record<Motivo, string> = {
    fallo: "No pude abrirlos",
    escaneo_sin_texto: "Escaneos sin texto",
    en_la_nube: "Sólo en la nube",
    estado_desconocido: "En un estado que no reconozco",
    demasiado_grande: "Demasiado grandes",
    no_es_texto: "No eran texto",
    pendiente: "Todavía sin leer",
    foto_sin_texto: "Fotos sin texto",
    formato: "Formatos que aún no leo",
  };

  /** El núcleo ya los manda ordenados por motivo: se cortan en grupos. */
  const grupos = $derived.by(() => {
    const out: { motivo: Motivo; explicacion: string; filas: SinLeer[] }[] = [];
    for (const f of filas ?? []) {
      const ultimo = out[out.length - 1];
      if (ultimo && ultimo.motivo === f.motivo) ultimo.filas.push(f);
      else out.push({ motivo: f.motivo, explicacion: f.explicacion, filas: [f] });
    }
    return out;
  });

  function cuantos(n: number): string {
    return n === 1 ? "1 documento" : `${n} documentos`;
  }
</script>

<div class="sin-leer entra">
  <div class="titulo">
    <h1 class="titular">Sin leer</h1>
    <p>
      Lo que está en tu bóveda pero no sale al buscar, y por qué. Siguen en sus carpetas y obrain no los toca: si
      arreglas uno, se lee solo en la siguiente actualización.
    </p>
  </div>

  {#if filas && filas.length === 0}
    <p class="nada">Todo lo de tu bóveda está leído.</p>
  {:else if filas}
    {#each grupos as g (g.motivo)}
      <section class="grupo" aria-label={TITULOS[g.motivo]}>
        <div class="cabeza-grupo">
          <h2 class="rotulo">{TITULOS[g.motivo]} <span class="tenue">· {cuantos(g.filas.length)}</span></h2>
          <p class="pista">{g.explicacion}</p>
        </div>
        <div class="lista">
          {#each g.filas as f (f.id)}
            {@const t = tituloDe(f.label)}
            {@const en = f.folder ? `en ${nombreBonito(f.folder)}` : ""}
            {#if f.previewable}
              <button
                class="fila abre hov-fondo"
                class:elegida={app.seleccion === f.id}
                onclick={() => app.ver(f.id)}
                title={f.path}
              >
                <span class="primera">
                  {#if f.sensitivity !== "normal"}<Lock size={15} />{:else}<Tipo tipo={tipoDe(f.label)} />{/if}
                  <span class="texto">
                    <span class="nombre">{t.titulo}</span>
                    <span class="tenue">{en}</span>
                  </span>
                </span>
              </button>
            {:else}
              <div class="fila cerrada" title={f.path}>
                <span class="primera">
                  {#if f.sensitivity !== "normal"}<Lock size={15} />{:else}<Tipo tipo={tipoDe(f.label)} />{/if}
                  <span class="texto">
                    <span class="nombre">{t.titulo}</span>
                    <span class="tenue ruta">{f.path}</span>
                  </span>
                </span>
              </div>
            {/if}
          {/each}
        </div>
      </section>
    {/each}
  {/if}
</div>

<style>
  .sin-leer {
    display: flex;
    flex-direction: column;
    gap: 28px;
    padding: 32px 36px 44px;
  }
  .titulo {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-width: 680px;
  }
  .titulo h1 {
    font-size: 42px;
  }
  .titulo p,
  .nada,
  .tenue,
  .pista {
    color: var(--tenue);
  }
  .grupo {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .cabeza-grupo {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-width: 680px;
  }
  .cabeza-grupo h2 {
    margin: 0;
  }
  .cabeza-grupo h2 .tenue {
    font-weight: 400;
  }
  .pista {
    margin: 0;
    font-size: 13px;
  }
  .tenue {
    font-size: 13px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .lista {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--linea);
    border-radius: 14px;
    overflow: hidden;
    background: var(--tarjeta);
  }
  .fila {
    display: flex;
    align-items: center;
    padding: 11px 20px;
    border-bottom: 1px solid var(--linea);
    text-align: left;
    min-width: 0;
  }
  .fila:last-child {
    border-bottom: 0;
  }
  .fila.elegida {
    background: var(--sel);
  }
  .primera {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
    color: var(--tenue);
  }
  .texto {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .nombre {
    color: var(--tinta);
    font-size: 14.5px;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ruta {
    font-family: var(--mono);
    font-size: 12px;
    user-select: text;
  }
</style>
