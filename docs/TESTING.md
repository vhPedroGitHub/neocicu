# Pruebas de verificación del simulador

Guía de fixtures *golden*, pruebas de propiedades del solver DC, contraste con
**ngspice** e informe de cobertura *report-only*. T-009 dispone de propiedades
deterministas, dos referencias DC consumidas por Rust, contraste ngspice en CI y
un informe de cobertura publicado como artefacto sin umbral. El porcentaje mide
sólo código ejecutado por estos tests; no cubre análisis aún no implementados.

## 1. Objetivo y alcance

- Fixtures reproducibles + esta guía. **Ninguna prueba ficticia**: no hay test
  que compare un valor consigo mismo ni que pase siempre.
- El solver DC de `crates/sim-core` consume las referencias analíticas del
  divisor y del circuito Norton (`linear_dc.rs`, ambos backends en el segundo),
  y `dc_properties.rs` comprueba 128 redes deterministas serie/paralelo:
  solución analítica, Kirchhoff, permutaciones de ID, signos y escalado. Los
  fixtures RC se contrastan con ngspice real mediante `tests/verify_ngspice.py`.
- `scripts/coverage.sh` genera un informe de cobertura (texto, LCOV, HTML y
  `llvm-cov.stderr`) con las herramientas LLVM del toolchain activo/stable, sin
  dependencias Cargo nuevas ni red al ejecutarse. Un job de CI separado hace
  `cargo fetch --locked` antes del script y sube sólo esos archivos de informe;
  no hay umbral ni gate. La medición se documenta en §11.
- Quedan pendientes más fixtures (AC, DC sweep, noise, `.model`/`.subckt`,
  Monte-Carlo). No se afirma cobertura de código para análisis no implementados.

## 2. Dónde viven las cosas

- `tests/fixtures/<nombre>/` — datos puros: netlists SPICE `.cir` + referencias
  `expected.json` / `expected.csv`. Sin `.rs`; la raíz del workspace no tiene
  `[package]`, así que cargo ignora este directorio. Los tests Rust leen los
  JSON con `include_str!` desde `crates/sim-core/tests/`.
- Referencias **analíticas** para elementos ideales; verificadas
  independientemente con aritmética en coma flotante (doble precisión), nunca
  regeneradas desde la salida del solver. El verificador opcional siguiente
  permite contrastarlas con ngspice instalado.

## 3. Fixtures incluidos

### `tests/fixtures/divider/` — divisor resistivo (DC, `.op`)

- Netlist `divider.cir`: `V1` DC **10 V**, `R1` **1 kΩ** (`in`→`out`), `R2`
  **3 kΩ** (`out`→GND). Sin parásitos. Análisis `.op`.
- Referencia `expected.json`. Solución analítica exacta:
  - `V(in) = 10 V`
  - `V(out) = V1 · R2 / (R1 + R2) = 10 · 3000 / 4000 = 7.5 V`
  - `I(R1) = I(R2) = V1 / (R1 + R2) = 2.5 mA`
  - potencia total `P = V1² / (R1 + R2) = 25 mW`

### `tests/fixtures/norton/` — fuente Norton con carga resistiva (DC, `.op`)

- Netlist `norton.cir`: `I1` **3 mA** desde el nodo `0` hacia el nodo `a`
  (convención SPICE: corriente del primer nodo al segundo), `R1` **2 kΩ**
  (`a`→`b`), `R2` **4 kΩ** (`a`→`0`), `R3` **6 kΩ** (`b`→`0`). Análisis
  `.op`, sin parásitos.
- Referencia `expected.json` obtenida por análisis nodal independiente:
  - `V(b) = V(a) · R3 / (R1 + R3)`; `V(a) = I1 / (1/R2 + 1/(R1 + R3))`.
  - `V(a) = 8 V`, `V(b) = 6 V`.
  - `I(R1) = 1 mA` (`a`→`b`), `I(R2) = 2 mA` (`a`→`0`),
    `I(R3) = 1 mA` (`b`→`0`), rama de `I1` = `+3 mA` (`0`→`a`).
  - potencia disipada total `P = I1² · R2 · (R1 + R3) / (R1 + R2 + R3)
    = 24 mW`, igual a `V(a) · I_source`; se compara con tolerancia propia en
    vatios (`power_abs=1e-9 W`), no con la de tensión (§6).
