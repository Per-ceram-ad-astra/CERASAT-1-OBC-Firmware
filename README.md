# WAXSAT-1-OBC-Firmware

Firmware for the WAXSAT-1 mission's onboard computer (STM32L4R5ZI). A Rust/Embassy port of
the [CTS-SAT-1 C firmware](https://github.com/CalgaryToSpace/CTS-SAT-1-OBC-Firmware), with the
CTS-SAT-1 OBC pinout. All 242 CTS-SAT-1 telecommands exist under the same names.

## Layout

- `waxsat_obc_logic`: hardware-independent logic (EPS/ADCS/GNSS packet parsing, LittleFS wrapper,
  logging, agenda, KISS, heatshrink, ...). Tested on the host.
- `waxsat_obc_telecommands`: telecommand definitions, argument structs, and parsing. Tested on the host.
- `waxsat_obc_firmware`: the Embassy firmware (drivers, tasks, telecommand handlers).

## Telecommand format

One telecommand per line, over the umbilical UART (LPUART1, 115200 baud) or the AX100 radio:

```text
name({"arg":value,...})
name({"arg":value})@{"tssent":1700000000000,"tsexec":1700000060000,"resp_fname":"out.txt","sha256":"<hex>"}
```

- Arguments are a JSON object matching the argument struct in `waxsat_obc_telecommands/src/args/`.
  Commands with no arguments take `()` or `({})`.
- The optional `@{...}` envelope carries the CTS-SAT-1 suffix tags. `sha256` covers the line up to
  and including the closing `)`.
- Responses are JSON. List every command with `available_telecommands`.

## Getting started

```sh
just setup     # rustup target, probe-rs, ...
just test      # host tests
just flash     # cargo embed --target thumbv7em-none-eabihf
just check     # clippy
```

Then connect a USB-UART adapter to LPUART1 at 115200 baud and send `hello_world()`.
