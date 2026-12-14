# Rusty Chess · Windows build and verification

**35-380 · Project 4 · Group 4 · Windows x86-64**

Extract the whole archive to a short writable path such as `C:\chess4`. Open PowerShell in the extracted **RustyChess** folder beside `Cargo.toml`. Windows may hide the file extensions.

## Run the included game

```powershell
.\bin\chess-app.exe
```

The desktop game starts in **Local AI** mode. Play White by dragging the e2 pawn to e4. Black should reply once and return control to White. The local game requires no API key, chess engine or network connection. Use a Windows desktop with a working graphics driver. Do not run the executable from inside the ZIP viewer.

## Build from source

The submission was built with Rust and Cargo 1.99.0, target `x86_64-pc-windows-gnu`, and MSYS2 UCRT64 GCC 14.1.0. Use a current 64-bit Rust toolchain supporting the 2024 edition. The initial dependency download requires Internet access. Keep `Cargo.lock` in place.

1. Install [rustup](https://rustup.rs/) and [MSYS2](https://www.msys2.org/) if needed. In the **MSYS2 UCRT64** shell, run `pacman -S --needed mingw-w64-ucrt-x86_64-toolchain` to install GCC, binutils and build tools.
2. Open a fresh PowerShell window in the extracted folder. Adjust the MSYS2 path below if installed elsewhere. These commands choose the GNU toolchain per invocation and leave your default Rust toolchain unchanged.

```powershell
$env:Path = "C:\msys64\ucrt64\bin;$env:Path"
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal
rustc +stable-x86_64-pc-windows-gnu -Vv
gcc --version
cargo +stable-x86_64-pc-windows-gnu build --release --locked -p chess-app --bin chess-app
.\target\release\chess-app.exe
```

The last command runs the **newly compiled** game. The included binary stays in `bin`. With the same toolchain already active and GCC available on PATH, the shorter command is `cargo build --release --locked -p chess-app --bin chess-app`. If you use a custom Cargo target directory, look under its `release` directory.

## Verify the build

```powershell
cargo +stable-x86_64-pc-windows-gnu test --workspace --locked
cargo +stable-x86_64-pc-windows-gnu doc --workspace --locked --no-deps
cargo +stable-x86_64-pc-windows-gnu run --locked -p chess-app --bin chess_bench -- --mode mock --trials 1
```

The regular suite skips the live API and loopback tests. The mock benchmark generates synthetic data. Leave `STOCKFISH_PATH` unset for a standalone smoke test. See [the experiment guide](experiments/README.md) for the optional external Stockfish executable and recorded results.

| Symptom | What to check |
| --- | --- |
| Cargo cannot find a manifest | Run `Test-Path .\Cargo.toml` and `Test-Path .\crates\chess-app\Cargo.toml`. Both must return True. |
| GCC, linker or DLL tool missing | Run `Get-Command gcc, dlltool` and verify the UCRT64 bin directory is first on PATH. Confirm the rustc host ends in `windows-gnu`. |
| Dependency download fails | Check network access to crates.io. Use `--offline` only after all locked dependencies have been cached. |
| Window fails to initialize | Check the graphics driver and launch the game from PowerShell to read the error. |

## Optional online opponent

1. Select **DeepSeek API** in the desktop sidebar. Enter your own key in **API key (memory only)** before moving, or set `DEEPSEEK_API_KEY` privately before launch. Only use a trusted computer. If you configured `DEEPSEEK_API_URL`, check the destination first. Live requests use that endpoint and may incur charges.
2. Leave **Model (optional)** blank to use `DEEPSEEK_MODEL` or the default `deepseek-flash`. Leave **Simulate timeout (demo)** unchecked for real online play. **API key: entered (session only)** indicates that text was entered. Authentication happens when a request is made. Check the move label for **DeepSeek** or **Local Fallback**.
3. The masked key and model take precedence over environment values. The app retains them across **New Game** and FEN loads without saving them to a settings file. **Clear key** restores the environment key if present. Clear the model field separately. Close the app to end the session. Switch to **Local AI** to avoid online requests.

For an offline demonstration, select **DeepSeek API**, leave both fields blank and check **Simulate timeout (demo)** before moving. This uses a loopback listener and a dummy credential. The sidebar shows **Local Fallback** after the timeout. The separate live command-line benchmark reads its own environment and cannot use desktop entries.

## Independent Windows check

A second team member should download the submitted ZIP, extract it to a new directory on their Windows PC, run the included executable, build the source and run the new executable. Record the ZIP SHA-256, Windows version, Rust host and version, build exit status and the outcome of one opening turn in each executable. A build on the packaging PC cannot establish this result.