- `linear_dc.rs` consume este fixture con los backends `Sparse` y `Dense` y
  comprueba tensiones, corrientes, KCL en ambos nodos, KVL en los dos bucles,
  potencia y residuales. El JSON no se genera desde el solver.

### `tests/fixtures/rc/` — circuito RC serie (transitorio, `.tran`)

- Netlist `rc.cir`: `V1` `PULSE(0 1 0 10u 10u 1 2)` (rampa lineal
  **0→1 V en 10 µs**, con subida y bajada explícitas; la bajada ocurre
  fuera de la ventana simulada),
  `R1` **1 kΩ** (`in`→`out`), `C1` **1 µF** (`out`→GND), `IC=0`, `uic` (no se
  calcula punto de operación DC; `Vc(0)=0`). Constante de tiempo
  **`τ = R·C = 1 ms`**. `.tran tstep=10us tstop=5ms tstart=0 tmax=10us uic`.
- Referencia `expected.json` + muestras `expected.csv`, calculadas a partir de
  la solución analítica independiente. Con `T=10 µs`, `V=1 V` y `τ=R1*C1`:
  - Para `0 <= t <= T`: `Vin=V*t/T`,
    `Vout=V/T*(t-τ*(1-exp(-t/τ)))`.
  - Para `t >= T` dentro de la ventana: `Vin=V`,
    `Vout=V-(V-Vout(T))*exp(-(t-T)/τ)`.
  - `I(R1)=(Vin-Vout)/R1`, en sentido `in→out`. En `t=0` las tres
    magnitudes son cero; `Vout(T)=0.004983374916805357 V`. Las dos ramas
    son continuas en `T`. No se usa aquí la respuesta de escalón ideal.
- Muestras analíticas en `t = 0, τ, 2τ, 3τ, 4τ, 5τ` = `0, 1, 2, 3, 4, 5 ms`;
  no se presupone que ngspice incluya exactamente esos tiempos. CSV:
  `time_s,v_in_V,v_out_V,i_r1_A`.

## 4. Unidades

- **SI** en todo: segundos `s`, voltios `V`, amperios `A`, ohmios `Ω`, faradios
  `F`, vatios `W`. Los nombres de campos en JSON/CSV llevan la unidad
  (`time_s`, `v_out_V`, `i_r1_A`, `R1` en Ω, `C1` en F). Sin unidad = base SI.
- **Sufijos SPICE** numéricos: `T=1e12, G=1e9, meg=1e6, k=1e3, m=1e-3, u=1e-6,
  n=1e-9, p=1e-12, f=1e-15`. **`m` = mili, no mega**; mega es `meg`. `k` para
  kilo. Los fixtures usan `1k`, `3k`, `1u`.
- Ningún factor de escala oculto; `expected.*` lista los parámetros en SI.

## 5. Convenciones de signo

- `V(nodo)` = tensión del nodo respecto a tierra `0`. `V(in)`, `V(out)`.
- Corriente **convencional** (carga positiva). En resistencias, de primer
  terminal listado a segundo (`R1 in out` ⇒ `in→out`).
- **Fuente de tensión:** SPICE reporta la corriente de rama **entrando en el
  terminal `+`** (ngspice `i(v1)` / `v1#branch`); una fuente que *entrega*
  corriente reporta valor **negativo**. P. ej. divisor: `i(v1) = -2.5 mA`;
  `i_r1_A` en el CSV de RC es corriente `in→out` (entrando en `out` desde `in`)
  y tiene signo **opuesto** a `i(v1)`. Convención a re-verificar por solver.
- Fixtures no dependen de ninguna otra convención; `uic` fija `Vc(0)=0`
  explícitamente en RC.

## 6. Tolerancias (justificación)

Regla de comparación combinada (no igualdad exacta de `f64`):

```
|a - b| <= tol_abs + tol_rel * max(|a|, |b|)
```

