# MCP — AI-native electronics

`neocicu-mcp-server` (`neocicu-mcp`) implements **Model Context Protocol** so
any AI agent can **natively create, edit, simulate, and build complex**
Neocicu projects. Transports: **stdio** + **HTTP**. Schema **versioned + tested**.

## Connect

```jsonc
// Claude / Codex / OpenCode MCP config
{ "mcpServers": { "neocicu": { "command": "neocicu-mcp", "args": ["--stdio"] } } }
```

```bash
neocicu-mcp --stdio            # default
neocicu-mcp --http 127.0.0.1:8765
```

## Resources

- `neocicu://project`, `.../schematic`, `.../netlist`, `.../model-tree`
- `.../library`, `.../symbols`, `.../components`
- `.../sim/results`, `.../sim/waveforms`, `.../meters`
- `.../3d/scene`, `.../mcu`, `.../mcu/memory`, `.../mcu/serial`
- `.../docs`, `.../examples`

## Tools (categories; full schema in code + docs)

**Create / edit**
`create_project`, `open_project`, `save`, `add_component`, `remove_component`,
`wire`, `unwire`, `set_param`, `set_value`, `move`, `rotate`, `annotate`,
`add_net_label`, `add_bus`, `add_sheet`, `batch_edit`, `undo`, `redo`.

**Complex generation (T-431)**
`make_filter`, `make_power_supply`, `make_amplifier`, `make_oscillator`,
`make_mcu_subsystem`, `make_sensor_frontend`, `from_description` (NL→circuit),
`apply_template`. Output is verified (ERC + sim sanity).

**Simulation (T-432)**
`run_sim` (`op|transient|ac|noise|dc|mc`), `set_analysis`, `measure`, `probe`,
`assert`, `snapshot`, `stream`, `set_realism`, `inject_fault`.

**Library**
`search_library`, `add_library`, `import_spice`, `import_kicad`, `get_model`.

**3D (T-433)**
`place_3d`, `make_enclosure`, `set_footprint`, `layout`, `export_step`,
`export_stl`, `render_3d`.

**Microcontrollers**
`add_mcu`, `attach_firmware`, `build_firmware`, `flash`, `read_serial`,
`set_gpio`, `read_adc`, `run_mcu`, `step_mcu`, `list_peripherals`.

**Build / test / export**
`erc`, `drc`, `run_tests`, `export` (`spice|kicad|svg|pdf|gerber|ipc2581|step|stl|bom`).

**Meta**
`version`, `schema`, `help`, `list_tools`, `undo_last`, `transaction`.

## Honesty for agents

Tools return **structured results + what was checked + limits**. No fabricated
numbers. Simulation honesty rules in `docs/SIMULATION.md`. Agents should read
`ERC`/`DRC` + assertions before declaring success. Nothing is silently faked.

## Plugins

WASM plugin API (T-435) for custom components/analyses/exporters.

See tasks T-401/T-402/T-430/T-431/T-432/T-433/T-434/T-435.
