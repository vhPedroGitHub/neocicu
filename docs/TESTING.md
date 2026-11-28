# Pruebas de verificación del simulador

Guía corta de pruebas de integración / *golden* y contraste con **ngspice**.
Tarea **T-009** ("primer tramo de infraestructura de pruebas"): dejar la base de
verificación **antes** de que exista el solver. Este documento no añade
funcionalidad al simulador.

## 1. Objetivo y alcance

- Fixtures reproducibles + esta guía. **Ninguna prueba ficticia**: no hay test
  que compare un valor consigo mismo ni que pase siempre. Como aún no existe
  solver, ningún test Rust consume estos fixtures todavía; `cargo test
  --workspace` sigue verde sin cambios en `crates/`.
- Cambios de T-009 limitados a `tests/` y `docs/TESTING.md`. No se tocan
  `Cargo.lock`, workflows, `crates/` ni el tablero (`tasks/`). **T-009 no se
  cierra** aquí.
- Lo que queda para la **siguiente etapa** (no T-009): propiedades del solver
  (linealidad, convergencia, orden de convergencia, conservación,
  determinismo/reproducibilidad, robustez), *property-based testing*,
  cobertura, más fixtures (AC, DC sweep, noise, `.model`/`.subckt`, MC) y
  contraste automático con ngspice en CI.

## 2. Dónde viven las cosas

- `tests/fixtures/<nombre>/` — datos puros: netlists SPICE `.cir` + referencias
  `expected.json` / `expected.csv`. Sin `.rs`; la raíz del workspace no tiene
  `[package]`, así que cargo ignora este directorio. Nada aquí se compila.
- Referencias **analíticas** para elementos ideales; verificadas
  independientemente con aritmética en coma flotante (doble precisión). El
  verificador opcional siguiente permite contrastarlas con ngspice instalado.

## 3. Fixtures incluidos

### `tests/fixtures/divider/` — divisor resistivo (DC, `.op`)

- Netlist `divider.cir`: `V1` DC **10 V**, `R1` **1 kΩ** (`in`→`out`), `R2`
  **3 kΩ** (`out`→GND). Sin parásitos. Análisis `.op`.
- Referencia `expected.json`. Solución analítica exacta:
  - `V(in) = 10 V`
  - `V(out) = V1 · R2 / (R1 + R2) = 10 · 3000 / 4000 = 7.5 V`
  - `I(R1) = I(R2) = V1 / (R1 + R2) = 2.5 mA`
  - potencia total `P = V1² / (R1 + R2) = 25 mW`

### `tests/fixtures/rc/` — circuito RC serie (transitorio, `.tran`)

- Netlist `rc.cir`: `V1` `PULSE(0 1 0 0 0 1 2)` (referencia analítica
  para un escalón ideal **0→1 V en `t=0`**; ngspice usa una rampa, ver §8),
  `R1` **1 kΩ** (`in`→`out`), `C1` **1 µF** (`out`→GND), `IC=0`, `uic` (no se
  calcula punto de operación DC; `Vc(0)=0`). Constante de tiempo
  **`τ = R·C = 1 ms`**. `.tran tstep=10us tstop=5ms tstart=0 tmax=10us uic`.
- Referencia `expected.json` + muestras `expected.csv`. Solución analítica
  exacta para `t ≥ 0`:
  - `V(in, t) = 1 V`
  - `V(out, t) = 1 - exp(-t / τ)`; `V(out,0)=0`, `V(out,τ)=0.6321205588285577`,
    `V(out,∞)=1 V`
  - `I(R1, t) = (Vin - V(out)) / R1 = exp(-t / τ) / R1`; `I(0⁺)=1 mA`, `I(∞)=0`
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
   - **DC `.op`:** red 2×2 lineal; sistema lineal resuelto exacto salvo
     redondeo `f64` (~1e-12) y tolerancia de convergencia. Divisor propuesto:
     `tol_abs(V)=1e-9, tol_rel=1e-9; tol_abs(I)=1e-12, tol_rel=1e-9`.
   - **Transitorio RC:** error = **discretización temporal + convergencia**.
     Discretización `O(tmax)` en el peor caso; se reduce bajando `tmax`. La
     exponencial es suave y se muestrea con paso `10 µs` y `τ=1 ms`. Propuesto:
     `tol_abs(V)=1e-3, tol_rel=1e-3; tol_abs(I)=1e-6, tol_rel=1e-3`; muestrear
     lejos de la discontinuidad `t=0` (o `t=0⁺`); reducir `tmax` para apretar.
   - Los números son **valores iniciales propuestos**, no medidos: no se ha
     ejecutado simulador aquí; apretar tras medir contra el solver real.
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
5. **Cuando exista solver:** tests Rust (`crates/sim-core/tests/…` o `tests/…`
   en el crate) que lean `tests/fixtures/…`, corren el solver y comparan con
   tolerancia; `cargo test`. Determinismo obligatorio. (Siguiente etapa.)
6. **Verificación completa** (AGENTS.md):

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
la corriente de R2 se deriva de V(out) y R2. La potencia no se compara (no
hay tolerancia de potencia). El transitorio se interpola linealmente sin
extrapolar. Si existe una muestra exacta `t=0`, se compara con el CSV. Si no,
se informa explícitamente de su ausencia y se comprueba la primera muestra
real, que debe estar en `0 < t <= tstep` (10 µs), contra la respuesta analítica
de la rampa de ngspice en ese instante y con las mismas tolerancias. En el
fixture, ngspice sustituye el tiempo de subida cero de `PULSE` por `tstep`:
la entrada crece linealmente de 0 a `V_step` durante ese intervalo; para
`tau=R1*C1`, `Vout=V_step/tstep * (t - tau*(1-exp(-t/tau)))` e
`I(R1)=(Vin-Vout)/R1`. El manual de ngspice 46, §4.1.1, documenta `TSTEP`
como subida por defecto y la interpolación lineal; el comportamiento para
el cero explícito se observó con ngspice 47. No se inventa una muestra `t=0`.

**Resultado observado con ngspice 47** (compilado 2026-08-19): la primera
muestra UIC está en 0,1 µs y supera la comparación de rampa inicial, pero
el contraste completo **falla** en 1 ms: `V(out)=0.630274427779 V`, frente a
`0.632120558829 V`, error `0.00184613 V` y límite `0.00163212 V`. La
referencia CSV supone un escalón ideal, mientras que ngspice aplica una rampa
de 10 µs; esta diferencia es coherente con el resultado, pero requiere decidir
cómo reconciliar fixture y referencia. No se han ampliado tolerancias.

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

## 10. Verificación de este cambio (T-009)

- Analíticos verificados con `python3` (independiente de simulador): `V(out)`
  `=7.5`, `I=2.5 mA`, `P=25 mW`; RC `τ=1 ms`, muestras `1-exp(-t/τ)`,
  `exp(-t/τ)/R`, error `<1e-15`.
- Sin cambios en `crates/`, `Cargo.lock`, workflows ni tablero; solo
  `tests/fixtures/**` + `docs/TESTING.md`.
- La disponibilidad y resultado de ngspice dependen del entorno de ejecución (§8).