Cuatro niveles distintos; no mezclar:

1. **`analytic_vs_numeric`** — referencia analítica exacta vs solver numérico.
   - El error sale solo de la solución numérica.
   - **DC `.op`:** sistema lineal pequeño (2 incógnitas en divisor, 3 en
     Norton), resuelto salvo redondeo `f64` (~1e-12) y tolerancia de
     convergencia. Divisor/Norton propuesto:
     `tol_abs(V)=1e-9, tol_rel=1e-9; tol_abs(I)=1e-12, tol_rel=1e-9`.
     Norton declara además `power_abs(W)=1e-9, power_rel=1e-9` para
     `P_total`; la potencia se compara con esa tolerancia en vatios, **no**
     con la tolerancia de tensión.
   - **Transitorio RC:** error = **discretización temporal + convergencia**.
     Discretización `O(tmax)` en el peor caso; se reduce bajando `tmax`. La
     exponencial es suave y se muestrea con paso `10 µs` y `τ=1 ms`. Propuesto:
     `tol_abs(V)=1e-3, tol_rel=1e-3; tol_abs(I)=1e-6, tol_rel=1e-3`;
     reducir `tmax` para apretar.
   - Los números son **umbrales ya usados por los tests Rust** del solver de Neocicu,
     sin una medición global de error fuera de los casos cubiertos.
2. **`golden_same_version`** — *golden* vs re-ejecución **misma versión** +
   misma entrada + mismos ajustes. Salida determinista ⇒ coincide salvo
   formateo. `tol_abs(V)=1e-9, tol_abs(I)=1e-12` (más laxo si el formato de
   salida trunca dígitos). Detecta **cambios**, no demuestra **corrección**.
3. **`vs_ngspice`** — analítico vs ngspice (contraste independiente). Sugerido
   `1e-3 abs / 1e-3 rel` en `V`, `1e-6 abs / 1e-3 rel` en `A`; ajuste por
   tolerancias de convergencia de ngspice y por `tmax`. Ver §8.
4. **Convergencia interna del solver** (`reltol`, `vntol`, `abstol`, `chgtol`,
   `trtol`, paso temporal) — del solver, no de estos fixtures; siguiente etapa.

**Por qué estas magnitudes.** Error numérico ~ precisión máquina (`1e-12`) +
tolerancia de convergencia + error de paso (`O(tmax)`); se fija tolerancia con
margen sobre el error estimado y se separa comparación **analítica** (corrección)
de **golden** (regresión). ngspice por defecto usa `reltol=1e-3`, `vntol=1e-6`,
`abstol=1e-12`, `chgtol=1e-14`, `trtol=7` (verificar con tu versión); `.op`
lineal es exacto a precisión impresa. Las tolerancias exactas quedan en
`expected.json` (`tolerances`) por fixture.

**Nunca** comparar un valor contra sí mismo ni contra salida del propio solver
sin validarla independientemente.

## 7. Pruebas de integración / golden (receta corta)

1. **Caso pequeño** + referencia **analítica** si existe; si no, *golden*
   validado por revisión + contraste independiente.
2. **Reproducible:** entradas fijas, sin azar (semilla fija si hay aleatoriedad;
   aquí no la hay), `IC`/`uic` explícitos, sin timestamps, ASCII + LF, versionado
   en git. Paso temporal fijo (`tmax`) y muestras en tiempos exactos.
3. **Comparar con tolerancias explícitas** (§6); no igualdad de floats; no
   tests que siempre pasen.
4. **Separar regenerar de verificar.** *Verificar:* comparar salida vs
   `expected.*`. *Regenerar golden:* comando documentado; **revisar el `diff`
   en PR**; nunca actualizar goldens a ciegas; entender por qué cambió. Un
   golden autogenerado por el propio sistema solo detecta regresiones, no
   corrección ⇒ combinar con referencia analítica + contraste ngspice.
5. **Con solver:** tests Rust en `crates/sim-core/tests/` leen
   `tests/fixtures/…`, ejecutan el solver y comparan con tolerancia;
   `cargo test`. `linear_dc.rs` consume `divider` y `norton`;
   `dc_properties.rs` añade una familia determinista con semilla fija.
   Determinismo obligatorio.
6. **Cobertura:** `scripts/coverage.sh` (§11) ejecuta la misma batería con
   instrumentación LLVM y escribe texto, LCOV, HTML y los avisos de llvm-cov
   en un subdirectorio único `target/coverage/run-*/`. El job de CI publica
   sólo esos archivos como artefacto, sin umbral y sin modificar
   `cargo test --workspace`.
7. **Verificación completa** (AGENTS.md):

   ```sh
   cargo fmt --all --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```

## 8. Contraste con ngspice

Requiere Python 3 estándar y ngspice en `PATH`; no instala nada ni usa red.
Desde la raíz:

```sh
python3 -m unittest discover -s tests -p 'test_verify_ngspice.py'
python3 tests/verify_ngspice.py
```

En CI, `.github/workflows/ci.yml` usa `ubuntu-24.04` y fija el paquete
`ngspice=42+ds-3build1` (`ngspice-42` verificado en la salida de `--version`)
para ejecutar ambos comandos. El job no usa secretos y tiene permisos
`contents: read`.

El segundo comando imprime la versión completa y devuelve **0** para contraste
superado, **1** para error o discrepancia y **2** si falta ngspice (o se
invoca incorrectamente). La ausencia no es una verificación superada. Los tests
unitarios no necesitan ngspice y no constituyen un contraste real.

El script solo selecciona los dos netlists versionados, sin aceptar rutas de
usuario; copia cada uno a un directorio temporal, añade instrucciones de
control para `wrdata` y ejecuta ngspice en batch con timeout de 30 s. No modifica
los fixtures. Compara tensiones y corrientes del divisor con `expected.json`
y las muestras RC con `expected.csv`, aplicando `vs_ngspice` de cada JSON.
La corriente de la fuente se invierte para expresar corriente suministrada;
la corriente de R2 se deriva de V(out) y R2. El verificador Python no compara
potencia: los fixtures que contrasta (divisor y RC) no declaran tolerancia de
potencia; Norton sí la declara y se comprueba en el test Rust (§6). El
transitorio se interpola linealmente sin
extrapolar. Si existe una muestra exacta `t=0`, se compara con el CSV. Si no,
se informa explícitamente de su ausencia y se comprueba la primera muestra
real, que debe estar en `0 < t <= rise_time` (10 µs), contra la respuesta
analítica de la rampa declarada en ese instante y con las mismas tolerancias.
No se inventa una muestra `t=0`; las muestras posteriores se comparan con el
CSV. Se conservan las tolerancias previas.

**Contraste observado:** ngspice 47 (compilado 2026-08-19) supera el
verificador completo; la primera muestra UIC es `t=0.1 µs`, y a `1 ms`
`V(out)=0.630274427779 V` frente a la referencia analítica
`0.630275014940 V` (error aproximado `5.87e-7 V`).

No sustituye la referencia analítica ni prueba el solver de Neocicu. Para
afirmar un contraste registrar ejecución, versión y resultado; las tolerancias
son propuestas y una discrepancia requiere investigación, no regeneración ciega.

## 9. Regeneración de referencias

- **Analítico:** recalcular fórmulas (§3); **no** copiar salida del propio
  solver sin validar independientemente (evita *tests que se validan a sí
  mismos*).
- **Golden ngspice (opcional, futuro):** versión ngspice fijada; comando
  documentado; `diff` revisado; no actualizar a ciegas.
- Mantener `expected.*` estables; `LF`, sin timestamps; versionar en git.

## 10. Estado verificado de T-009

- Analíticos verificados independientemente del simulador: divisor `V(out)`
  `=7.5`, `I=2.5 mA`, `P=25 mW`; Norton `V(a)=8 V`, `V(b)=6 V`,
  `I(R1)=I(R3)=1 mA`, `I(R2)=2 mA`, `P=24 mW`; RC con las fórmulas por tramos
  de §3 y precisión decimal de 40 dígitos. Las pruebas verifican continuidad
  y CSV, y las referencias DC (netlists + analítica) se comprueban con
  KCL/KVL y residuales; no se almacena salida del solver como golden.
- `cargo test --workspace` incluye `linear_dc.rs` (divisor + Norton, con
  `Sparse` y `Dense`), `sparse_dc.rs` y `dc_properties.rs` (128 casos con
  semilla fija); el verificador Python tiene seis pruebas sin ngspice.
- Contraste real: ngspice 47 supera localmente el verificador completo con
  tolerancias sin relajar; CI usa `ngspice=42+ds-3build1` en Ubuntu 24.04
  (§8). La disponibilidad local de ngspice sigue dependiendo del entorno.
- Informe de cobertura generado por `scripts/coverage.sh` (§11) y publicado
  como artefacto por un job de CI separado, sin umbral ni gate.

## 11. Informe de cobertura (report-only)

Preparación única para el toolchain activo/stable (`rust-toolchain.toml` no
fija `channel`; el MSRV se declara en `Cargo.toml`):

```sh
rustup component add llvm-tools-preview
```

Generación (sin red; el script usa `cargo test --offline --workspace
--all-features` con `-C instrument-coverage` y las herramientas LLVM del propio
`rustc`):

```sh
scripts/coverage.sh
```

Salidas en `target/coverage/run-XXXXXXXX/` (ignorado por git): `report.txt`
(tabla llvm-cov), `lcov.info`, `html/index.html`, `test.log`,
`llvm-cov.stderr` (avisos reales de `report`/`export`/`show`), los binarios y
los profiles de esa ejecución. El script imprime `COVERAGE_RUN_DIR=…` para que
el job de CI seleccione ese directorio y suba **sólo** los archivos de informe,
nunca `target/`, binarios ni profiles. Cada invocación crea su directorio con
`mktemp` y usa un `CARGO_TARGET_DIR` exclusivo: **no se elimina ni se
sobrescribe nada preexistente**. `NEOCICU_COVERAGE_DIR` solo puede nombrar un
directorio no symlink dentro del repositorio (ni la raíz, ni `$HOME`, ni
`.git`); cualquier valor inseguro se rechaza antes de crear nada. Un valor
personalizado dentro del repo puede no estar ignorado por git: no lo versiones.
Los perfiles de compilación se escriben en `profiles-compile/` y no se fusionan;
solo se agregan los de ejecución en `profiles-runtime/`. El informe excluye
dependencias y `std`, incluye también los archivos `crates/*/tests/*.rs` y los
`main.rs` sin prueba de su función `main` aparecen al 0 %. Ningún fixture se
borra ni se reescribe.

Medición local de T-009 (2026-11-29, `rustc 1.97.0`, `llvm-cov
22.1.6-rust-1.97.0-stable`, rama `feature/t-009-testing-infra`, todos los tests
en verde): **92,61 % de regiones** (11520/12439 cubiertas), **91,82 % de
funciones** (584/636 ejecutadas) y **93,75 % de líneas** (6528/6963 cubiertas)
en el total del workspace. Para `sim-core/src` el informe muestra 482/489
líneas cubiertas (98,57 %). llvm-cov emitió además `warning: 3 functions have
mismatched data`; con `--dump` se identificaron tres `hash-mismatch` con hash
`0x0` en símbolos de la dependencia `tracing_core` (`LevelFilter::current` dos
veces y una comparación `le` entre `Level` y `LevelFilter`), excluidos del
informe por el filtro de rutas; no aparece ninguna función de `crates/`.
llvm-cov no puede atribuir los contadores de esas funciones, por lo que estas
cifras son una medición puntual y no una garantía de cobertura completa. El
aviso se conserva en `llvm-cov.stderr`, sin silenciarlo ni presentarlo como
gate. Estas cifras no son un umbral; el job de CI publica la medición del
toolchain de ese run y el resultado puede cambiar con el código o el toolchain.
El porcentaje describe código ejecutado por la batería actual del workspace; no
implica cobertura ni disponibilidad de análisis no implementados (no lineal,
transitorio, AC, digital, MCU o 3D).
